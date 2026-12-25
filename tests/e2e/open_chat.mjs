// GUI test of the default agents with a REAL local model: connect at first start, then talk with
// Agent-X, Agent-Y and Agent-Z, show them a picture and a text file, and switch a scripted room over.
// Usage: node tests/e2e/open_chat.mjs --exe <RoomLab.exe> --model <id> [--file <notes.md> --ask <question> --expect <word>] [--opener] [--repeat <n>]
import { spawn, execSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { chromium } from "playwright-core";

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const exe = arg("--exe"), model = arg("--model"), base = arg("--base", "http://127.0.0.1:1234/v1");
if (!exe || !model) { console.error("BLOCKED: --exe and --model required"); process.exit(2); }
const shots = arg("--shots", path.join(process.cwd(), "docs", "screenshots"));
const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "roomlab-open-"));
const port = 9335;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const record = (id, ok, note = "") => { results.push({ id, ok, note }); console.log(`${ok ? "PASS" : "FAIL"} ${id}${note ? " — " + note : ""}`); };

const child = spawn(exe, [], { env: { ...process.env, ROOMLAB_DATA_DIR: dataDir, WEBVIEW2_USER_DATA_FOLDER: path.join(dataDir, "webview"), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: "ignore" });
try {
  for (let i = 0; i < 120; i++) { try { if ((await fetch(`http://127.0.0.1:${port}/json/version`)).ok) break; } catch {} await sleep(250); }
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  let page;
  for (let i = 0; i < 80 && !page; i++) { page = browser.contexts().flatMap((c) => c.pages())[0]; if (!page) await sleep(250); }

  await page.getByText("Welcome to RoomLab").waitFor({ timeout: 30000 });
  await page.getByRole("radio", { name: /Connect local inference/ }).click();
  await page.getByRole("textbox", { name: "Endpoint URL" }).fill(base);
  await page.getByRole("button", { name: "Test /models" }).click();
  await page.getByText(/model\(s\) reported/).waitFor({ timeout: 20000 });
  await page.locator("select").first().selectOption(model);
  await page.locator('input[type="number"]').first().fill("1200");
  await page.getByRole("button", { name: "Connect and start" }).click();
  await page.locator(".nav-item", { hasText: "open-chat" }).click();
  await page.locator(".room-head .title", { hasText: "open-chat" }).waitFor();
  await page.getByRole("button", { name: /Thinking on/ }).click();

  const box = page.getByRole("textbox", { name: "Message", exact: true });
  const said = page.locator("article.msg:not(.draft)").filter({ has: page.locator(".kind.AGENT") });
  const log = [];
  /** Post, then wait until the agents have finished talking. Returns what they said. */
  const talk = async (text) => {
    const from = await said.count();
    const t0 = Date.now();
    await box.fill(text);
    await box.press("Enter");
    const idle = async () => /\b0 queued/.test(await page.locator(".statusbar").innerText()) && /\b0 active/.test(await page.locator(".statusbar").innerText());
    for (let calm = 0; calm < 8 && Date.now() - t0 < 150000;) { await sleep(500); calm = ((await said.count()) > from || Date.now() - t0 > 20000) && (await idle()) ? calm + 1 : 0; }
    const out = [];
    for (let i = from; i < (await said.count()); i++) out.push({ who: await said.nth(i).locator(".name").innerText(), text: (await said.nth(i).locator(".body").innerText()).replace(/\s+/g, " ") });
    log.push({ human: text, seconds: Math.round((Date.now() - t0) / 100) / 10, replies: out });
    console.log(`\nYOU: ${text}\n${out.map((o) => `${o.who}: ${o.text}`).join("\n")}\n(${log.at(-1).seconds} s)`);
    return out;
  };

  const a = await talk("Hey all. I finally have a free weekend. Convince me to spend it on something other than sleeping.");
  record("Agents talk with you and with each other", new Set(a.map((m) => m.who)).size === 3 && a.length > 3 && a.length <= 6, `${a.length} replies`);
  await page.screenshot({ path: path.join(shots, "17_open_chat.png") });

  const png = await page.evaluate(() => {
    const c = Object.assign(document.createElement("canvas"), { width: 480, height: 300 }), g = c.getContext("2d");
    g.fillStyle = "white"; g.fillRect(0, 0, 480, 300);
    g.fillStyle = "#1e8a3c"; g.beginPath(); g.moveTo(130, 60); g.lineTo(220, 230); g.lineTo(40, 230); g.fill();
    g.fillStyle = "black"; g.font = "bold 64px sans-serif"; g.fillText("4817", 270, 170);
    return c.toDataURL("image/png").split(",")[1];
  });
  const files = page.locator('.composer input[type="file"]');
  await files.setInputFiles({ name: "sketch.png", mimeType: "image/png", buffer: Buffer.from(png, "base64") });
  await page.locator(".composer .badge", { hasText: "sketch.png" }).waitFor({ timeout: 10000 });
  const b = await talk("@Agent-Y what shape and colour is on the left here, and which number is on the right?");
  record("A default agent sees the picture", b[0]?.who === "Agent-Y" && /triang/i.test(b[0].text) && /green/i.test(b[0].text) && b[0].text.includes("4817"), `${b[0]?.who}: ${b[0]?.text.slice(0, 200)}`);

  const own = arg("--file");
  await files.setInputFiles(own ? own : { name: "trip.md", mimeType: "text/markdown", buffer: Buffer.from("# Trip\n\n- Ferry leaves at 06:40 from pier 9\n- Hotel: The Blue Heron\n") });
  await page.locator(".composer .badge", { hasText: "📄" }).waitFor({ timeout: 10000 });
  const c = await talk(`@Agent-Z ${arg("--ask", "when does the ferry leave, and where are we staying?")}`);
  record("A default agent reads the text file", c[0]?.who === "Agent-Z" && (own ? new RegExp(arg("--expect", "."), "i").test(c[0].text) : /6:40/.test(c[0].text) && /heron/i.test(c[0].text)), `${c[0]?.who}: ${c[0]?.text.slice(0, 300)}`);
  await page.screenshot({ path: path.join(shots, "18_open_chat_file.png") });

  // The same kind of question again and again: each has to be answered by the agent that was asked.
  const repeat = Number(arg("--repeat", 0));
  if (repeat) {
    await page.getByRole("button", { name: /Open conversation on/ }).click();
    let right = 0;
    for (let i = 0; i < repeat; i++) {
      const who = ["Agent-X", "Agent-Y", "Agent-Z"][i % 3];
      await files.setInputFiles({ name: `trip${i}.md`, mimeType: "text/markdown", buffer: Buffer.from(`# Trip ${i}\n\n- Ferry leaves at 0${i % 9 + 1}:2${i % 10} from pier ${i + 11}\n`) });
      await page.locator(".composer .badge", { hasText: "📄" }).waitFor({ timeout: 10000 });
      const r = await talk(`@${who} ${["what does the new file say about the ferry?", `read trip${i}.md and tell me the pier`, `open trip${i}.md. Which pier do I need?`][Math.floor(i / 3) % 3]}`);
      if (r.length === 1 && r[0].who === who && r[0].text.includes(String(i + 11))) right++;
    }
    record("Every question about a file is answered by the agent asked", right === repeat, `${right}/${repeat}`);
    await page.getByRole("button", { name: /Open conversation off/ }).click();
  }

  // Left alone, an agent brings something up by itself after a while (about a minute and a half).
  if (process.argv.includes("--opener")) {
    const turns = async () => Number((await page.locator(".statusbar").innerText()).match(/budget (\d+)\//)[1]);
    const [t0, before, at] = [await turns(), await said.count(), Date.now()];
    while ((await turns()) === t0 && Date.now() - at < 130000) await sleep(1000);
    const waited = Math.round((Date.now() - at) / 1000);
    await sleep(1500);
    const news = (await said.count()) > before ? (await said.nth(before).innerText()).replace(/\s+/g, " ") : "(took a turn, chose silence)";
    record("An agent takes the initiative when the chat goes quiet", (await turns()) > t0 && waited > 60, `after ${waited} s: ${news.slice(0, 260)}`);
  }

  // A scenario starts scripted. One click hands its agents to the model.
  await page.getByRole("button", { name: /Sandbox/ }).click();
  await page.locator(".card", { hasText: "C001_SIGNAL_BID" }).getByRole("button", { name: "Start" }).click();
  await page.locator(".banner.demo").waitFor({ timeout: 10000 });
  await page.screenshot({ path: path.join(shots, "19_use_model_button.png") });
  await page.getByRole("button", { name: `Use ${model}` }).click();
  await page.locator(".banner.demo").waitFor({ state: "detached", timeout: 10000 });
  const badges = await page.locator(".nav-item.member .badge").allTextContents();
  record("One click switches scripted agents to the model", badges.filter((x) => x.includes("model")).length === 3, badges.join(" | "));
  const fit = await page.evaluate(() => [innerWidth, innerHeight, ...[...document.querySelectorAll(".topbar, .statusbar")].map((e) => new Set([...e.children].filter((x) => x.offsetHeight > 2).map((x) => Math.round(x.getBoundingClientRect().top + x.offsetHeight / 2))).size)]);
  record("The window still fits after the names in the bars changed", fit[2] === 1 && fit[3] === 1, fit.join(", "));
  fs.writeFileSync(path.join(shots, "open_chat_log.json"), JSON.stringify(log, null, 2));
  await browser.close().catch(() => {});
} catch (e) {
  record("open chat GUI flow", false, String(e));
} finally {
  try { execSync(`taskkill /PID ${child.pid} /T /F`); } catch {}
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} open chat checks passed`);
  process.exit(failed ? 1 : 0);
}
