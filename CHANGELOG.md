# Changelog

## 0.1.0-beta.4 — 2026-12-24
- **Fixed:** when you sent an agent several messages before it could reply, only the last one was answered. Now each gets its own reply, in order.
- **Fixed:** questions waiting longer than 10 minutes, for example while paused, were dropped without a word.
- **Fixed:** a correct answer was thrown away if the agent attached a malformed reaction, such as a single emoji. The reaction is dropped and the message stays.
- **Fixed:** an action RoomLab couldn't carry out, such as a sum the calculator can't read, ended the turn in silence. The agent now gets one more try.
- **Added:** thinking on/off button next to Send, a setting, and an override per agent. Each model reply shows how long it took and whether thinking was on.
- **Added:** several agents can use the model at once (Settings → Inference, default 2, up to 4). A reply that includes pictures runs alone.
- **Fixed:** the closed inspector panel gave the whole page a sideways scroll bar.
- **Added:** the window opens wide enough to show the whole interface, up to the size of your screen. If it is made smaller, the bars wrap onto a second line instead of scrolling.
- **Changed:** Cancel stops every reply being written, not just one.
- Databases upgrade automatically on first start, after a backup (`roomlab.sqlite.bak-v2`).

## 0.1.0-beta.3 — 2026-12-24
- **Added:** agents whose model can see now receive the pictures you attach, up to the four most recent. PNG, JPEG, WebP and GIF all work. Pictures follow the same privacy rule as text.
- **Added:** Settings → Inference → Pictures (Auto, Always send, Never send).
- **Fixed:** errors a model server reports in the middle of a reply were ignored; they are now shown.
- **Fixed:** a picture attached in a Story room was dropped without a word. The button is now off there.

## 0.1.0-beta.2 — 2026-12-24
- **Fixed (backups):** closing RoomLab now leaves every chat in `roomlab.sqlite`. Before, recent chats could sit only in `roomlab.sqlite-wal`. After a crash they are merged on the next start.
- **Fixed (packaging):** the packaging script refuses to run if its output folder contains saved chats or exports.
- **Fixed (privacy):** an agent answering a direct message posted its reply to the whole room. Replies now go only to the person who asked.
- **Fixed:** confirmations (deleting an agent, opening operator truth in a trial) went ahead without asking, and export messages never appeared.
- **Added:** private messages, notes and worker reports are kept out of public turns. Release them with "Share with room" or "OK to use in public".
- **Added:** optional "Trusted discretion" room setting for experiments, with a visible warning label.
- **Changed:** a DM and a public question waiting for the same agent are both answered. Turns in different rooms no longer replace each other.
- **Changed:** Guild assignments are posted in the room; a worker's report is private until you share it.
- **Changed:** in Story, whispering to a character gets a whispered reply.
- Databases upgrade automatically on first start, after a backup (`roomlab.sqlite.bak-v1`). The older app has not been tested with an upgraded database; restore the backup to go back.

## 0.1.0-beta.1 — 2026-11-02
First functional beta built from the ROOMLAB Master Build Blueprint v1.0 (gates G0–G8).
- Rust trusted core with SQLite event log, rooms, agents, observation-mediated contexts, scheduler,
  spawn governor, world authority, knowledge ACL + FTS5, S1 tool broker, Crucible, experiments.
- OpenAI-compatible streaming gateway; managed llama-server supervisor; reasoning allowance.
- Tauri 2 + React UI: first-run wizard, chat, Agent Foundry, Guild org/tasks, Story world, Crucible,
  Observatory, settings, diagnostics.
- Portable Windows packaging scripts; GUI tests against the real executable.
- Fixed during testing: scheduler aging cap could starve lowest-priority jobs (T16); demo quotes
  re-triggered mentions; thinking models returned empty replies without a reasoning allowance.
