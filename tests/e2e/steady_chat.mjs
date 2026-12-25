// GUI test of the everyday troubles: typing in Settings, choosing an icon, switching models while the
// server offers only the one it has loaded, a server that fails, and saving a room as a debug log.
// Uses a small stand-in for LM Studio, so it needs no graphics card and says nothing about real models.
// Usage: node tests/e2e/steady_chat.mjs --exe <RoomLab.exe> [--shots <dir>]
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
const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "roomlab-steady-"));
const port = 9336;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const record = (id, ok, note = "") => { results.push({ id, ok, note }); console.log(`${ok ? "PASS" : "FAIL"} ${id}${note ? " — " + note : ""}`); };

// ── the stand-in: like LM Studio, it lists only the model that is loaded ──
const lm = { loaded: "model-one", context: 160000, mode: "ok", asked: [] };
const server = http.createServer(async (req, res) => {
  const json = (code, body) => { res.writeHead(code, { "Content-Type": "application/json" }); res.end(JSON.stringify(body)); };
  if (req.url === "/v1/models") return json(200, { data: [{ id: lm.loaded, object: "model" }] });
  if (req.url === "/api/v0/models") return json(200, { data: [{ id: lm.loaded, type: "llm", state: "loaded", loaded_context_length: lm.context }] });
  if (req.method !== "POST" || !req.url.startsWith("/v1/chat")) return json(404, {});
  let raw = "";
  for await (const c of req) raw += c;
  const body = JSON.parse(raw);
  lm.asked.push(body.model);
  if (lm.mode === "hang") return; // never answers
  if (lm.mode === "fail" || body.model !== lm.loaded) return json(400, { error: "No models loaded. Please load a model in the developer page." });
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  const text = JSON.stringify({ action: "SPEAK", message_text: `Hello from ${body.model} 😄\n\n> Reaction lane: 🤨 → 💡` });
  res.end(`data: ${JSON.stringify({ model: body.model, choices: [{ delta: { content: text } }] })}\n\ndata: ${JSON.stringify({ choices: [{ delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 900, completion_tokens: 40 } })}\n\ndata: [DONE]\n\n`);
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
  await page.getByRole("button", { name: /Open conversation on/ }).click(); // only answers to you, to count them

  const box = page.getByRole("textbox", { name: "Message", exact: true });
  const said = page.locator("article.msg:not(.draft)").filter({ has: page.locator(".kind.AGENT") });
  const post = async (t) => { await box.fill(t); await box.press("Enter"); };
  const settings = page.getByRole("dialog", { name: "Settings" });
  const open = async () => { await page.getByRole("button", { name: "Settings", exact: true }).click(); await settings.waitFor(); };
  const save = async () => { await settings.getByRole("button", { name: "Save", exact: true }).click(); await settings.getByText(/✔ Saved/).waitFor(); return settings.locator(".mf").innerText(); };
  const focused = () => page.evaluate(() => document.activeElement?.tagName);

  await post("hello everyone");
  await said.nth(2).waitFor();
  const first = await said.nth(0).innerText();
  record("The default agents use emoji and real reaction lanes", first.includes("😄") && first.includes("🤨") && !/Reaction lane:\s*→/.test(first), first.replace(/\s+/g, " ").slice(0, 120));

  // Typing slowly while the app keeps refreshing behind the dialog (every 4 seconds).
  await open();
  const mine = settings.getByLabel(/Your name/);
  await mine.fill("");
  await mine.click();
  for (const c of "DoctorWomp") { await page.keyboard.type(c); await sleep(900); }
  record("A text box in Settings keeps the focus", (await mine.inputValue()) === "DoctorWomp" && (await focused()) === "INPUT", `typed over 9 s: “${await mine.inputValue()}”`);
  record("Settings warns when the model reserves far too much context", await settings.getByText(/160,000 tokens/).isVisible());

  // Exactly what went wrong: another model is loaded in LM Studio, then chosen here.
  lm.loaded = "model-two"; lm.context = 32768;
  await settings.getByRole("button", { name: "Test /models" }).click();
  await settings.locator("select").filter({ has: page.locator('option[value="model-two"]') }).waitFor();
  const shown = await settings.locator("select").filter({ has: page.locator('option[value="model-two"]') }).inputValue();
  await page.screenshot({ path: path.join(shots, "20_switch_model.png") });
  const note = await save();
  await page.keyboard.press("Escape");
  const badge = page.locator(".topbar .badge.green");
  await badge.filter({ hasText: "model-two" }).waitFor();
  lm.asked = [];
  let n = await said.count();
  await post("@Agent-X who are you now?");
  await said.nth(n).waitFor();
  record("The model chosen in Settings is the one the room uses", shown === "model-two" && note.includes("model-two") && lm.asked.every((m) => m === "model-two") && (await said.nth(n).innerText()).includes("model-two"), `${note.trim()} Asked: ${lm.asked}`);
  record("Agents know you by your name", (await page.locator("article.msg").filter({ hasText: "who are you now" }).innerText()).includes("DoctorWomp"));

  // The server loses its model: the room says so and one click asks again.
  lm.mode = "fail";
  n = await said.count();
  await post("is anyone there?");
  const lost = page.locator(".banner.err", { hasText: "couldn’t answer you" });
  await lost.waitFor();
  await page.screenshot({ path: path.join(shots, "21_try_again.png") });
  const banner = (await lost.innerText()).replace(/\s+/g, " ");
  lm.mode = "ok";
  await lost.getByRole("button", { name: "Try again" }).click();
  await said.nth(n + 2).waitFor();
  await lost.waitFor({ state: "detached" });
  record("After a failure, Try again gets every agent's answer", (await said.count()) === n + 3, banner.slice(0, 160));

  // A reply hangs on the old model. Saving another one frees the room without a restart.
  lm.mode = "hang";
  n = await said.count();
  await post("@Agent-Y still with us?");
  for (let i = 0; i < 100 && lm.asked.length < 5; i++) await sleep(100);
  await sleep(500);
  await open();
  lm.loaded = "model-three"; lm.mode = "ok";
  await settings.getByRole("button", { name: "Test /models" }).click();
  await settings.locator('option[value="model-three"]').waitFor({ state: "attached" });
  await save();
  await page.keyboard.press("Escape");
  await said.nth(n).waitFor();
  record("Saving another model frees a stuck reply", (await said.nth(n).innerText()).includes("model-three"));

  // The icon of an agent: from the list, and typed or put in by the Windows emoji panel.
  await page.getByRole("button", { name: "Create agent" }).click();
  const foundry = page.getByRole("dialog").last();
  await foundry.getByRole("button", { name: "Choose an icon" }).click();
  await page.screenshot({ path: path.join(shots, "22_icon_picker.png") });
  await foundry.getByRole("button", { name: "Use 🦊" }).click();
  const icon = foundry.getByLabel("Icon, or type your own");
  const picked = await icon.inputValue();
  await sleep(4500); // longer than one refresh
  await icon.click();
  await sleep(4500);
  await page.keyboard.insertText("🕵️‍♀️");
  record("An agent's icon can be picked or typed", picked === "🦊" && (await icon.inputValue()) === "🕵️‍♀️", `${picked} then ${await icon.inputValue()}`);
  await page.keyboard.press("Escape");

  await page.getByRole("button", { name: /Export log/ }).click();
  await page.getByText(/Log saved/).waitFor();
  const dir = fs.readdirSync(dataDir, { recursive: true }).map(String).filter((f) => /roomlog_/.test(f));
  const md = fs.readFileSync(path.join(dataDir, dir.find((f) => f.endsWith(".md"))), "utf8");
  record("A room can be saved as a debug log", dir.length === 2 && ["hello everyone", "model-three", "MODEL_UNAVAILABLE", "gets a turn", "Numbers per agent"].every((x) => md.includes(x)), `${dir.length} files, ${md.length} characters`);
  await browser.close().catch(() => {});
} catch (e) {
  record("steady chat GUI flow", false, String(e));
} finally {
  try { execSync(`taskkill /PID ${child.pid} /T /F`, { stdio: "ignore" }); } catch {}
  server.close(); server.closeAllConnections();
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} steady chat checks passed`);
  process.exit(failed ? 1 : 0);
}
