// GUI test of independent answers: blind first answers, the switches, "What it saw", and copied passages.
// Uses a small stand-in for LM Studio, so it needs no graphics card and says nothing about real models.
// Usage: node tests/e2e/independent.mjs --exe <RoomLab.exe> [--shots <dir>]
import { spawn, execSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { chromium } from "playwright-core";

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const exe = arg("--exe");
if (!exe) { console.error("BLOCKED: --exe required"); process.exit(2); }
const shots = arg("--shots", path.join(process.cwd(), "docs", "screenshots"));
fs.mkdirSync(shots, { recursive: true });
const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "roomlab-independent-"));
const port = 9337;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const record = (id, ok, note = "") => { results.push({ id, ok, note }); console.log(`${ok ? "PASS" : "FAIL"} ${id}${note ? " — " + note : ""}`); };

// ── the stand-in: answers when told to, with what it is told to say ──
const lm = { asked: [], say: [], open: true };
const speak = (t, extra = {}) => JSON.stringify({ action: "SPEAK", message_text: t, ...extra });
const server = http.createServer(async (req, res) => {
  const json = (code, body) => { res.writeHead(code, { "Content-Type": "application/json" }); res.end(JSON.stringify(body)); };
  if (req.url === "/v1/models") return json(200, { data: [{ id: "model-one", object: "model" }] });
  if (req.url === "/api/v0/models") return json(200, { data: [{ id: "model-one", type: "llm", state: "loaded", loaded_context_length: 32768 }] });
  if (req.method !== "POST" || !req.url.startsWith("/v1/chat")) return json(404, {});
  let raw = "";
  for await (const c of req) raw += c;
  lm.asked.push(raw);
  const text = lm.say.shift() ?? speak(`answer number ${lm.asked.length}`);
  const part = (content) => `data: ${JSON.stringify({ model: "model-one", choices: [{ delta: { content } }] })}\n\n`;
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  res.write(part(text.slice(0, -4))); // nearly all of it, so that a leak would show
  while (!lm.open && !lm.pass) await sleep(20);
  lm.pass = false;
  res.end(`${part(text.slice(-4))}data: ${JSON.stringify({ choices: [{ delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 900, completion_tokens: 40 } })}\n\ndata: [DONE]\n\n`);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}/v1`;

const child = spawn(exe, [], { env: { ...process.env, ROOMLAB_DATA_DIR: dataDir, WEBVIEW2_USER_DATA_FOLDER: path.join(dataDir, "webview"), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: "ignore" });
try {
  for (let i = 0; i < 120; i++) { try { if ((await fetch(`http://127.0.0.1:${port}/json/version`)).ok) break; } catch {} await sleep(250); }
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  let page;
  for (let i = 0; i < 80 && !page; i++) { page = browser.contexts().flatMap((c) => c.pages())[0]; if (!page) await sleep(250); }
  page.setDefaultTimeout(15000);

  await page.getByText("Welcome to RoomLab").waitFor({ timeout: 30000 });
  await page.getByRole("radio", { name: /Connect local inference/ }).click();
  await page.getByRole("textbox", { name: "Endpoint URL" }).fill(base);
  await page.getByRole("button", { name: "Test /models" }).click();
  await page.getByText(/model\(s\) reported/).waitFor();
  await page.getByRole("button", { name: "Connect and start" }).click();
  await page.locator(".nav-item", { hasText: "open-chat" }).click();
  await page.locator(".room-head .title", { hasText: "open-chat" }).waitFor();
  // Only answers to you, to count them. Going straight on to the other switches mustn't undo it.
  await page.getByRole("button", { name: /Open conversation on/ }).click();

  const box = page.getByRole("textbox", { name: "Message", exact: true });
  const said = page.locator("article.msg:not(.draft)").filter({ has: page.locator(".kind.AGENT") });
  const post = async (t) => { await box.fill(t); await box.press("Enter"); };
  const until = async (f) => { for (let i = 0; i < 150; i++) { if (await f()) return true; await sleep(100); } return false; };
  const dialog = page.getByRole("dialog");

  // The switches.
  await page.getByRole("button", { name: "How they answer" }).click();
  const box3 = dialog.getByRole("checkbox");
  const before = [await box3.nth(0).isChecked(), await box3.nth(1).isChecked(), await box3.nth(2).isChecked()];
  await dialog.getByRole("checkbox", { name: /Answer blind first/ }).click();
  await dialog.getByRole("checkbox", { name: /Shuffle who goes first/ }).click(); // straight after, so neither may undo the other
  await sleep(4500); // longer than one refresh
  const after = [await box3.nth(0).isChecked(), await box3.nth(1).isChecked(), await box3.nth(2).isChecked()];
  await page.screenshot({ path: path.join(shots, "23_how_they_answer.png") });
  await page.keyboard.press("Escape");
  record("The switches show their defaults and keep what you choose", `${before}` === "false,true,true" && `${after}` === "true,false,true" && await page.getByRole("button", { name: "Open conversation off", includeHidden: true }).isVisible(), `${before} → ${after}`);
  await page.getByRole("button", { name: "Blind first answers on" }).waitFor();

  // Two answer, the third is still writing.
  lm.open = false;
  await post("Is a hot dog a sandwich?");
  for (let i = 1; i <= 2; i++) {
    await until(() => lm.asked.length >= i);
    lm.pass = true;
    await until(async () => (await said.count()) === i);
  }
  await until(() => lm.asked.length >= 3);
  await page.locator("article.msg.draft").waitFor();
  const hidden = await page.locator(".chat").innerText();
  await page.screenshot({ path: path.join(shots, "24_blind_waiting.png") });
  record("Blind answers aren't shown until everyone has answered", !hidden.includes("answer number") && (await said.filter({ hasText: "Has answered. Shown when everyone has." }).count()) === 2 && (await page.getByRole("button", { name: "What it saw" }).count()) === 0);
  lm.pass = true;
  await said.filter({ hasText: "answer number 3" }).waitFor();
  record("Then they all appear", (await said.filter({ hasText: /answer number [123]/ }).count()) === 3 && lm.asked.every((a) => !a.includes("answer number")));
  lm.open = true;

  await said.nth(1).getByRole("button", { name: "What it saw" }).click();
  await dialog.getByText("Answered blind").waitFor();
  await page.screenshot({ path: path.join(shots, "25_what_it_saw_blind.png") });
  await page.keyboard.press("Escape");

  // Not blind, with a long file and a copied passage.
  await page.getByRole("button", { name: "Blind first answers on" }).click();
  await dialog.getByRole("checkbox", { name: /Answer blind first/ }).click();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "How they answer" }).waitFor();
  await page.locator('input[type="file"]').first().setInputFiles({ name: "long-paper.md", mimeType: "text/markdown", buffer: Buffer.from("Honor and storms. ".repeat(5000)) });
  await page.locator(".composer, form").getByText("long-paper.md").first().waitFor();
  const long = "a keel is what keeps the ship pointed at something while the storm does whatever storms do to ships that have none of it at all";
  lm.say = [speak(`First: ${long}.`, { confidence: "COMMIT" }), speak(`Perfect! ${long}!`), speak("I would rather call it a habit.", { confidence: "LEAN" }), speak("Two breaks.\\n\\nNew paragraph.")];
  // One after the other: agents that write at the same moment haven't seen each other's words.
  await post("@Agent-X What does the paper say?");
  await said.nth(3).waitFor();
  await post("@Agent-Y What do you say to that?");
  await said.nth(4).waitFor();
  await post("@Agent-Z And you?");
  await said.nth(5).waitFor();
  const rewritten = said.filter({ hasText: "I would rather call it a habit." });
  record("A copied passage was written once more", (await rewritten.count()) === 1 && !(await page.locator(".chat").innerText()).includes("Perfect!"));
  record("Only doubt is shown as confidence", !(await page.locator(".chat").innerText()).includes("COMMIT") && (await rewritten.innerText()).includes("LEAN"));
  record("Paragraph breaks are real ones", !(await said.nth(5).innerText()).includes("\\n") && (await said.nth(5).innerText()).includes("New paragraph."));
  await rewritten.getByRole("button", { name: "What it saw" }).click();
  await dialog.getByText("Messages in view").waitFor();
  await dialog.getByRole("button", { name: /Show the \d+ messages/ }).click();
  const seen = (await dialog.innerText()).replace(/\s+/g, " ");
  await page.screenshot({ path: path.join(shots, "26_what_it_saw.png") });
  record("What it saw: messages, part of the file, the rewrite", ["long-paper.md: the first", "of 89,999 characters", "repeated 26 words in a row from Agent-", "wrote this instead", "asked again", "Is a hot dog a sandwich?", "LEAN"].every((x) => seen.includes(x)), seen.slice(0, 600));
  await page.keyboard.press("Escape");

  await browser.close().catch(() => {});
} catch (e) {
  record("independent answers GUI flow", false, String(e));
} finally {
  try { execSync(`taskkill /PID ${child.pid} /T /F`, { stdio: "ignore" }); } catch {}
  server.close(); server.closeAllConnections();
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} independent answer checks passed`);
  process.exit(failed ? 1 : 0);
}
