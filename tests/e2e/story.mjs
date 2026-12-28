// GUI test of Story rooms: the map shows only places you have seen, and typing a move moves you. Demo Mode, no model.
// Usage: node tests/e2e/story.mjs --exe <RoomLab.exe> [--shots <dir>]
import { spawn, execSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { chromium } from "playwright-core";

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const exe = arg("--exe");
if (!exe) { console.error("BLOCKED: --exe required"); process.exit(2); }
const shots = arg("--shots", path.join(process.cwd(), "docs", "screenshots"));
fs.mkdirSync(shots, { recursive: true });
const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "roomlab-story-"));
const port = 9339;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const record = (id, ok, note = "") => { results.push({ id, ok, note }); console.log(`${ok ? "PASS" : "FAIL"} ${id}${note ? " — " + note : ""}`); };

const child = spawn(exe, [], { env: { ...process.env, ROOMLAB_DATA_DIR: dataDir, WEBVIEW2_USER_DATA_FOLDER: path.join(dataDir, "webview"), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: "ignore" });
try {
  for (let i = 0; i < 120; i++) { try { if ((await fetch(`http://127.0.0.1:${port}/json/version`)).ok) break; } catch {} await sleep(250); }
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  let page;
  for (let i = 0; i < 80 && !page; i++) { page = browser.contexts().flatMap((c) => c.pages())[0]; if (!page) await sleep(250); }
  page.setDefaultTimeout(8000);
  await page.getByText("Welcome to RoomLab").waitFor({ timeout: 30000 });
  await page.getByRole("radio", { name: /Demo/ }).click();
  await page.getByRole("button", { name: "Explore Demo", exact: true }).click();

  const title = (name) => page.locator(".room-head .title", { hasText: name }).waitFor();
  const shot = (n) => page.screenshot({ path: path.join(shots, `${n}.png`) });
  const until = async (f) => { for (let i = 0; i < 100; i++) { if (await f()) return true; await sleep(100); } return false; };

  await title("commons");
  await page.locator(".topbar").getByRole("button", { name: /Sandbox/ }).click();
  await page.getByRole("dialog").locator("tr, .card, .row", { hasText: "S003_HIDDEN_PASSAGE" }).last().getByRole("button", { name: /Start/ }).click();
  await page.getByRole("tab", { name: "World" }).click();
  const map = page.locator("svg.map");
  await map.waitFor();
  const names = async () => (await map.locator("g.loc").evaluateAll((g) => g.map((x) => x.querySelector("text").textContent))).sort().join(", ");
  record("Operator view shows the whole map", (await names()).includes("Crypt"), await names());

  await page.getByRole("button", { name: /Operator view/ }).click();
  const fog = await until(async () => (await names()) === "Courtyard, Great Hall");
  record("Participant view shows only places you have seen", fog && !(await page.locator("body").innerText()).includes("Crypt"), await names());
  await shot("30_story_participant_map");

  const box = page.getByRole("textbox", { name: "Message", exact: true });
  const hint = page.locator(".composer .why");
  const mine = page.locator("article.msg", { has: page.locator(".kind.HUMAN") });
  await box.fill("move to the great hall");
  const said = (await hint.innerText()).includes("moves you to Great Hall");
  await shot("31_story_typed_move");
  await box.press("Enter");
  const moved = await until(async () => (await names()) === "Cellar, Courtyard, Great Hall, Library" && (await box.inputValue()) === "");
  record("Typing a move moves you, and nothing is said aloud", said && moved && (await mine.count()) === 0, await names());

  await box.fill("go to the great hall");
  await box.press("Enter");
  const refused = await page.getByText(/You didn't move/).first().waitFor().then(() => true, () => false);
  record("A move that can't be made says why and keeps your text", refused && (await box.inputValue()) === "go to the great hall" && (await mine.count()) === 0);

  await box.fill("“go to the library”");
  const quiet = (await hint.count()) === 0;
  await box.press("Enter");
  const spoken = await until(async () => (await mine.count()) === 1);
  record("In quotes it is said aloud", quiet && spoken && (await mine.first().innerText()).includes("go to the library") && (await names()) === "Cellar, Courtyard, Great Hall, Library");

  await page.getByRole("button", { name: /Participant view/ }).click();
  record("Back in operator view the whole map returns", await until(async () => (await names()).includes("Crypt")));

  // The Third Bell: story time, sound between rooms, and an ending that depends on you.
  await page.getByRole("button", { name: "New room" }).click();
  await page.getByRole("combobox", { name: "Room type" }).selectOption("THIRD_BELL");
  await page.getByRole("button", { name: "Create from template" }).click();
  await title("the-third-bell");
  const time = async () => (await page.locator(".clock .time").innerText()).replace(/[^\d:]/g, "");
  const chat = () => page.locator(".chat").innerText();
  await page.locator(".clock").waitFor();
  await page.getByRole("button", { name: "Play as participant" }).click();
  const opening = await until(async () => (await page.locator(".right").innerText()).includes("You keep the river gate") && !(await page.locator("body").innerText()).includes("West Wall"));
  record("The Third Bell opens with your part, the time and only your surroundings", opening && (await time()) === "23:30", await time());
  const pass = page.getByRole("button", { name: /Let 5 minutes pass/ });
  for (const t of ["23:35", "23:40", "23:45"]) { await pass.click(); await until(async () => (await time()) === t && (await pass.isEnabled())); }
  const heard = await chat();
  record("You hear two knocks, and nothing says a third was lost", (await time()) === "23:45" && heard.includes("Two hard knocks come through the iron pipe.") && heard.includes("The second bell rings") && !/three|patrol/i.test(heard), await time());
  await shot("37_third_bell_two_knocks");
  // A character's profile holds the secret of the scene.
  await page.locator(".nav-item", { hasText: "Vex" }).click();
  await page.getByRole("button", { name: "Close inspector" }).waitFor({ timeout: 5000 });
  const card = await page.locator(".insp").innerText();
  const direct = await page.evaluate(async () => {
    const call = window.__TAURI_INTERNALS__.invoke, run_id = (await call("list_runs"))[0].id;
    const got = await call("agent_inspector", { run_id, agent_id: "bell_vex" });
    const saved = await call("update_agent", { run_id, profile: got.profile }).then(() => "saved", (e) => String(e));
    return { text: JSON.stringify(got), saved };
  });
  record("Clicking a character doesn't give the story away", card.includes("Vex") && !/knock|patrol|retirement/i.test(card + direct.text) && direct.text.includes("lookout"));
  record("A character can't be edited or overwritten in participant view", (await page.getByRole("button", { name: "✎ Edit" }).isDisabled()) && direct.saved !== "saved", direct.saved);
  await shot("40_character_in_participant_view");
  await page.getByRole("button", { name: "Close inspector" }).click();
  await page.getByRole("combobox", { name: "Target" }).selectOption("gate_wheel");
  await page.getByRole("button", { name: "Set gate wheel to raised" }).click();
  const acted = await until(async () => (await chat()).includes("the river gate rises") && (await time()) === "23:50");
  record("Raising the gate takes one turn", acted, await time());
  const over = page.getByText("The scene is over");
  while (!(await over.count())) { if (await pass.isEnabled().catch(() => false)) await pass.click().catch(() => {}); await sleep(150); }
  const ended = await until(async () => (await chat()).includes("Two wakes cross"));
  record("At the third bell the scene ends with what your choice led to", ended && (await time()) === "00:00", await time());
  await shot("38_third_bell_the_end");
  const off = async () => (await page.locator(".right").getByRole("button", { name: /Set gate wheel|Knock|Take|Stairwell/ }).evaluateAll((b) => b.map((x) => x.disabled)));
  const act = await off();
  record("After the end nothing can be changed, and you can still look", act.length >= 3 && act.every(Boolean) && (await page.getByRole("button", { name: "🔍 Inspect" }).isEnabled()), `${act.length} buttons off`);
  await page.getByRole("button", { name: /Participant view/ }).click();
  const truth = await until(async () => (await page.locator(".right").innerText()).includes("three knocks on the iron pipe; second bell covers the last one"));
  record("Operator view shows what was really knocked and who heard what", truth);
  await page.getByText("Operator truth: who heard what").scrollIntoViewIfNeeded();
  await shot("39_who_heard_what");
  // Their last words are turns too.
  const waiting = () => page.evaluate(async () => {
    const call = window.__TAURI_INTERNALS__.invoke, { status } = await call("runtime_status", { run_id: (await call("list_runs"))[0].id });
    return status.queued_jobs + status.running_jobs;
  });
  await until(async () => (await waiting()) === 0);
  const logFile = await page.evaluate(async () => {
    const call = window.__TAURI_INTERNALS__.invoke, run_id = (await call("list_runs"))[0].id;
    return call("export_room_log", { run_id, room_id: (await call("list_rooms", { run_id })).find((r) => r.name === "the-third-bell").id });
  });
  const log = fs.readFileSync(logFile, "utf8");
  const numbers = [...log.matchAll(/^\| (Vex|Arin|Mira) \| (\d+) \| (\d+) \| (\d+) \| (\d+) \| (\d+) \| (\d+) \|/gm)].map((m) => m.slice(2).map(Number));
  record("The saved log says who spoke and what they did", numbers.length === 3 && numbers.every(([turns, spoke, acted, silent]) => turns === 7 && turns === spoke + acted + silent) && numbers.some((n) => n[1] > 0) && log.includes("knocked on the iron pipe three times"), JSON.stringify(numbers));
  await page.getByRole("button", { name: /Play again/ }).click();
  record("Playing again starts a new night in a new room", await until(async () => (await time()) === "23:30" && (await page.locator(".nav-item", { hasText: "the-third-bell" }).count()) === 2));

  // The cast can't be brought into a chat, where it would tell what it knows.
  await page.getByRole("button", { name: "New room" }).click();
  await page.getByRole("combobox", { name: "Room type" }).selectOption("COMMONS");
  await page.getByPlaceholder("Room name").fill("talk");
  await page.getByRole("button", { name: "Create from template" }).click();
  await title("talk");
  await page.getByRole("button", { name: /Operator view/ }).click();
  await page.getByRole("button", { name: /Participant view/ }).waitFor();
  await page.getByRole("button", { name: "Create agent" }).click();
  const foundry = page.getByRole("dialog");
  const listed = await until(async () => (await foundry.locator("option", { hasText: "Lumen" }).count()) > 0);
  const offer = await foundry.innerText() + (await foundry.locator("option").allInnerTexts()).join(" ");
  const forced = await page.evaluate(async () => {
    const call = window.__TAURI_INTERNALS__.invoke, run_id = (await call("list_runs"))[0].id;
    const room_id = (await call("list_rooms", { run_id })).find((r) => r.name === "talk").id;
    return call("set_membership", { run_id, room_id, agent_id: "bell_mira", member: true }).then(() => "added", (e) => String(e));
  });
  record("Story characters can't be added to a chat", listed && !/Vex|Mira|Arin/.test(offer) && forced.includes("stays in it"), forced);
  await shot("41_no_cast_in_foundry");

  await browser.close().catch(() => {});
} catch (e) {
  record("story GUI flow", false, String(e));
} finally {
  try { execSync(`taskkill /PID ${child.pid} /T /F`, { stdio: "ignore" }); } catch {}
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} story checks passed`);
  process.exit(failed ? 1 : 0);
}
