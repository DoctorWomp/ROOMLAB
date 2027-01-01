// GUI test of web access: off until it is switched on, links that become pages everyone can read, Scout,
// and the list of what was asked for. Uses a stand-in for LM Studio and a pretend web on this computer.
// Usage: node tests/e2e/web.mjs --exe <RoomLab.exe> [--shots <dir>]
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
const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "roomlab-web-"));
const port = 9346;
const until = async (ok) => { for (let i = 0; i < 100; i++) { if (await ok()) return; await sleep(100); } throw new Error(`waited in vain: ${ok}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const record = (id, ok, note = "") => { results.push({ id, ok, note }); console.log(`${ok ? "PASS" : "FAIL"} ${id}${note ? " — " + note : ""}`); };

// ── the stand-ins ──
const asked = []; // what the model was asked
const server = http.createServer(async (req, res) => {
  const json = (code, body) => { res.writeHead(code, { "Content-Type": "application/json" }); res.end(JSON.stringify(body)); };
  if (req.url === "/v1/models") return json(200, { data: [{ id: "model-one", object: "model" }] });
  if (req.method !== "POST" || !req.url.startsWith("/v1/chat")) return json(404, {});
  let raw = "";
  for await (const c of req) raw += c;
  const body = JSON.parse(raw), all = JSON.stringify(body.messages);
  asked.push(all);
  const looks = all.includes("look up the bell for me") && !asked.some((a, i) => i < asked.length - 1 && a.includes("look up the bell for me"));
  const text = all.includes("You write searches") ? "QUESTION: How heavy is Big Ben?\nBig Ben"
    : all.includes("You check a list of statements") ? "1. YES\n2. NO"
    : all.includes("look things up for a chat") ? "The Great Bell weighs 13.7 tonnes [1]. It is made of cheese [1]."
    : all.includes("search for the bell yourself") && !asked.some((a, i) => i < asked.length - 1 && a.includes("search for the bell yourself")) ? JSON.stringify({ action: "SEARCH_WEB", message_text: "I was wondering as well.", args: { question: "how big is the bell?" } })
    : looks ? JSON.stringify({ action: "LOOK_UP", args: { question: "how heavy is the bell?" } }) : "Noted.";
  if (!body.stream) return json(200, { model: "model-one", choices: [{ message: { content: text }, finish_reason: "stop" }], usage: { prompt_tokens: 90, completion_tokens: 9 } });
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  res.end(`data: ${JSON.stringify({ model: "model-one", choices: [{ delta: { content: text } }] })}\n\ndata: ${JSON.stringify({ choices: [{ delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 900, completion_tokens: 40 } })}\n\ndata: [DONE]\n\n`);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const visits = [];
const web = http.createServer((req, res) => {
  const url = new URL(req.headers["x-asked-for"]);
  visits.push(url.href);
  const send = (kind, body) => { res.writeHead(200, { "Content-Type": kind }); res.end(body); };
  if (url.searchParams.has("gsrsearch")) return send("application/json", JSON.stringify({ query: { pages: [{ index: 1, title: "Big Ben", fullurl: "https://en.wikipedia.org/wiki/Big_Ben", extract: "Big Ben is a nickname." }] } }));
  if (url.searchParams.has("titles")) return send("application/json", JSON.stringify({ query: { pages: [{ title: "Big Ben", fullurl: "https://en.wikipedia.org/wiki/Big_Ben", extract: "Big Ben is a nickname.\nThe Great Bell weighs 13.7 tonnes." }] } }));
  if (url.pathname === "/bells") return send("text/html", `<title>All about bells</title><p>${"The bell of Farwick was cast in 1702 and still rings at noon. ".repeat(6)}</p>`);
  send("application/pdf", "%PDF");
});
await new Promise((r) => web.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}/v1`;

const child = spawn(exe, [], { env: { ...process.env, ROOMLAB_DATA_DIR: dataDir, ROOMLAB_WEB_TEST_PORT: String(web.address().port), WEBVIEW2_USER_DATA_FOLDER: path.join(dataDir, "webview"), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: "ignore" });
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
  const talk = page.getByLabel("How long they keep talking");
  const usual = await talk.inputValue();
  await talk.selectOption("UNTIL_PAUSED");
  await page.screenshot({ path: path.join(shots, "60_talk_length.png") });
  await page.getByRole("button", { name: /Open conversation on/ }).click(); // only answers to you, to count them
  await until(async () => (await talk.count()) === 0);
  await page.getByRole("button", { name: /Open conversation off/ }).click();
  record("How long they keep talking can be set, and is kept", usual === "SHORT" && (await talk.inputValue()) === "UNTIL_PAUSED");
  await page.getByRole("button", { name: /Open conversation on/ }).click();

  const box = page.getByRole("textbox", { name: "Message", exact: true });
  const said = page.locator("article.msg:not(.draft)").filter({ has: page.locator(".kind.AGENT") });
  const post = async (t) => { await box.fill(t); await box.press("Enter"); };
  const shot = (n) => page.screenshot({ path: path.join(shots, n) });

  const dialog = page.getByRole("dialog", { name: "Web access" });
  const allow = dialog.getByLabel(/Allow web access/), scout = dialog.getByLabel(/Scout in open-chat/);
  const mine = page.locator("article.msg").filter({ has: page.locator(".kind.HUMAN") });

  await box.fill("What is this? https://bells.example/bells");
  await page.getByText("Agents can’t see what is behind a link.").waitFor();
  await box.press("Enter");
  await said.first().waitFor();
  record("Off: a link stays closed, and the agents are told so", visits.length === 0 && asked.some((a) => a.includes("link not opened")), `${visits.length} visits`);

  await page.getByRole("button", { name: /Web off/ }).click();
  const locked = await scout.isDisabled();
  await allow.click();
  await until(() => scout.isEnabled());
  await scout.click();
  await page.locator(".nav-item.member", { hasText: "Scout" }).waitFor();
  await shot("60_web_access.png");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: /Web on/ }).waitFor();
  record("One switch allows it, and then Scout can be added", locked);

  await box.fill("And this one? https://bells.example/bells");
  await box.press("Enter");
  const card = mine.last().getByRole("button", { name: /All about bells/ });
  await card.waitFor();
  await card.click();
  await mine.last().getByText(/cast in 1702/).first().waitFor();
  await until(() => asked.some((a) => a.includes("cast in 1702")));
  record("On: the page goes out with the message and the agents read it", visits.length === 1 && asked.some((a) => a.includes("cast in 1702")) && (await mine.last().getByRole("button", { name: /Open in browser/ }).isVisible()));

  const n = await mine.count();
  await box.fill("https://bells.example/file.pdf");
  await box.press("Enter");
  await page.getByText(/bells.example wasn’t opened: this is a PDF/).waitFor();
  const held = (await mine.count()) === n && (await box.inputValue()).includes("file.pdf");
  await shot("61_link_not_opened.png");
  await box.press("Enter");
  await until(async () => (await mine.count()) > n);
  record("A page that can't be read is explained first, and the message can still go out", held);

  // Pasted, looked at, and taken off again.
  const before = visits.length;
  await box.fill("https://bells.example/bells");
  await box.evaluate((el) => el.dispatchEvent(new ClipboardEvent("paste", { bubbles: true })));
  await page.locator(".composer").getByText(/All about bells/).waitFor();
  await page.getByRole("button", { name: "Remove attachment" }).click();
  await box.press("Enter");
  await until(async () => (await mine.count()) > n + 1);
  record("A page taken off the message isn't opened again", visits.length === before + 1 && (await mine.last().locator(".file").count()) === 0);

  // Nothing is waiting any more, so the next question is Scout's alone.
  for (let i = 0; i < 100 && (await page.locator(".msg.draft").count()); i++) await sleep(100);
  await post("@Scout how heavy is Big Ben?");
  const answer = said.filter({ hasText: "13.7 tonnes [1]" });
  await answer.waitFor();
  const source = answer.getByRole("button", { name: /\[1\] Big Ben en\.wikipedia\.org/ });
  await source.click();
  await answer.locator(".file-text", { hasText: "Big Ben is a nickname." }).waitFor();
  await shot("62_scout.png");
  record("Scout answers with a source you can look into", true);
  await answer.getByRole("button", { name: "What it saw" }).click();
  await page.getByRole("dialog", { name: /What Scout saw/ }).getByText(/searched for/).waitFor();
  await page.getByRole("dialog", { name: /What Scout saw/ }).getByText(/It is made of cheese/).waitFor();
  record("What it searched and read is on its receipt", true);
  record("A sentence its source doesn't support is left out", !(await answer.innerText()).includes("cheese") && (await answer.innerText()).includes("One sentence left out"));
  await page.keyboard.press("Escape");

  const scouts = said.filter({ hasText: "13.7 tonnes" });
  await post("@Agent-X look up the bell for me");
  await said.filter({ hasText: "@Scout how heavy is the bell?" }).waitFor();
  await until(async () => (await scouts.count()) === 2);
  record("An agent can have something looked up", true);
  await post("@Agent-Y search for the bell yourself");
  const own = said.filter({ hasText: "🔎 how big is the bell?" });
  await own.getByRole("button", { name: /\[1\] Big Ben en\.wikipedia\.org/ }).waitFor();
  await shot("65_own_search.png");
  record("An agent can search by itself, with the question and the source in the chat", (await own.innerText()).includes("Agent-Y") && (await own.innerText()).includes("13.7 tonnes [1]"));
  await page.locator(".nav-item.member", { hasText: "Agent-X" }).click();
  await page.getByText("can search Wikipedia and ask Scout").waitFor();
  await page.getByRole("button", { name: "✎ Edit" }).click();
  const skill = page.getByLabel(/Can search Wikipedia and ask Scout/);
  await skill.scrollIntoViewIfNeeded();
  const was = await skill.isChecked();
  await skill.click();
  await shot("64_scout_switch.png");
  await page.getByRole("button", { name: "Save changes" }).click();
  await page.getByText("can't search Wikipedia or ask Scout").waitFor();
  record("Its profile has a switch for that", was);

  await page.getByRole("button", { name: /Web on/ }).click();
  await dialog.locator(".web-log tbody tr").nth(3).waitFor();
  const rows = await dialog.locator(".web-log tbody tr").allInnerTexts();
  await shot("63_web_log.png");
  record("Everything that was asked for is listed", rows.length === visits.length && rows.some((r) => r.includes("Search") && r.includes("Big Ben") && r.includes("Scout")), `${rows.length} rows, ${visits.length} visits`);
  await allow.click();
  await page.getByRole("button", { name: /Web off/ }).waitFor();
  await page.keyboard.press("Escape");
  const last = visits.length;
  await post("@Scout and how old?");
  await said.filter({ hasText: "Web access is switched off" }).waitFor();
  record("Switched off again, nothing goes out", visits.length === last);
  await browser.close().catch(() => {});
} catch (e) {
  record("web GUI flow", false, String(e));
  await page?.screenshot({ path: path.join(shots, "59_stuck.png") }).catch(() => {});
} finally {
  try { execSync(`taskkill /PID ${child.pid} /T /F`, { stdio: "ignore" }); } catch {}
  server.close(); server.closeAllConnections(); web.close(); web.closeAllConnections();
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} web checks passed`);
  process.exit(failed ? 1 : 0);
}
