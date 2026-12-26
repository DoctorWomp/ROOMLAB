// GUI test of beta.8: an agent with its own model, the test bench and the timeline.
// Uses a stand-in for LM Studio with two loaded models, so it says nothing about how well real models do.
// Usage: node tests/e2e/bench.mjs --exe <RoomLab.exe> [--shots <dir>]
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
const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "roomlab-bench-"));
const port = 9340;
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

  // ── an agent's own model ──
  const editY = async (choose) => {
    await page.locator(".nav-item.member", { hasText: "Agent-Y" }).click();
    await page.getByRole("complementary", { name: "Inspector" }).getByRole("button", { name: /Edit/ }).first().click();
    const d = page.getByRole("dialog", { name: /Edit Agent-Y/ });
    const pick = d.getByLabel(/^Model/);
    await pick.locator(`option[value="${choose}"]`).waitFor({ state: "attached" });
    await pick.selectOption(choose);
    await shot("30_own_model.png");
    await d.getByRole("button", { name: "Save changes" }).click();
    await d.waitFor({ state: "detached" });
    await page.getByRole("button", { name: "Close inspector" }).click();
  };
  await editY("model-two");
  await page.locator(".nav-item.member", { hasText: "Agent-Y" }).getByText("model-two").waitFor();
  await post("@Agent-X @Agent-Y which model are you?");
  await said.nth(1).waitFor();
  const by = async (who) => (await said.filter({ hasText: who }).last().innerText()).replace(/\s+/g, " ");
  record("Two agents in one room use two models", (await by("Agent-X")).includes("model-one") && (await by("Agent-Y")).includes("model-two"), `asked: ${lm.asked.join(", ")}`);

  lm.models = ["model-one"];
  let n = await said.count();
  await post("@Agent-Y are you still there?");
  const lost = page.locator(".banner.err", { hasText: "couldn’t answer you" });
  await lost.waitFor();
  record("When its model is unloaded, no other model speaks for it", (await said.count()) === n && lm.asked.filter((m) => m === "model-two").length === 1);
  await shot("31_own_model_missing.png");
  await page.getByRole("button", { name: /Observatory/ }).click();
  await page.getByRole("tab", { name: "Timeline" }).click();
  await page.locator(".tl-clip.FAILED").waitFor();
  record("A turn that failed is on the timeline as well", (await page.locator(".tl-clip.FAILED").count()) === 1);
  await page.getByRole("button", { name: /Observatory/ }).click();
  lm.models = ["model-one", "model-two"];
  await lost.getByRole("button", { name: "Try again" }).click();
  await said.nth(n).waitFor();
  record("Once it's back, Try again gets the answer", (await by("Agent-Y")).includes("model-two"));

  // ── timeline ──
  await page.getByRole("button", { name: /Observatory/ }).click();
  await page.getByRole("tab", { name: "Timeline" }).click();
  const area = page.locator(".tl");
  await area.locator(".tl-clip.SAID").nth(2).waitFor();
  const tracks = await area.locator(".tl-name").allInnerTexts();
  await area.locator(".tl-clip.SAID").first().click();
  const card = page.locator(".tl-card");
  await card.waitFor();
  const text = (await card.innerText()).replace(/\s+/g, " ");
  await card.getByRole("button", { name: /set off by/ }).click();
  const back = await card.innerText();
  record("The timeline shows each turn, what set it off and what followed", tracks.length === 3 && text.includes("worked") && text.includes("model-") && back.includes("which model are you?") && /→ Agent-[XY] spoke/.test(back), text.slice(0, 120));
  await shot("32_timeline.png");

  // ── test bench ──
  await page.getByRole("tab", { name: "Tests" }).click();
  await page.getByLabel(/^Questions/).selectOption("PUZZLES");
  await page.getByLabel(/^What to compare/).selectOption("MODEL");
  const start = page.getByRole("button", { name: /Start test/ });
  const early = await start.isDisabled();
  await page.getByLabel(/^Second model/).selectOption("model-two");
  await shot("33_new_test.png");
  await start.click();
  await page.getByRole("progressbar").waitFor();
  for (let i = 0; i < 60 && Number(await page.getByRole("progressbar").getAttribute("aria-valuenow")) < 3; i++) await sleep(200);
  await shot("34_test_running.png");
  const table = page.locator("table.t");
  // Answers RoomLab can't mark for certain have to be judged first.
  const judgeText = page.getByText(/need your judgement|Everything is judged/).first();
  await table.or(judgeText).first().waitFor({ timeout: 60000 });
  if (!(await table.isVisible())) {
    const blind = await page.locator(".bench-list + .card").innerText();
    record("Before judging, the results don't say which model answered", !/model-(one|two)/.test(blind));
    await page.locator(".bench-answer", { hasText: "439" }).first().getByRole("button", { name: "✔ Right" }).click();
    await page.getByText("✔ Right (you)").waitFor();
    await shot("35_judge.png");
    await page.getByRole("button", { name: "Show which is which" }).click();
    const yes = page.getByRole("button", { name: "Show the settings" });
    if (await yes.isVisible().catch(() => false)) await yes.click();
  }
  await table.waitFor();
  const rows = (await table.locator("tbody tr").allInnerTexts()).map((r) => r.replace(/\s+/g, " "));
  record("A test compares two models in fresh rooms", early && rows.length === 2 && rows[0].startsWith("model-one 1 of 10") && rows[1].startsWith("model-two 0 of 10"), rows.join(" | "));
  await shot("36_test_result.png");
  await page.getByRole("button", { name: "Save as a report" }).click();
  await page.getByText(/Saved: test_/).waitFor();
  const files = fs.readdirSync(dataDir, { recursive: true }).map(String);
  record("The report is saved, and no test room is left behind", files.some((f) => /test_\w+\.md$/.test(f)) && !files.some((f) => /work-/.test(f)));

  // Stop, and the chat is as it was.
  lm.delay = 1500;
  await start.click();
  await page.getByRole("button", { name: /Stop$/ }).click();
  await start.waitFor({ timeout: 20000 });
  await page.getByText("stopped by you").waitFor();
  await page.getByRole("button", { name: /Observatory/ }).click();
  await said.nth(n).waitFor();
  record("A test can be stopped, and your rooms are untouched", (await said.count()) === n + 1 && (await page.locator(".nav-item", { hasText: "test" }).count()) === 0, `${await said.count()} replies, as before`);
  await browser.close().catch(() => {});
} catch (e) {
  record("bench GUI flow", false, String(e));
  await page?.screenshot({ path: path.join(shots, "39_stuck.png") }).catch(() => {});
} finally {
  try { execSync(`taskkill /PID ${child.pid} /T /F`, { stdio: "ignore" }); } catch {}
  server.close(); server.closeAllConnections();
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} beta.8 checks passed`);
  process.exit(failed ? 1 : 0);
}
