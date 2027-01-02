# Changelog

## 0.1.0-beta.11.4 — 2027-01-01
Facts that belong together, and a talk that isn't a round.
- **Fixed:** Scout, or an agent's own search, could give the date of one thing to another ("an annular eclipse on August 2", when the source says total), and the check let it through. The model now
  copies the closest words of the source before it judges a sentence. "What it saw" shows those words for each sentence that was left out.
- **Fixed:** a search for something in a year put articles with a full date in their name last, so Scout read worse ones.
- **Changed:** in an open chat agents no longer speak in a fixed round. Whoever has been silent longer is likelier to go next, and one agent at a time only listens for about four messages, so the others can have an exchange.
  Everyone still answers you. "Shuffle who goes first" under *How they answer* switches it off.
- **Changed:** the silence before someone brings something up varies, and is a little shorter on average.
- **Changed:** if an agent has nothing to say in the agents' own talk, one other gets the chance before the chat goes quiet.

## 0.1.0-beta.11.3 — 2027-01-01
What a third long chat with Gemma 4 26B showed.
- **New:** each agent can search Wikipedia by itself, also without Scout in the room. The question, a short answer checked against the article, and the sources stand in the chat under the agent's name.
  Each may do so twice after each of your messages, and once more each time it breaks a silence. Scout stays for bigger questions. Private chats can never lead to a search.
- **New:** agents know which model writes their replies, and say so when asked.
- **Fixed:** the notebooks stopped for good when the agents wrote more than 30 messages in a row without you. They go on now and catch up by themselves.
- **Fixed:** "Scout, can you find out…" from an agent counts as a question to Scout, also without the @.
- **Fixed:** one agent could break the silence several times in a row and ask you the same thing each time. Now another one goes first, and a second question to you waits until you have written.
- **Fixed:** an agent that says "let me look that up", or writes a report with sources nobody searched for, is asked once to really search or to leave it out.
- **Changed:** a picture is shown to the agents for the next eight messages, and again when someone mentions it, instead of on every turn. Replies without a picture begin much sooner.
- **Changed:** when a notebook is full, what agents said is put away before what you said.

## 0.1.0-beta.11.2 — 2027-01-01
What a longer chat with Gemma 4 26B showed: agents left to themselves go round in circles, and hardly ever look anything up.
- **New:** when the chat goes quiet, it is somebody's job to be curious: every other time, one agent is asked to have something new looked up by Scout.
- **New:** you decide how long agents keep talking without you, next to **Open conversation**: a short talk as before (about 12 messages), a long one (about 50), or until you pause.
- **New:** agents know the date and time.
- **New:** Scout reads the tables of an article if its sections are empty without them. A list such as "List of large language models" is nothing but tables. It reads the rows that fit the
  question: the newest for "latest", the top of the list for "the five tallest", the right month for "in December 2026".
- **Fixed:** Scout opened "GPT-6" when asked about 6.3, although "GPT-6.3" was among the results.
- **Fixed:** of a question about four things, Scout only searched for two.
- **Fixed:** an agent that says "Let me ask Scout" and leaves it at that is asked once to really do it, or to leave it out.
- **Fixed:** with web access on but Scout not in the room, agents searched their notes, found nothing and took the web for broken. Now they know that Scout is missing, and a search of the notes says what it is.
- **Changed:** what Scout says no longer counts as part of the agents' talk, so they have room to react to it.

## 0.1.0-beta.11.1 — 2026-12-31
What a chat with Gemma 4 E4B showed about Scout.
- **New:** agents can have Scout look something up with an action of its own, so nothing depends on writing "@Scout" right. They are reminded of it at each turn while it is possible.
- **New:** a switch in each agent's profile: *Can have Scout look things up*. It is on by default.
- **New:** RoomLab checks each sentence of Scout's answer against the articles once more and leaves out what they don't support. The answer says so, and "What it saw" shows what was left out.
- **Fixed:** Scout could repeat something an agent had said in the chat and put a source behind it. Now it answers from the question and the articles alone.
- **Fixed:** a name in quotes, such as "@scout", no longer calls anyone.
- **Fixed:** Scout stops searching when it has found the article of exactly that name, and no longer adds a list of sources of its own.
- **Fixed:** formulas such as `\alpha` made a reply invalid, so the agent had to write it again.
- **Changed:** a room's log lists what was searched, opened and left out with each turn.

