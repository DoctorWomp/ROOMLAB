// GUI test with a REAL local model (T20/T21 M-path): first-run "Connect local inference",
// create a model-backed agent in the Agent Foundry, mention it, observe the streamed draft
// and the committed message labelled with the model id. Requires a running LM Studio/Ollama.
// Usage: node tests/e2e/real_model.mjs --exe <RoomLab.exe> --model <id> [--allowance 1200] [--base http://127.0.0.1:1234/v1]
import { spawn, execSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { chromium } from "playwright-core";

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const exe = arg("--exe"), model = arg("--model"), allowance = arg("--allowance", "1200"), base = arg("--base", "http://127.0.0.1:1234/v1");
if (!exe || !model) { console.error("BLOCKED: --exe and --model required"); process.exit(2); }
const shots = arg("--shots", path.join(process.cwd(), "docs", "screenshots"));
const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "roomlab-real-"));
const port = 9334;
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
  const opts = await page.locator("select").first().locator("option").allTextContents();
  record("T19 GUI lists actual model ids from /models", opts.some((o) => o.includes(model)), opts.join(" | "));
  await page.locator("select").first().selectOption(model);
  await page.locator('input[type="number"]').first().fill(String(allowance));
  await page.screenshot({ path: path.join(shots, "10_first_run_connect_lmstudio.png") });
  await page.getByRole("button", { name: "Connect and start" }).click();
  await page.getByText("Members").waitFor({ timeout: 20000 });

  await sleep(1500);
  const fit = await page.evaluate(async () => {
    const wide = [...document.querySelectorAll(".topbar, .statusbar")].filter((e) => e.scrollWidth > e.clientWidth || new Set([...e.children].filter((c) => c.offsetHeight > 2).map((c) => Math.round(c.getBoundingClientRect().top + c.offsetHeight / 2))).size > 1).map((e) => e.className);
    const d = document.documentElement;
    return { ok: !wide.length && d.scrollWidth <= d.clientWidth && d.scrollHeight <= d.clientHeight, note: `${innerWidth}x${innerHeight}, bars that don't fit: ${wide.join(", ") || "none"}` };
  });
  record("Window opens large enough for the whole interface", fit.ok, fit.note);

  // Create a model-backed agent in the Foundry.
  const createAgent = async (name, icon) => {
    await page.getByRole("button", { name: "Create agent" }).click();
    await page.getByText("Agent Foundry").waitFor();
    await page.locator("label.field", { hasText: "Display name" }).locator("input").fill(name);
    await page.locator("label.field", { hasText: "Icon" }).locator("input").fill(icon);
    await page.locator("label.field", { hasText: "Persona" }).locator("textarea").fill("Warm, brief, curious. Answers in one or two sentences.");
    await page.locator("label.check", { hasText: "commons" }).locator("input").check();
    await page.getByRole("button", { name: "Create agent" }).last().click();
    await page.locator(".nav-item", { hasText: name }).waitFor({ timeout: 10000 });
  };
  await createAgent("Nova", "✨");
  record("T13 agent created in Foundry (L1, local/default)", true);

  const box = page.getByRole("textbox", { name: "Message", exact: true });
  await box.fill("@Nova what's a good name for a houseplant? One sentence please.");
  await box.press("Enter");
  let sawDraft = false;
  try {
    await page.locator(".msg.draft").first().waitFor({ timeout: 240000 });
    sawDraft = true;
    await sleep(400);
    await page.screenshot({ path: path.join(shots, "11_real_model_streaming_draft.png") });
  } catch {}
  record("T20 streamed draft visible while generating", sawDraft);
  const novaMsg = page.locator("article.msg").filter({ hasText: "Nova" }).filter({ hasText: model }).first();
  await novaMsg.waitFor({ timeout: 300000 });
  await sleep(800);
  const txt = await novaMsg.innerText();
  await page.screenshot({ path: path.join(shots, "12_real_model_reply.png") });
  record("T21 real model reply committed with model id label (not DEMO)", !txt.includes("DEMO") && txt.includes(model), txt.replace(/\s+/g, " ").slice(0, 200));
  const drafts = await page.locator(".msg.draft").count();
  record("T20 draft cleared after final commit", drafts === 0);

  // T51: the model must describe shapes it could only know from the pixels. WebP also proves conversion.
  const webp = await page.evaluate(() => {
    const c = Object.assign(document.createElement("canvas"), { width: 480, height: 300 }), g = c.getContext("2d");
    g.fillStyle = "white"; g.fillRect(0, 0, 480, 300);
    g.fillStyle = "#1e8a3c"; g.beginPath(); g.moveTo(130, 60); g.lineTo(220, 230); g.lineTo(40, 230); g.fill();
    g.fillStyle = "black"; g.font = "bold 64px sans-serif"; g.fillText("4817", 270, 170);
    return c.toDataURL("image/webp", 0.95).split(",")[1];
  });
  await page.locator('input[type="file"]').setInputFiles({ name: "holiday.webp", mimeType: "image/webp", buffer: Buffer.from(webp, "base64") });
  await page.getByText("holiday.webp").waitFor({ timeout: 10000 });
  await box.fill("@Nova what shape and colour is on the left, and what number is written on the right?");
  await box.press("Enter");
  const before = await page.locator("article.msg").filter({ hasText: model }).count();
  const reply = page.locator("article.msg").filter({ hasText: model }).nth(before);
  await reply.waitFor({ timeout: 300000 });
  const seen = (await reply.innerText()).toLowerCase();
  await sleep(500);
  await page.screenshot({ path: path.join(shots, "14_real_model_sees_picture.png") });
  record("T51 real model describes the attached picture", seen.includes("triang") && seen.includes("green") && seen.includes("4817"), seen.replace(/\s+/g, " ").slice(0, 220));

  // The default agents use the model too, without any setup.
  const badges = await page.locator(".nav-item.member .badge").allTextContents();
  record("Default agents use the connected model", badges.filter((b) => b.includes("model")).length >= 4 && !badges.some((b) => b.includes("DEMO")), badges.join(" | "));

  // Thinking switch: the next reply is labelled with how it was made, and how long it took.
  const replies = page.locator("article.msg:not(.draft)").filter({ hasText: model });
  const labelled = async (n) => { await replies.nth(n).waitFor({ timeout: 300000 }); return (await replies.nth(n).innerText()).replace(/\s+/g, " "); };
  const thinkingOn = await replies.nth(0).innerText();
  let n = await replies.count();
  await page.getByRole("button", { name: /Thinking on/ }).click();
  await page.getByRole("button", { name: /Thinking off/ }).waitFor({ timeout: 5000 });
  await box.fill("@Nova suggest a name for a goldfish.");
  await box.press("Enter");
  const off = await labelled(n);
  record("P3 thinking switch changes the next reply, and replies are labelled", /thinking on/.test(thinkingOn) && /thinking off/.test(off), off.slice(0, 200));

  // Quick questions while the agent is busy: every one gets its own answer.
  n = await replies.count();
  for (const q of ["what is the capital of Peru?", "what is the capital of Norway?", "what is the capital of Kenya?"]) {
    await box.fill(`@Nova ${q}`);
    await box.press("Enter");
    await page.locator("article.msg").filter({ hasText: q }).first().waitFor({ timeout: 10000 });
  }
  const three = [await labelled(n), await labelled(n + 1), await labelled(n + 2)];
  record("P3 three quick questions get three answers in order", ["Lima", "Oslo", "Nairobi"].every((c, i) => three[i].includes(c)), three.map((t) => t.slice(-60)).join(" | "));
  await page.screenshot({ path: path.join(shots, "15_every_question_answered.png") });

  // Nova still has the picture in view and Orion doesn't. Together they once stalled the model server.
  await createAgent("Orion", "🔭");
  n = await replies.count();
  let t0 = Date.now();
  await box.fill("@Nova @Orion name one good thing about rain.");
  await box.press("Enter");
  const mixed = [await labelled(n), await labelled(n + 1)];
  record("P3 a picture reply and a text reply both finish", mixed.some((m) => m.includes("Nova")) && mixed.some((m) => m.includes("Orion")), `${((Date.now() - t0) / 1000).toFixed(1)} s`);

  // Two agents who never saw the picture write at the same time.
  await createAgent("Vega", "🎻");
  n = await replies.count();
  await box.fill("@Orion @Vega describe your ideal rainy afternoon in about eighty words.");
  await box.press("Enter");
  // Poll from here: the app's content policy blocks waitForFunction.
  const drafting = page.locator(".msg.draft");
  let both = false;
  for (let i = 0; i < 1200 && !both; i++) { both = (await drafting.count()) >= 2; if (!both) await sleep(50); }
  await page.screenshot({ path: path.join(shots, "16_two_agents_at_once.png") });
  await labelled(n + 1);
  record("P3 two agents write at the same time", both);
  // Metrics tab shows measured latency.
  await page.getByRole("button", { name: /Observatory/ }).click();
  await page.getByRole("tab", { name: "Metrics" }).click();
  await sleep(1500);
  await page.screenshot({ path: path.join(shots, "13_observatory_measured_metrics.png") });
  const metrics = await page.locator("table.t").innerText();
  record("T64 measured latency shown from real calls", /first visible token/.test(metrics), metrics.replace(/\s+/g, " ").slice(0, 160));
  await browser.close().catch(() => {});
} catch (e) {
  record("real-model GUI flow", false, String(e));
} finally {
  try { execSync(`taskkill /PID ${child.pid} /T /F`); } catch {}
  fs.writeFileSync(path.join(shots, "real_model_results.json"), JSON.stringify({ when: new Date().toISOString(), model, results }, null, 2));
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n${results.length - failed}/${results.length} real-model GUI checks passed`);
  process.exit(failed ? 1 : 0);
}
