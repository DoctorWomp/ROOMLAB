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

  await browser.close().catch(() => {});
} catch (e) {
  record("story GUI flow", false, String(e));
} finally {
  try { execSync(`taskkill /PID ${child.pid} /T /F`, { stdio: "ignore" }); } catch {}
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} story checks passed`);
  process.exit(failed ? 1 : 0);
}
