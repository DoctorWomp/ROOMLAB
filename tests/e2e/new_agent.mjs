// GUI test of making agents: a new one is in the room you are looking at and answers there, one that is
// in no room can be added, and the name of a deleted one can be used again.
// Uses a stand-in for LM Studio. Usage: node tests/e2e/new_agent.mjs --exe <RoomLab.exe> [--shots <dir>]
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
const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "roomlab-agent-"));
const port = 9341;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const record = (id, ok, note = "") => { results.push({ id, ok, note }); console.log(`${ok ? "PASS" : "FAIL"} ${id}${note ? " — " + note : ""}`); };

// ── the stand-in: two models. Asked for one it doesn't have, it lets the first answer, like LM Studio ──
const lm = { models: ["model-one", "model-two"], asked: [], delay: 300 };
const server = http.createServer(async (req, res) => {
  const json = (code, body) => { res.writeHead(code, { "Content-Type": "application/json" }); res.end(JSON.stringify(body)); };
  if (req.url === "/v1/models") return json(200, { data: lm.models.map((id) => ({ id, object: "model" })) });
  if (req.url === "/api/v0/models") return json(200, { data: lm.models.map((id) => ({ id, type: "llm", state: "loaded", loaded_context_length: 32768 })) });
  if (req.method !== "POST" || !req.url.startsWith("/v1/chat")) return json(404, {});
  let raw = "";
  for await (const c of req) raw += c;
  const body = JSON.parse(raw);
  lm.asked.push(body.model);
  const model = lm.models.includes(body.model) ? body.model : lm.models[0];
  await sleep(lm.delay);
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  // The first model knows its sums, the second doesn't.
  const text = model === "model-one" ? "It's 439, and I looked at it from two sides before saying so." : "I'd say 12.";
  res.end(`data: ${JSON.stringify({ model, choices: [{ delta: { content: text } }] })}\n\ndata: ${JSON.stringify({ choices: [{ delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 900, completion_tokens: 40 } })}\n\ndata: [DONE]\n\n`);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}/v1`;

const child = spawn(exe, [], { env: { ...process.env, ROOMLAB_DATA_DIR: dataDir, WEBVIEW2_USER_DATA_FOLDER: path.join(dataDir, "webview"), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: "ignore" });
let page;
try {
  for (let i = 0; i < 120; i++) { try { if ((await fetch(`http://127.0.0.1:${port}/json/version`)).ok) break; } catch {} await sleep(250); }
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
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
  const shot = (n) => page.screenshot({ path: path.join(shots, n) });

  const members = page.locator(".nav-item.member");
  const foundry = page.getByRole("dialog", { name: /Agent Foundry/ });
  const openFoundry = async () => { await page.getByRole("button", { name: "Create agent" }).click(); await foundry.waitFor(); };
  const name = foundry.getByLabel("Display name");
  const create = foundry.getByRole("button", { name: "Create agent" });

  // Exactly as reported: a new open chat, then a new agent.
  await page.getByRole("button", { name: "New room" }).click();
  await page.getByPlaceholder("Room name").fill("my room");
  await page.getByRole("button", { name: "Create from template" }).click();
  await page.locator(".room-head .title", { hasText: "my room" }).waitFor();
  await openFoundry();
  await name.fill("Agent-S");
  const ticked = await foundry.locator("label.check", { hasText: "my room" }).locator("input").isChecked();
  await shot("40_new_agent.png");
  await create.click();
  await members.filter({ hasText: "Agent-S" }).waitFor();
  record("A new agent is in the room you made it in", ticked && (await members.count()) === 5, `${await members.count()} members`);
  await post("@Agent-S are you here?");
  await said.filter({ hasText: "Agent-S" }).first().waitFor();
  record("It answers there", true);

  // The same name again.
  await openFoundry();
  await name.fill("agent-s");
  await foundry.getByText(/Agent-S already exists/).waitFor();
  record("The same name is explained before you press Create", await create.isDisabled());
  await name.fill("Agent-T");
  await foundry.locator("label.check", { hasText: "my room" }).locator("input").uncheck();
  record("An agent can't be made for no room", (await create.isDisabled()) && (await foundry.getByText(/Choose at least one room/).isVisible()));
  await page.keyboard.press("Escape");

  // In no room: its room is gone.
  await page.locator(".nav-room", { hasText: "my room" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: /Delete room/ }).click();
  await page.getByRole("dialog", { name: "Are you sure?" }).getByRole("button", { name: "Delete room" }).click();
  await page.locator(".nav-room", { hasText: "my room" }).waitFor({ state: "detached" });
  await page.locator(".nav-item", { hasText: "open-chat" }).click();
  await openFoundry();
  await name.fill("Agent-S");
  await foundry.getByText(/isn’t in any room/).waitFor();
  await shot("41_agent_in_no_room.png");
  await foundry.getByRole("button", { name: "🤖 Agent-S" }).click();
  await foundry.waitFor({ state: "detached" });
  await members.filter({ hasText: "Agent-S" }).waitFor();
  record("An agent that is in no room can be added to this one", true);

  // A deleted agent's name.
  await members.filter({ hasText: "Agent-S" }).click();
  await page.getByRole("complementary", { name: "Inspector" }).getByRole("button", { name: "Delete" }).click();
  await page.getByRole("dialog", { name: "Are you sure?" }).getByRole("button", { name: "Delete" }).click();
  await members.filter({ hasText: "Agent-S" }).waitFor({ state: "detached" });
  await openFoundry();
  await name.fill("Agent-S");
  await create.click();
  await members.filter({ hasText: "Agent-S" }).waitFor();
  record("The name of a deleted agent can be used again", true);
  await browser.close().catch(() => {});
} catch (e) {
  record("new agent GUI flow", false, String(e));
  await page?.screenshot({ path: path.join(shots, "39_stuck.png") }).catch(() => {});
} finally {
  try { execSync(`taskkill /PID ${child.pid} /T /F`, { stdio: "ignore" }); } catch {}
  server.close(); server.closeAllConnections();
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} new agent checks passed`);
  process.exit(failed ? 1 : 0);
}
