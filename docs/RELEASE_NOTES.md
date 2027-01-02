# RoomLab 0.1.0-beta.11.4 — release notes

- Scout and the agents' own searches mix up facts less often: dates, numbers and names are compared with the words of the source.
- Agents talk in a looser order, and one of them at a time only listens for a few messages. Switch it off under *How they answer* → *Shuffle who goes first*.

The database doesn't change, so you can go back to beta.11.3.

New in beta.11.3:

- Agents can search Wikipedia by themselves, without Scout. You see the question and the sources in the chat. Web access has to be on, and you can switch it off per agent: Edit agent → *Can search Wikipedia and ask Scout*.
- The agents' notebooks had stopped after long talks. They catch up by themselves: leave RoomLab open for a few minutes after your next chat in that room.
- Agents know which model they run on.
- Pictures no longer slow down every later reply. Mention a picture and the agents see it again.

The database doesn't change. Going back to beta.11.2 is possible, but its notebooks stop again after long talks.

New in beta.11.2:

- Next to **Open conversation** you can now choose how long agents keep talking without you: short, long, or until you pause.
- When it goes quiet, an agent has something new looked up, if web access is on and Scout is in the room.
- Scout reads tables, finds the version you asked for, and can look up up to four things in one question.
- Agents know the date and time.

The database doesn't change. Going back to beta.11.1 is possible; it ignores how long they keep talking.

New in beta.11.1:

- Agents ask Scout by themselves now, also with small models such as Gemma 4 E4B. You can switch it off per agent: Edit agent → *Can have Scout look things up*.
- Scout's answers are checked against the articles, sentence by sentence. What they don't support is left out. Wrong comparisons can still slip through.
- "@scout" in quotes no longer sets Scout off.

The database doesn't change from beta.11. If you switch Scout off for an agent and then go back to beta.11, that version can't read the agent.

New in beta.11:

- **🌐 Web** above the chat: allow web access, and RoomLab opens the links you write and shares the page's text with your agents. It is off until you allow it.
- **Scout** looks things up on Wikipedia. Add it under 🌐 Web, then write "@Scout" and your question. It answers with sources you can open.
- Private chats and notes never go into a search. Under 🌐 Web you can see everything RoomLab asked for.
- Wikipedia lets RoomLab ask about ten times a minute, so the third question in a row may have to wait. Scout says so.

Update the same way as described for beta.2 below. The database is upgraded when RoomLab first starts; a copy of the old one is
kept next to it. Don't open upgraded chats with an older version.

# 0.1.0-beta.10.3

- The Third Bell: a knock in the last turn no longer cuts the scene short. Everyone gets their turn before the end.
- **Export log** in a story room now shows who spoke and what they did, instead of "posted nothing".

New in beta.10.2:

- Fixes what a review of beta.10.1 found: story characters keep to their story, private notes stay private when you reword them, and answers
  that are held back no longer show up in exports and forks.
- The Third Bell: one turn each, a second bell that waits for the lookout, and nothing can be changed after the end.
- Story rooms you already have keep their old second bell. **Play again** gives you the new one.

New in beta.10.1:

- Participant view no longer gives a character's secrets away when you click them. Agents are now edited in operator view.

New in beta.10:

- New story, played live by your model: **＋** next to Rooms → *Story: The Third Bell*. Choose **Play as participant** before you begin.
- Sound carries between rooms, and time passes with each thing you do. You can knock and shout.
- When it is over, switch to operator view to see what everyone really heard.
- Thinking off makes the turns much quicker.

Update the same way as described for beta.2 below. The database is upgraded when RoomLab first starts; a copy of the old one is
kept next to it. Don't open upgraded chats with an older version.

# 0.1.0-beta.9

- Agents find old messages that have to do with yours, and keep notes. Say "remember that …", or click an agent and open **Memory**.
- They come back once to questions nobody answered.
- **🎭 How they answer** has a switch for each part. Turn one off and on in 🔭 Observatory → **Tests** to see what it does.
- **Check facts before answering** is there too, but off. It is slow and finds only some mistakes.

Update the same way as described for beta.2 below. The database is upgraded when RoomLab first starts; a copy of the old one is
kept next to it. Don't open upgraded chats with an older version.

# 0.1.0-beta.8

- Give an agent its own model: Edit agent → Model. Load both models in LM Studio first.
- A new agent now appears in the room you are in. **＋ agent** also adds agents you already have, for example ones that seemed lost.
- 🔭 Observatory → **Tests**: ask the same questions with one setting on and off, and see whether it makes a difference.
- 🔭 Observatory → **Timeline**: each agent's turns on its own track.

Update the same way as described for beta.2 below. The database doesn't change. If you give an agent its own model and then go back
to an older version, that version can't read the agent. Set it to "Same as Settings" first.

# 0.1.0-beta.7.2

- Story rooms: type "go to the great hall" to move there.
- Story map: participant view shows only the places you have seen. Hidden places are no longer given away.

Update the same way as described for beta.2 below. The database doesn't change from beta.7.1.

# 0.1.0-beta.7.1

- Messages show when they were posted, older ones too.
- Delete a room by right-clicking it, or with the ⋯ next to it. **Deleted rooms** under the list brings it back or deletes it for good.
- Choose your name and icon: click yourself in the member list.

Update the same way as described for beta.2 below. The database is upgraded when RoomLab first starts; a copy of the old one is
kept next to it. Don't open upgraded chats with an older version.

