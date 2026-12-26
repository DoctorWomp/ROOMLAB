// GUI test of memory: old messages looked up, notes and their editor, approval, and open questions.
// Uses a small stand-in for LM Studio, so it needs no graphics card and says nothing about real models.
// Usage: node tests/e2e/memory.mjs --exe <RoomLab.exe> [--shots <dir>]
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
const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "roomlab-memory-"));
const port = 9342;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const record = (id, ok, note = "") => { results.push({ id, ok, note }); console.log(`${ok ? "PASS" : "FAIL"} ${id}${note ? " — " + note : ""}`); };

// ── the stand-in: answers when told to, with what it is told to say ──
const lm = { asked: [], say: [], reviews: [], notes: '{"keep":[]}', open: true };
const speak = (t, extra = {}) => JSON.stringify({ action: "SPEAK", message_text: t, ...extra });
const server = http.createServer(async (req, res) => {
  const json = (code, body) => { res.writeHead(code, { "Content-Type": "application/json" }); res.end(JSON.stringify(body)); };
  if (req.url === "/v1/models") return json(200, { data: [{ id: "model-one", object: "model" }] });
  if (req.url === "/api/v0/models") return json(200, { data: [{ id: "model-one", type: "llm", state: "loaded", loaded_context_length: 32768 }] });
  if (req.method !== "POST" || !req.url.startsWith("/v1/chat")) return json(404, {});
  let raw = "";
  for await (const c of req) raw += c;
  if (raw.includes("You keep the notebook of")) {
    lm.reviews.push(JSON.parse(raw).messages);
    res.writeHead(200, { "Content-Type": "text/event-stream" });
    return res.end(`data: ${JSON.stringify({ model: "model-one", choices: [{ delta: { content: lm.notes }, finish_reason: "stop" }], usage: { prompt_tokens: 300, completion_tokens: 30 } })}\n\ndata: [DONE]\n\n`);
  }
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

  const last = () => lm.asked[lm.asked.length - 1];
  const insp = page.locator(".insp");
  const settle = async (n) => { await until(async () => (await said.count()) >= n); };
  const memoryOf = async (name) => { await page.locator(".nav-item.member", { hasText: name }).click(); await insp.getByRole("tab", { name: "Memory" }).click(); };

  // The switches.
  await page.getByRole("button", { name: "How they answer" }).click();
  const names = [/Look up old messages/, /Keep notes/, /Ask me before a note/, /Also use other rooms/, /Bring up open questions/, /Check facts before/];
  const on = [];
  for (const n of names) on.push(await dialog.getByRole("checkbox", { name: n }).isChecked());
  await page.screenshot({ path: path.join(shots, "33_memory_switches.png") });
  await page.keyboard.press("Escape");
  record("Memory has its own switches, with safe defaults", `${on}` === "true,true,false,false,true,false", `${on}`);

  // Saying "remember" is enough, and RoomLab does the saving.
  await post("@Agent-X remember that my locker number is 4417");
  await settle(1);
  await memoryOf("Agent-X");
  const note = insp.getByRole("group", { name: /my locker number is 4417/ });
  await note.waitFor();
  record("“Remember that …” lands in the agent's notes, with who said it and where", /Human said this/.test(await note.innerText()) && (await note.innerText()).includes("open-chat"));

  // Edit, pin, add a private one.
  await note.getByRole("button", { name: "Edit" }).click();
  await insp.getByRole("textbox", { name: "Note", exact: true }).fill("Locker 4417, next to the pool");
  await insp.getByRole("button", { name: "Save" }).click();
  const edited = insp.getByRole("group", { name: "Locker 4417, next to the pool" });
  await edited.getByRole("button", { name: "Pin", exact: true }).click();
  await edited.getByRole("button", { name: "Unpin" }).waitFor();
  await insp.getByRole("textbox", { name: "New note" }).fill("The surprise party is on Friday");
  await insp.getByRole("checkbox", { name: /private/ }).check();
  await insp.getByRole("button", { name: "Add note" }).click();
  const secret = insp.getByRole("group", { name: "The surprise party is on Friday" });
  await secret.waitFor();
  await page.screenshot({ path: path.join(shots, "34_memory_tab.png") });
  await post("@Agent-X where is my locker?");
  await settle(2);
  record("The edited note is used, the private one never in the room", last().includes("next to the pool") && !last().includes("surprise party"));
  await secret.getByRole("button", { name: "Allow in public" }).click();
  await dialog.getByRole("button", { name: "Allow" }).click();
  await secret.getByRole("button", { name: "Make private" }).waitFor();
  await post("@Agent-X and what is on Friday?");
  await settle(3);
  const released = last().includes("surprise party");
  await secret.getByRole("button", { name: "Delete" }).click();
  await dialog.getByRole("button", { name: "Delete" }).click();
  await secret.waitFor({ state: "detached" });
  await post("@Agent-X anything else on Friday?");
  await settle(4);
  record("You can release a private note, and delete it", released && !last().split("MEMORY").pop().split("##")[0].includes("surprise party"));

  // An old message, long out of view.
  await post("@Agent-X the marmalade recipe needs three lemons");
  await settle(5);
  for (let i = 0; i < 17; i++) { await post(`@Agent-X tell me fact ${i} about boats`); await settle(6 + i); }
  await post("@Agent-X what goes in the marmalade?");
  await settle(23);
  const recent = last().slice(last().indexOf("RECENT"));
  await said.last().getByRole("button", { name: "What it saw" }).click();
  await dialog.getByText("Looked up").waitFor();
  const seen = (await dialog.innerText()).replace(/\s+/g, " ");
  await page.screenshot({ path: path.join(shots, "35_looked_up.png") });
  await page.keyboard.press("Escape");
  record("An old message is looked up, and “What it saw” says so", last().includes("EARLIER") && last().includes("three lemons") && !recent.includes("three lemons") && seen.includes("three lemons") && seen.includes("Its notes"), seen.slice(0, 300));

  // Notes the model picks wait for a yes.
  await page.getByRole("button", { name: "How they answer" }).click();
  await dialog.getByRole("checkbox", { name: /Ask me before a note/ }).click();
  await page.keyboard.press("Escape");
  lm.notes = JSON.stringify({ keep: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map((line) => ({ line, note: "Marmalade needs three lemons and a kilo of sugar." })) });
  const approve = page.getByRole("button", { name: /\d+ to approve/ });
  await approve.waitFor({ timeout: 45000 }); // it begins after 20 quiet seconds
  await approve.click();
  const asked = insp.getByRole("group", { name: /marmalade recipe needs three lemons/ });
  await asked.waitFor();
  await page.screenshot({ path: path.join(shots, "36_note_to_approve.png") });
  const invented = await insp.getByText("a kilo of sugar").count();
  await asked.getByRole("button", { name: "Keep" }).click();
  await asked.getByRole("button", { name: "Pin", exact: true }).waitFor();
  record("A picked note waits for your yes, and says only what was really said", invented === 0 && lm.reviews.length > 0);

  // A question nobody answered.
  lm.say = [speak("Boats are fine. Which harbour did you grow up near?")];
  const n = await said.count();
  await post("@Agent-Z say something about boats");
  await settle(n + 1);
  await memoryOf("Agent-Z");
  const open = insp.getByRole("group", { name: "Which harbour did you grow up near?" });
  await open.waitFor();
  await open.getByRole("button", { name: "Let it go" }).click();
  await open.waitFor({ state: "detached" });
  record("An open question is listed, and you can let it go", true);

  await browser.close().catch(() => {});
} catch (e) {
  record("memory GUI flow", false, String(e));
} finally {
  try { execSync(`taskkill /PID ${child.pid} /T /F`, { stdio: "ignore" }); } catch {}
  server.close(); server.closeAllConnections();
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} memory checks passed`);
  process.exit(failed ? 1 : 0);
}