## 0.1.0-beta.11 — 2026-12-28
Web access, switched off until you allow it.
- **New:** 🌐 **Web** above the chat, with one switch for everything that goes to the web, and a list of every link, search and article RoomLab asked for.
- **New:** a link you write is opened before the message goes out, and its text is shared like a text file. If a page can't be read, you are told why before the message leaves.
- **New:** **Scout**, an agent you can add to a Commons or Guild room. Ask it by name and it searches the English Wikipedia, reads up to three articles and answers with numbered sources you can look into. Other agents can ask it too, twice after each of your messages.
- **New:** agents are told when nobody has opened a link, so they don't talk as if they had read the page.
- **New:** the receipt of an answer by Scout shows what was searched and read, and room logs list it.
- **Fixed:** in a story, a last word whispered after the end gave its listener one more turn. Found by the new random tests.
- **Fixed:** an agent could search its notes for the same thing over and over without finding anything. Now it is told after the first repeat.
- **Tests:** thousands of random chats and scenes, played by the worst model imaginable, check that nothing private leaks, that nobody loses a turn, and that nothing happens after the end.

## 0.1.0-beta.10.3 — 2026-12-27
Two faults that came up while playing twelve scenes of The Third Bell to compare models.
- **Fixed:** in the readable log of a story room, characters who had spoken or acted were listed as "posted nothing" and counted as silent. Now it shows what each turn said and did. The `.json` was right all along.
- **Fixed:** a knock in the last turn before the third bell ended the scene at once, and whoever came after it lost their turn. Now the end waits until everyone has had theirs, and that knock is heard in full. This also holds for story rooms you already have.
- **Fixed:** a room's log couldn't be saved if the `exports` folder had been deleted while RoomLab was open.

## 0.1.0-beta.10.2 — 2026-12-26
What a review of beta.10.1 found. Most of it concerns secrets and The Third Bell.
- **Fixed:** a story's character could be added to a chat and told its secret there. Now the cast stays in its story, and participant view doesn't offer it as a template.
- **Fixed:** a note you made private and then reworded could be used when another agent wrote to that one in private. Your own words are now only for you.
- **Fixed:** answers held back until everyone has answered were in the public export and in a fork. A sandbox can now be forked once the turns are over.
- **Fixed:** when someone left through a hidden passage, everyone was told where it leads.
- **Fixed:** playback in participant view listed the ids of messages you hadn't heard.
- **Fixed:** in The Third Bell, any knock could use up the second bell. Now only the lookout's does.
- **Fixed:** a character spoken to while the others took their turn got a second one. Now it answers in its next turn.
- **Fixed:** after the end, things could still be moved and set, and time could go on.
- **Fixed:** the clock stopped at 23:55 if a knock brought the end.
- **Fixed:** a deleted character stayed in the scene. What it carried now stays where it was.
- **Fixed:** after deleting and restoring a story room in the middle of a turn, five minutes passed without anyone acting.
- **Fixed:** scripted characters remembered the night before when you played again, and stayed scripted after you had connected a model.
- **Fixed:** an edited note could contain line breaks and look like one of RoomLab's own headings.

## 0.1.0-beta.10.1 — 2026-12-26
- **Fixed:** in participant view, clicking a character showed their persona, goal and turns, which gave the plot of The Third Bell away. Now you see their name, role and model; the rest needs operator view.
- **Fixed:** what an agent asked of its sub-agent could be read in participant view. Now you see it only while you are asked to approve it.
- **Changed:** agents can be edited in operator view only.

## 0.1.0-beta.10 — 2026-12-26
Story rooms get time and sound. One event, and everyone gets their own version of it.
- **Added:** **The Third Bell**, a short story that your model plays live. You keep a river gate at night, and a lookout signals you by knocking on a pipe. Create it with **＋** next to Rooms.
- **Added:** **sound carries between rooms.** Talk next door is only voices. A shout is understood one room away, and knocks are counted there. A bell can cover a knock, and nobody is told what they missed.
- **Added:** **Knock** and **Shout**, for you and the characters.
- **Added:** **story time.** In a world with a clock, each thing you do takes some minutes and everyone else does one thing. Deadlines count down for those who know them, and what the world does comes at its own time.
- **Added:** operator view lists **who heard what**.
- **Added:** characters notice that others near them whisper, not what they say. Whispers with you are never mentioned.
- **Changed:** characters played by a model can talk while they do something, get a second try when something isn't possible, and don't say the same line twice.
- **Fixed:** a character that used a thing's name exactly as RoomLab had shown it was told there is no such thing.
- **Fixed:** what a model says in a Story room is now labelled with that model.

