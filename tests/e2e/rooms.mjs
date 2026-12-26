// GUI test of deleting and restoring rooms, times on messages, and your own name and icon. Demo Mode, no model.
// Usage: node tests/e2e/rooms.mjs --exe <RoomLab.exe> [--shots <dir>]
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
const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "roomlab-rooms-"));
const port = 9338;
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

  const nav = (name) => page.locator(".nav-room", { hasText: name });
  const title = (name) => page.locator(".room-head .title", { hasText: name }).waitFor();
  const shot = (n) => page.screenshot({ path: path.join(shots, `${n}.png`) });
  const dialog = (name) => page.getByRole("dialog", { name });
  const until = async (f) => { for (let i = 0; i < 100; i++) { if (await f()) return true; await sleep(100); } return false; };
  const bin = page.getByRole("button", { name: /Deleted rooms/ });

  await title("commons");
  const box = page.getByRole("textbox", { name: "Message", exact: true });
  await box.fill("hello all, remember the blue door");
  await box.press("Enter");
  await page.locator("article.msg", { has: page.locator(".kind.AGENT") }).first().waitFor();
  const human = page.locator("article.msg", { has: page.locator(".kind.HUMAN") }).first();
  const t = human.locator("time");
  const iso = await t.getAttribute("datetime");
  const shown = await page.evaluate((i) => new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" }).format(new Date(i)), iso);
  record("Every message shows its time, with the full date on hover", Math.abs(Date.now() - Date.parse(iso)) < 60000 && (await t.innerText()) === shown && /20\d\d/.test(await t.getAttribute("title")) && (await page.locator("article.msg:not(.draft) time").count()) === (await page.locator("article.msg:not(.draft)").count()), `${await t.innerText()} · ${await t.getAttribute("title")}`);

  // Your name and icon.
  await page.locator(".nav-item.member", { hasText: "Human" }).click();
  await page.getByRole("button", { name: /Edit name and icon/ }).click();
  await dialog("You").getByLabel(/Your name/).fill("Womp");
  await dialog("You").getByRole("button", { name: "Choose an icon" }).click();
  await dialog("You").getByRole("button", { name: "Use 🤠" }).click();
  await shot("27_edit_you");
  await dialog("You").getByRole("button", { name: "Save" }).click();
  const mine = await until(async () => (await human.innerText()).includes("Womp") && (await human.locator(".avatar").innerText()) === "🤠" && (await page.locator(".nav-item.member", { hasText: "Womp" }).innerText()).includes("🤠") && (await page.locator(".insp").innerText()).includes("Womp"));
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  const inSettings = (await dialog("Settings").getByLabel(/Your name/).inputValue()) === "Womp" && (await dialog("Settings").getByRole("button", { name: "Choose an icon" }).innerText()).includes("🤠");
  await page.keyboard.press("Escape");
  record("Your name and icon change in the chat, the member list, the side panel and Settings", mine && inSettings);

  // The menu: by right click, and by its button.
  const item = page.getByRole("menuitem", { name: /Delete room/ });
  await nav("commons").click({ button: "right" });
  await item.waitFor();
  await shot("28_room_menu");
  await page.keyboard.press("Escape");
  const closed = !(await item.isVisible());
  await nav("commons").hover();
  await nav("commons").getByRole("button", { name: /Options/ }).click();
  await item.click();
  await dialog("Are you sure?").getByRole("button", { name: "Cancel" }).click();
  await sleep(300);
  record("Right-click or ⋯ opens the room's menu, and Cancel deletes nothing", closed && (await nav("commons").count()) === 1 && !(await bin.isVisible()));

  await page.locator("article.msg.draft").waitFor({ state: "detached" });
  await until(async () => { const a = await page.locator("article.msg").count(); await sleep(1500); return a === (await page.locator("article.msg").count()); });
  const said = await page.locator("article.msg").count();
  const del = async (name) => { await nav(name).click({ button: "right" }); await item.click(); await dialog("Are you sure?").getByRole("button", { name: "Delete room" }).click(); await nav(name).waitFor({ state: "detached" }); };
  await del("commons");
  await title("open-chat");
  record("A deleted room leaves the list and the next one opens", (await bin.innerText()).includes("(1)"));

  await bin.click();
  await dialog("Deleted rooms").getByRole("group", { name: "commons" }).waitFor();
  await shot("29_deleted_rooms");
  await dialog("Deleted rooms").getByRole("button", { name: "Restore" }).click();
  await title("commons");
  await page.getByText("remember the blue door").first().waitFor();
  record("Restored, it opens with every message and member", (await page.locator("article.msg").count()) === said && (await page.locator(".nav-item.member").count()) === 4 && !(await bin.isVisible()), `${said} messages`);

  await del("commons");
  await bin.click();
  await dialog("Deleted rooms").getByRole("button", { name: "Delete for good" }).click();
  await dialog("Are you sure?").waitFor();
  await page.keyboard.press("Escape");
  const still = await until(async () => !(await dialog("Are you sure?").isVisible())) && await dialog("Deleted rooms").getByRole("group", { name: "commons" }).isVisible();
  await dialog("Deleted rooms").getByRole("button", { name: "Delete for good" }).click();
  await dialog("Are you sure?").getByRole("button", { name: "Delete for good" }).click();
  await page.getByText("There are no deleted rooms.").waitFor();
  await page.keyboard.press("Escape");
  record("Deleting for good asks first, and Escape only closes the question", still && !(await bin.isVisible()));

  await del("open-chat");
  await page.getByText("No rooms yet").waitFor();
  await bin.click();
  await dialog("Deleted rooms").getByRole("button", { name: "Restore" }).click();
  await title("open-chat");
  record("Even the last room can be deleted and brought back", true);
  await browser.close().catch(() => {});
} catch (e) {
  record("rooms GUI flow", false, String(e));
} finally {
  try { execSync(`taskkill /PID ${child.pid} /T /F`, { stdio: "ignore" }); } catch {}
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} room checks passed`);
  process.exit(failed ? 1 : 0);
}