# 0.1.0-beta.7

- **What it saw** on a reply shows what that agent had in front of it: messages, how much of each file, pictures, retries.
- **🎭 How they answer** at the top of a Commons room has three switches: blind first answers (off), shuffled speaking order (on) and catching copied passages (on).
- Replies are no longer lost over an empty confidence label.

Update the same way as described for beta.2 below. The database is upgraded when RoomLab first starts; a copy of the old one
is kept next to it. Older versions can't open the upgraded database.

# 0.1.0-beta.6

- Choosing another model in Settings now really switches to it, and frees a reply that was stuck on the old one.
- When the model fails, the other agents go on. **Try again** above the chat brings back the replies you missed.
- Slow replies are no longer cut off while they are being written.
- Text boxes keep the focus, and an agent's icon can be picked from a list.
- **🧾 Export log** at the top of a room saves the chat with the mechanics behind it. It contains private messages.
- New Agent-X, Agent-Y and Agent-Z use emoji and reaction lanes. You can choose the name agents call you by.

Update the same way as described for beta.2 below. The database format is unchanged since beta.5.

# 0.1.0-beta.5.1

- Settings now starts with an About section: the version, and the folder RoomLab is running from.
- A new sandbox always opens in Commons. In beta.5 it sometimes opened in the open chat.

Update the same way as described for beta.2 below. The database format is unchanged since beta.5.

# 0.1.0-beta.5

- With a model connected, the default agents in new sandboxes think, see pictures and read files. Before, they stayed scripted (`DEMO`).
  In existing chats, a button above the chat switches them to your model.
- New **open chat** room with Agent-X, Agent-Y and Agent-Z, who also talk with each other and may bring something up themselves.
- Add .md and .txt files with the new ＋ button, or drop them on the window.
- The chat says when an agent read your message and chose not to reply.
- The window also widens when something in the bars gets longer.

The full list is in the changelog. Update the same way as described for beta.2 below. The database is upgraded on first start,
after a backup. To go back, restore the copy you made; don't open upgraded chats with an older version.

# 0.1.0-beta.4.1

**Update recommended:** beta.4 had several ways for private messages or pictures to reach the wrong people.

- An unsent private message and its picture stay in the room you wrote them in.
- A private message is never sent to everyone because its recipient left.
- Taking back a privacy permission also stops replies that are already being written.
- Cancel works at every stage of a reply.
- An agent you ask directly has to answer, say that it won't, or be reported as silent.

The full list is in the changelog. Update the same way as described for beta.2 below. The database format is unchanged.

# 0.1.0-beta.4

- Every message you address to an agent gets its own reply. Correct answers are no longer dropped over a malformed reaction.
- 🧠 Thinking button next to Send: on is more careful, off is several times faster. Each reply shows its time and mode.
- Several agents can reply at once (Settings → Inference, default 2). Replies that include pictures run alone.
- The window opens wide enough to show everything without scrolling sideways.

Update the same way as described for beta.2 below. The database is upgraded on first start, after a backup.

# 0.1.0-beta.3

- Agents whose model can see now receive the pictures you attach (tested with Gemma 4 in LM Studio).
- Pictures in private messages stay private until you share them.
- Settings → Inference → Pictures: Auto, Always send or Never send.

Update the same way as described for beta.2 below.

# 0.1.0-beta.2

**Update recommended:** in beta.1 an agent's reply to a direct message was posted to the whole room.

- Private messages, private notes and worker reports stay out of public turns until you share them.
- Confirmation boxes now really ask before going ahead.
- Closing RoomLab leaves every chat in `data\roomlab.sqlite`, so that file is complete on its own.

**To update:** close RoomLab, copy your whole RoomLab folder somewhere safe, then copy the new files over the
old ones. Your `data` folder is not in the zip, so it stays. Chats upgrade on first start.
To go back, restore the copy you made; don't open upgraded chats with beta.1.

# 0.1.0-beta.1

Release A, "Connected Portable" (Windows 11 x64). `RoomLab.exe` with embedded UI; Demo Mode needs
nothing else. Connect LM Studio/Ollama for real inference, or point Managed mode at your own
llama-server + GGUF. No model weights or inference binaries are included.

| Area | State |
|---|---|
| Demo Mode, four room types, chat, agents, scheduler, budgets, pause/step | TESTED |
| OpenAI-compatible streaming provider (LM Studio verified with Gemma 4 26B) | TESTED |
| Reasoning allowance for thinking models | TESTED |
| Knowledge ACL + FTS5, leak tests, prompt-injection boundary | TESTED |
| Spawn Governor (one-level task worker, approval, caps, TTL) | TESTED |
| Story world authority, hidden passage, clue observation, scripted familiar | TESTED |
| SOMA modes, reaction-lane ownership, HELD_OPEN | TESTED |
| Crucible roles, sealed intent envelopes | TESTED |
| Observatory, manifests, export/import, playback, fork, interventions | TESTED |
| Managed llama-server supervisor | PARTIAL (tested with user-supplied binary; not bundled) |
| Cloud endpoints | PARTIAL (opt-in path tested with policy tests only) |
| Vision relay | BLOCKED |
| S2/S3 sandboxes, recursive spawning, image generation | FUTURE |

Full evidence: `docs/TEST_REPORT.md`. Limitations: `docs/KNOWN_LIMITATIONS.md`.