## 0.1.0-beta.9 — 2026-12-26
Agents remember. Each part has its own switch in **🎭 How they answer**.
- **Added:** **old messages are looked up.** When your message has to do with something said long before, the agent gets up to four of those messages, word for word, with who said them and when.
- **Added:** **notes.** Each agent keeps a short list of lasting facts. "Remember that …" always saves one. Others are picked by the model when the chat is quiet, and RoomLab checks each against the message it came from. If the model changed a name or number, or added something, the message's own words are kept instead.
- **Added:** a **Memory** tab for each agent: read, add, edit, pin, delete, or make a note private. With **Ask me before a note is kept**, notes the model picked wait for your yes.
- **Added:** **open questions.** If an agent's question was never answered, or it said it would come back to something, it is reminded once when the chat goes quiet.
- **Added:** **Check facts before answering** (off): the model is asked about dates, numbers and names in your message without seeing what you wrote, and speaks up if it disagrees. It catches only mistakes about things the model knows, and takes several seconds.
- **Added:** Tests can compare looking up, notes and the fact check, and have a harder set of remembering questions.
- **Private stays private.** What was said in private is never looked up or noted for a reply others can read, unless you release it. Other rooms are left out unless you switch them on, and then only what every agent in the room had heard.

## 0.1.0-beta.8 — 2026-12-26
Measure before changing more: whether a setting or a model really helps can now be tested.
- **Added:** **a model of its own** for each agent, in the Agent Foundry. Left alone, agents use the one from Settings. If an agent's own model isn't loaded, RoomLab says so and never lets another model answer in its name. LM Studio does that silently.
- **Added:** **Tests** in the Observatory. The same questions go to fresh rooms with one thing changed: thinking, blind first answers, the copy check, SOMA, or the model. RoomLab marks what it can. You judge the rest without seeing which setting an answer had. The result says how often luck alone would give it. Your chats aren't touched, and only models on this computer are used.
- **Added:** **Timeline** in the Observatory: a room as tracks, one per agent. Each block is a turn: how long it waited and worked, what set it off, and what it set off. Turns without a message and failed ones are there too. Look only; nothing can be changed there.
- **Fixed:** a new agent didn't show up in the chat you made it in. It was made in no room unless you ticked one at the bottom of the window. Now the room you are in is ticked, at the top.
- **Added:** put agents you already have into a room: **＋ agent** next to Members lists them. This also brings back agents that ended up in no room.
- **Fixed:** the name of a deleted agent can be used again, and names in other alphabets work.
- **Changed:** when a model keeps failing, only the agents using that model are set aside. The others go on.

## 0.1.0-beta.7.2 — 2026-12-26
- **Added:** in Story rooms, typing "go to the great hall" moves you there. The line under the message box says what Enter will do. Put it in quotes to say it aloud.
- **Fixed:** the Story map in participant view showed every place, hidden ones too. It now shows only the places you have been and the ways you saw from there.
- **Fixed:** trying to go to a hidden place, inspecting a hidden object, or sending a familiar to one was refused differently from a made-up name, which gave away that it exists.

## 0.1.0-beta.7.1 — 2026-12-26
- **Added:** every message shows when it was posted, with the date if that wasn't today. Point at it for the full date. Messages from before this version have it too.
- **Added:** rooms can be deleted: right-click a room, or use ⋯ next to it. A deleted room goes to **Deleted rooms** under the list, where you can restore it with its messages and members, or delete it for good.
- **Added:** choose your own icon as well as your name. Click yourself in the member list, or use Settings.
- **Fixed:** the side panel kept showing "Human" after you changed your name, and a new sandbox could take your old name from a controlled trial.
- **Fixed:** Escape in a question on top of another dialog closed both.

## 0.1.0-beta.7 — 2026-12-25
Agents that think for themselves, and a way to check what they were given.
- **Added:** **What it saw** on every model reply: the model, how far back its messages went, how much of each file it was given, which pictures were sent, and every retry. Also in the debug log. Replies made before this version say "not recorded".
- **Added:** **Blind first answers**, a switch per Commons room. Everyone answers you without seeing the others, the answers appear together, and then they can react.
- **Added:** the speaking order is shuffled for each of your messages. Before, the same agent opened every time. Can be switched off.
- **Added:** a reply that repeats 20 or more words in a row from another agent is written once more. Can be switched off.
- **Fixed:** a good reply was thrown away when the model filled in an empty or unknown confidence label or reaction lane.
- **Fixed:** two room settings changed quickly one after the other could undo each other.
- **Fixed:** `\n\n` shown as text instead of a new paragraph.
- **Changed:** agents give a confidence label only when they are unsure. COMMIT was on nearly every reply and meant nothing, so it is no longer shown in the chat.

## 0.1.0-beta.6 — 2026-12-25
From a long test chat with Agent-X, Agent-Y, Agent-Z and a deliberately rude Agent-C.
- **Fixed:** choosing another model in Settings didn't take effect when the server lists only the model it has loaded. The list showed the new one while the old one was saved.
- **Fixed:** a reply was given up after a fixed time even while the model was still writing it. Now only silence counts.
- **Fixed:** one failed reply cancelled every other agent's turn and lost your question. The others now go on, and **Try again** above the chat brings back what was missed.
- **Fixed:** text boxes in Settings and other dialogs lost the focus every few seconds.
- **Fixed:** an agent's icon could not be chosen reliably. There is now a list to pick from, and the Windows emoji panel works.
- **Fixed:** when you wrote while agents were talking among themselves, a reply to the old topic still appeared after your message.
- **Fixed:** a reaction lane typed into the message lost its emoji and left only arrows. It becomes a real reaction lane.
- **Added:** Export log saves a room as a debug log: the chat, and what was behind each reply.
- **Added:** choose the name agents call you by, in Settings.
- **Added:** Settings says when the chosen model isn't the one the server has, and when it reserves far more context than RoomLab uses.
- **Changed:** Settings has one Save button for everything. Before, the model had its own, and the one at the bottom left it out.
- **Changed:** Agent-X, Agent-Y and Agent-Z start with SOMA expression on (Standard). Existing ones keep their setting.
- **Changed:** a model that uses all its room for hidden thinking gets more by itself instead of staying silent.
- **Changed:** agents are asked to start with their own point rather than praise for the last one.

## 0.1.0-beta.5.1 — 2026-12-25
- **Added:** an About section at the top of Settings shows the version and which copy of RoomLab is running.
- **Fixed:** a new sandbox sometimes opened in the open chat instead of Commons.

## 0.1.0-beta.5 — 2026-12-24
- **Changed:** when a model is connected, the default agents in a new sandbox, Commons or Guild room use it from the start. Before, they stayed scripted (`DEMO`), so they couldn't think or see pictures whatever was in Settings.
- **Added:** a notice above the chat explains `DEMO` and switches the room's scripted agents to your model with one click.
- **Added:** an open chat room with Agent-X, Agent-Y and Agent-Z in every new sandbox, and under ＋ Rooms for existing runs. Agents there talk with you and with each other, and may bring something up when it goes quiet. "Open conversation" turns this on or off in any Commons room.
- **Added:** text files (.md, .txt) in the chat, with the new ＋ button or by dropping them on the window. Agents that use a model read them, under the same privacy rule as messages and pictures. The ＋ button also adds pictures and replaces 🖼.
- **Added:** when an agent reads your message and stays silent, the chat says so.
- **Added:** when a run's budget is used up, the chat says so and offers more. New sandboxes start with 5,000 turns and 1,000,000 tokens instead of 400 and 60,000.
- **Changed:** if you name an agent with @, other agents that use a model no longer answer too.
- **Changed:** the window also widens when something in the bars gets longer, such as the model's name, unless you picked a size yourself.
- **Fixed:** an agent that asked for something that doesn't exist, such as looking up a file it had already been given, dropped your question. It now gets a second try.
- Databases upgrade automatically on first start, after a backup (`roomlab.sqlite.bak-v3`).

## 0.1.0-beta.4.1 — 2026-12-24
Repairs after an independent review of beta.4.
- **Fixed (privacy):** switching rooms with an unsent private message kept its picture and recipient in the message box, so they could go out in the other room. Each room now keeps its own unsent message.
- **Fixed (privacy):** if the person you were writing to privately left the room, the message could go to everyone. It is no longer sent, and you are told why.
- **Fixed (privacy):** the name of a summoned creature could carry words from a private chat into the room. In private, only the place can be chosen.
- **Fixed (privacy):** a worker that answers only to its parent passed on your private message to that parent. You can no longer message such a worker privately; message its parent.
- **Fixed (privacy):** taking back "OK to use in public" on a note did not remove it from what an agent had already looked up.
- **Fixed (privacy):** a reply being written when you switched a room back to blocking, or took back permission for a note, was still posted. It is now thrown away and written again.
- **Fixed (privacy):** `@Allie` counted as `@all`, and `@Agent-X2` as `@Agent-X`. Names are now matched as whole words.
- **Fixed (privacy):** a picture sent with one message could be attached to another by its id. Use "Share with room" or attach it again.
- **Fixed:** Cancel now works at every stage: before the first word arrives, while waiting for the model, during a second attempt, and up to the moment a reply is saved.
- **Fixed:** an agent that stayed silent when you asked it directly counted as having answered. It is asked once more, and if it still says nothing you get a notice.
- **Fixed:** after eight waiting questions, a message from another agent could take over the last question's turn.
- **Fixed:** Step could start a second turn while one was still running.
- **Fixed:** a reply that waited for the model answered the chat as it was before the wait. A question's own picture could also drop out after 30 newer messages.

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
