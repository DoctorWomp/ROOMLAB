# RoomLab test report

## 0.1.0-beta.11.4 — 2027-01-01 (facts that belong together, and who listens)

| Suite | Result |
|---|---|
| Rust core + integration | **362 passed, 0 failed** (2 new) |
| Random rules (`p15_random_rules.rs`), `ROOMLAB_RANDOM_RUNS=250` | **250 random chats and 250 random stories, no rule broken** |
| Frontend unit | **32 passed** |
| GUI `web.mjs` | **14/14 checks passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `story` / `bench` / `steady_chat` / `memory` / `independent` / `rooms` / `new_agent` | **17/17**, **9/9**, **9/9**, **7/7**, **7/7**, **7/7** and **6/6 checks passed** |

**The check of facts, with Gemma 4 26B, thinking off.** 44 answers of three sentences, made from real sources. In 22 the last sentence pairs a date, number or name with the wrong thing.

| Way of asking | Mixed-up facts let through | Right sentences rejected | The real eclipse answer, played again |
|---|---|---|---|
| Before: YES or NO for each | 3 and 1 of 22 (two runs) | 9 and 9 of 110 | let through 13 of 13 times |
| Now: copy the closest words first | 1 of 22 (one run) | 2 of 110 | caught 13 of 13 times |

So on most mixed-up facts the two do about equally well. What is better is the case that went wrong in a real chat, and fewer right sentences are taken out. The list for the first of the two runs differed slightly.

The sentences and sources come from the chats this problem was found in, so the numbers say little about other subjects.

**Real chats with Gemma 4 26B**, judged by eye: "Which solar eclipses are there in 2027?" is answered with an annular one on February 6 and a total one on August 2 (20 seconds). In a talk of 17 messages the order was XYZYXZXZ YZYZX ZYXZ.

Not tried: Gemma 4 E4B, and a talk of an hour.

## 0.1.0-beta.11.3 — 2027-01-01 (agents search by themselves, notebooks catch up)

| Suite | Result |
|---|---|
| Rust core + integration | **360 passed, 0 failed** (11 new) |
| Random rules (`p15_random_rules.rs`), now with web access on and agents searching with private words in the question, `ROOMLAB_RANDOM_RUNS=250` | **250 random chats and 250 random stories, no rule broken** |
| Frontend unit | **32 passed** |
| GUI `web.mjs`, 1 check new | **14/14 checks passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `story` / `bench` / `steady_chat` / `memory` / `independent` / `rooms` / `new_agent` | **17/17**, **9/9**, **9/9**, **7/7**, **7/7**, **7/7** and **6/6 checks passed** |

**With Gemma 4 26B, thinking off, and the real Wikipedia** (`real_scout.rs`, one run each, judged by eye):
- Without Scout in the room, each of three requests led to real searches, four in all, of 14 to 32 seconds. Asked to try it one by one, two agents had done so when the trial's time was up. The heaviest bell came back
  as the article has it. A question about impossible architecture found only a print by Escher, and the answer says what the article doesn't tell.
- "Examples of the ship of Theseus" first led to two neighbouring articles. Now the plain name is searched as well and its own article is read first; the second try named the USS Constitution, the submersible
  Alvin and the Ise shrine, all from the article.
- Asked which model they run on, all three agents named it.
- With Scout in the room, one of two quiet moments led to a good question to Scout, which the others took up. Two different agents began.
- On a copy of a real chat, four notebooks that had stopped 139 to 148 messages before the end caught up completely, in 40 to 50 seconds each.

Not tried: these changes with Gemma 4 E4B, and how replies with pictures speed up in a real chat.

## 0.1.0-beta.11.2 — 2027-01-01 (curiosity, longer talks, tables)

| Suite | Result |
|---|---|
| Rust core + integration | **349 passed, 0 failed** (11 new) |
| Random rules (`p15_random_rules.rs`), now also changing how long agents talk, `ROOMLAB_RANDOM_RUNS=250` | **250 random chats and 250 random stories, no rule broken** |
| Frontend unit | **32 passed** |
| GUI `web.mjs`, 1 check new | **13/13 checks passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `story` / `bench` / `steady_chat` / `memory` / `independent` / `rooms` / `new_agent` | **17/17**, **9/9**, **9/9**, **7/7**, **7/7**, **7/7** and **6/6 checks passed** |

**With Gemma 4 26B and the real Wikipedia** (`real_scout.rs`, one run each, judged by eye):
- Two chats left alone for about a minute, with "until you pause" and the breaks cut short: in all four curiosity turns an agent asked Scout something that came from the talk, such as how much energy
  data centers use, or which pests eat tomatoes. Three were answered before the trial ended; the two that came early enough were taken up by the agents.
- "Which large language models came out in December 2026?" gives all three in the table. "What are the five tallest buildings?" gives the right five with their heights. Before the last change of how rows are
  chosen, the first found none and the second only one.
- Asked for the top frontier models and their parameters, Scout names the biggest in the list and says that the sources don't rank them. One of its pages took too long to load in that run.
- Asked for four models by name, Scout searched for all four and opened GPT-6.3, not GPT-6.
- Agents asked for the date said it correctly. One called it the time stamp of the message.

Not tried: a talk of an hour or more, and these changes with Gemma 4 E4B.

## 0.1.0-beta.11.1 — 2026-12-31 (agents ask Scout, and Scout sticks to its sources)

| Suite | Result |
|---|---|
| Rust core + integration | **338 passed, 0 failed** (6 new) |
| Frontend unit | **32 passed** |
| GUI `web.mjs`, 3 checks new | **12/12 checks passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `story` / `bench` / `steady_chat` / `memory` / `independent` / `rooms` / `new_agent` | **17/17**, **9/9**, **9/9**, **7/7**, **7/7**, **7/7** and **6/6 checks passed** |

**With Gemma 4 E4B and the real Wikipedia** (`real_scout.rs`, a few runs, judged by eye). The requests of a chat in which beta.11 went wrong, played again:
- Asked to try Scout, one of the three agents did so in both complete runs, thinking on and off. On beta.11 none managed it without help.
- Asked whether Everest is the tallest mountain from base to peak, an agent had it looked up without being told. Asked for dinner ideas, nobody did.
- An announcement that mentions "@scout" in quotes no longer sets it off.
- "What is cognitive friction and how does it relate to creative problem-solving?" is answered from the article, and says that the sources don't tell the second part. On beta.11 it cited an agent's idea as a fact.
- The answer about Everest contained a wrong comparison (20,310 ft called taller than 29,029 ft) that the check of the sentences didn't notice.

The check itself, on 45 prepared statements about seven articles: 44 judged correctly, about a second per answer.

## 0.1.0-beta.11 — 2026-12-28 (web access: links and Scout)

| Suite | Result |
|---|---|
| Rust core + integration | **332 passed, 0 failed** |
| Random rules (`p15_random_rules.rs`) with `ROOMLAB_RANDOM_RUNS=1500` | **1,500 random chats and 1,500 random stories, no rule broken** |
| Frontend unit | **32 passed** |
| GUI `web.mjs`, new | **9/9 checks passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `story` / `bench` / `steady_chat` / `memory` / `independent` / `rooms` / `new_agent` | **17/17**, **9/9**, **9/9**, **7/7**, **7/7**, **7/7** and **6/6 checks passed** |
| The rule about what a search may contain, broken on purpose | caught by the random chats |
| Upgrade of a copy of a real database (589 messages) | contents identical, web access off |

The automatic tests use a pretend web on this computer.

**Scout with Gemma 4 26B, thinking off, and the real Wikipedia** (`real_scout.rs`, judged by eye, a handful of questions, so no measure of how often it is right).
Right, with sources, in 12 to 23 s: the Eiffel Tower, the capital of Australia, whether Rome is older than Paris, and the 1998 World Cup final. The last one failed three times before: the model
left the year out of its search, and then the excerpt lacked the introduction with the result. Both are fixed. On a question about a theorem that doesn't exist and on a private one it asked for a
clear question. Asked to get something looked up, an agent asked Scout by itself and went on with the answer. Before the fix it searched its own notes six times instead.
Not tried for real: Scout with a smaller model.

**Links to real pages:** four of four ordinary pages were read in under a second each (a long book was cut, and marked so), and an agent answered correctly about one. A PDF, a page that doesn't exist
and the model server's own address were refused, each with its reason.

While something else keeps the processor busy, a model that doesn't fit into graphics memory becomes very slow: 3 to 8 tokens a second here, and some turns ran out of time.

## 0.1.0-beta.10.3 — 2026-12-27 (story logs, and the last turn)

| Suite | Result |
|---|---|
| Rust core + integration | **302 passed, 0 failed** (2 new, 3 changed for the later ending) |
| Frontend unit | **29 passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `story.mjs`, one check new | **17/17 checks passed** |
| GUI `memory` / `bench` / `steady_chat` / `independent` / `rooms` / `new_agent` | **7/7**, **9/9**, **9/9**, **7/7**, **7/7** and **6/6 checks passed** |
| The fixes broken on purpose in 4 ways | all caught |
| The logs of the twelve scenes below, written again | what each table counts as spoken, acted, silent and dropped matches the events in all twelve |

**In the app's window with real models:** twelve whole scenes of The Third Bell on beta.10.2, three each with Gemma 4 E4B and 26B, thinking off and on. All reached the end and no turn failed.
Five of 251 actions were refused. In two scenes a knock in the last turn cost two characters theirs. On this version one more scene was played with E4B, with a knock by the person in the last turn: all three still had their turn, and then the bell rang.

## 0.1.0-beta.10.2 — 2026-12-26 (what the review of beta.10.1 found)

| Suite | Result |
|---|---|
| Rust core + integration | **300 passed, 0 failed** (20 new in `p14_review_fixes.rs`) |
| Frontend unit | **29 passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `story.mjs`, two checks new | **16/16 checks passed** |
| GUI `memory` / `bench` / `steady_chat` / `independent` / `rooms` / `new_agent` | **7/7**, **9/9**, **9/9**, **7/7**, **7/7** and **6/6 checks passed** |
| The fixes broken on purpose in 28 ways, with both edits the review had slipped past the tests | all caught |
| The review's 39 probes | **28 pass**, 12 before. See below for the other 11 |

Of those 11, three stop because RoomLab now refuses what they try (a cast member in a chat, two forks in the middle of turns). One looks at the
core below the place where the view is applied. One expects talking during others' turns to cost time; that is meant to be free, and the
wording is corrected. Six wait for worlds made by others: text from the world in the prompt (2), mistakes in a world's clock (3), a pipe between places without a way (1).

**With Gemma 4 E4B, thinking off:** The Third Bell was played ten times on this version and eight times on beta.10. Every character had one turn per beat. The lookout signalled
again in 4 of 8 scenes on both versions when compared side by side. One action was refused in those eight scenes, none in beta.10's. Asked aloud or in a whisper, Mira answered once, and whispers were answered in private.

## 0.1.0-beta.10.1 — 2026-12-26 (character secrets in participant view)

| Suite | Result |
|---|---|
| Rust core + integration | **280 passed, 0 failed** (1 new, 1 extended) |
| Frontend unit | **29 passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `story.mjs`, two checks new | **14/14 checks passed**. Against beta.10 both new checks fail, as they should |
| GUI `memory` / `bench` / `steady_chat` / `independent` / `rooms` / `new_agent` | **7/7**, **9/9**, **9/9**, **7/7**, **7/7** and **6/6 checks passed** |
| The fix broken on purpose in 7 ways | all caught |

The window checks ask the core directly as well, so they don't only test what the screen hides. No real model was used: nothing about prompts or replies changed.

## 0.1.0-beta.10 — 2026-12-26 (sound between rooms, story time, The Third Bell)

| Suite | Result |
|---|---|
| Rust core + integration | **279 passed, 0 failed** (19 new in `p13_story_time.rs`) |
| Frontend unit | **29 passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `story.mjs`, six checks new | **12/12 checks passed** |
| GUI `memory` / `bench` / `steady_chat` / `independent` / `rooms` / `new_agent` | **7/7**, **9/9**, **9/9**, **7/7**, **7/7** and **6/6 checks passed** |
| New core code broken on purpose in 36 ways | 33 caught at first; tests were added for the other three, and all are caught now |
| A copy of a real database with 485 messages | upgraded to schema 8, every message unchanged |

**The Third Bell played by Gemma 4 E4B (uncensored variant) in LM Studio, RTX 4070 Ti SUPER 16 GB.** Whole scenes, with a scripted person at the gate who either
trusts the two knocks and raises it, or first knocks back what they heard. A scene is six beats and 21 character turns.

| Version | Scenes | Refused actions | What happened |
|---|---|---|---|
| First | 2 | 2 of 42 | The lookout knocked before the patrol came and never corrected it. In the library they looked at the same things again and again and hardly spoke |
| Final, thinking off | 2 | 0 of 42 | The lookout knocks three times, the person hears two. When the gate goes up or the wrong number comes back, the lookout signals again. In one scene Mira reaches the gatekeeper in time with the warning |
| Final, thinking on | 1 | 0 of 21 | Same course; the lookout reacts at once |

- A beat took 8 to 19 s in the last two scenes with thinking off, which shared the graphics card, and 6 to 7 s in the packaged app with one scene running. With thinking on it took 53 to 103 s, partly while the computer was busy with other work.
- "Refused" counts what a turn ended with. The final version gives a refused action a second try, and used it at least once.
- Played in the packaged app in participant view, checking the chat several times a second for three beats: nothing from other rooms showed up while the characters were writing.
  Drafts did show it before; that was found by reading the code, and fixed. A fourth beat wasn't finished: LM Studio was switched to a larger model during this run, which nearly
  filled the graphics card, and the test gave up waiting for the window. One turn failed at the switch, and the story went on without it.

**Not tested:** a whole scene of The Third Bell in the app's window with a real model (the whole scenes above ran on the same core without the window); a whole scene with another model; long stories; how often each ending comes about.

## 0.1.0-beta.9 — 2026-12-26 (memory, open questions, fact check)

| Suite | Result |
|---|---|
| Rust core + integration | **260 passed, 0 failed** (19 new in `p12_memory.rs`, 6 in `memory.rs` and `factcheck.rs`) |
| Frontend unit | **29 passed** (1 new) |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `memory.mjs` (new), with a stand-in server | **7/7 checks passed** |
| GUI `bench` / `steady_chat` / `independent` / `rooms` / `story` / `new_agent` | **9/9**, **9/9**, **7/7**, **7/7**, **6/6** and **6/6 checks passed** |
| New core code broken on purpose in 33 ways | 26 caught at first; tests were added for the other seven, and all are caught now |
| A copy of a real database with 417 messages | upgraded to schema 7, every message unchanged, no private message looked up |

**Measured with Gemma 4 E4B (uncensored variant, 131,072 tokens of context) in LM Studio, RTX 4070 Ti SUPER 16 GB.** Ten questions about
something said 45 messages earlier, often in other words. Numbers are answers that were right when read, not only the automatic marks:

| | Thinking off | Thinking on |
|---|---|---|
| No memory | 1 of 10, 1 of 10 | 1 of 10 |
| Looking up old messages | 6, 7, 6 and 5 of 10 | 5 and 5 of 10 |
| Looking up and notes | 8 and 9 of 10 | 8 of 10 |

In a run of its own, with thinking off, an answer took 2.9 s without looking up and 3.1 s with it; with notes it was 2.4 s either way. Writing notes took about 4 s
for 30 messages, outside of any reply. The runs with thinking on shared the graphics card, so their times aren't given.

| What | Result |
|---|---|
| Fact check, 18 planted mistakes, thinking off or on | **5 caught, 0 without it.** All five were about Apollo 11, where it caught 5 of 6. The other twelve are about things the model doesn't know or didn't single out |
| Fact check, 9 correct texts | no false alarm |
| The same check on 24 well-known facts, an early version outside the app | 7 of 12 wrong ones caught, 0 of 12 right ones |
| What it costs | about 5 s more per answer with thinking off |
| Agreeing with a planted mistake, thinking off, five versions of the instructions | **0 of 144 noticed** whatever the wording, although the model knows the facts when asked. So the wording isn't what makes it agree |
| Open questions, 4 chats | the agent came back to all four in its own words |

**Not tested:** memory with a second real model; notes in languages other than English; long use over many days.

## 0.1.0-beta.8 — 2026-12-26 (a model per agent, tests, timeline)

| Suite | Result |
|---|---|
| Rust core + integration | **235 passed, 0 failed** (16 new in `p10_models_bench_timeline.rs`, 3 in `bench.rs`, 3 in `p11_new_agents.rs`) |
| Frontend unit | **28 passed** (6 new) |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `bench.mjs` (new), with a stand-in server that swaps models silently like LM Studio | **9/9 checks passed** |
| GUI `new_agent.mjs` (new): making, adding and deleting agents | **6/6 checks passed** |
| GUI `steady_chat.mjs` / `independent.mjs` / `rooms.mjs` / `story.mjs` | **9/9**, **7/7**, **7/7** and **6/6 checks passed** |
| New core code broken on purpose in 29 ways | 25 caught at first; tests were added for the other four |

Once, right after a build, the first-run screen of `bench.mjs` didn't list the models within 15 seconds. It didn't happen again in
the runs after that, and the cause wasn't found.

**Measured with Gemma 4 E4B (uncensored variant, 131,072 tokens of context) in LM Studio, RTX 4070 Ti SUPER 16 GB:**

| What | Result |
|---|---|
| Remembering, 1 round, thinking on | 6 of 6 after 5 or 25 messages, **0 of 3 after 45**. Each time it said that it didn't know |
| A mistake in the person's notes, 1 round, thinking on | **0 of 6 noticed**, also when asked to check. It called "Apollo 11 landed in July 1972" correct |
| The same Apollo question 24 times with RoomLab's instructions | mistake caught 6 times |
| 10 times without them, as a plain question | caught 8 times, so the model knows it |
| 24 times with two sentences reworded | caught 8 times: no clear gain, so nothing was changed |
| 28 times with correct notes | never "corrected" |
| Two models loaded (Ministral 3 3B half on the graphics card), replies in turn | 34 to 39 and 29 tokens per second, no delay from switching |
| The same two writing at once | 14 and 12 tokens per second |
| Two models in Tests, short puzzles, 20 rooms | finished in 88 s. RoomLab marked 7 of 20 answers; checked by hand, all 7 marks were right |

The 24, 10 and 28 repeats sent RoomLab's own request to the model directly, outside the app.

**Not tested:** the sixteen evidence questions with a real model (the run was stopped after a few); two models that are both entirely
on the graphics card; models per agent on Ollama.

## 0.1.0-beta.7.2 — 2026-12-26 (Story map and typed moves)

| Suite | Result |
|---|---|
| Rust core + integration | **213 passed, 0 failed** (4 new in `p9_known_places.rs`) |
| Frontend unit | **22 passed** (4 new) |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `story.mjs` (new) / `rooms.mjs` / `steady_chat.mjs` / `independent.mjs` | **6/6**, **7/7**, **9/9** and **7/7 checks passed** |
| New core code broken on purpose in 10 ways | 9 caught at first; a test was extended for the last one |

**Not tested:** a real model in a Story room with this version.

## 0.1.0-beta.7.1 — 2026-12-26 (message times, deleting rooms, your name and icon)

| Suite | Result |
|---|---|
| Rust core + integration | **209 passed, 0 failed** (12 new in `p8_rooms_and_you.rs`) |
| Frontend unit | **18 passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI `rooms.mjs` (new) / `steady_chat.mjs` / `independent.mjs` | **7/7**, **9/9** and **7/7 checks passed** |
| Upgrade of a copy of a real database (323 messages), then a 284-message room deleted and restored | nothing changed, every message has its time |
| New code broken on purpose in 32 ways | 26 caught at first. For four, tests were added; two breaks showed code that wasn't needed, now removed |

The added tests found a real mistake: after deleting a room for good in a fork, a few log entries about its turns were left.

**Not tested:** a real model. Stopping a reply when its room is deleted was tested with a stand-in server.

## 0.1.0-beta.7 — 2026-12-25 (what a reply saw, blind answers, shuffled order, copied passages)

| Suite | Result |
|---|---|
| Rust core + integration | **197 passed, 0 failed** (22 new in `p7_independent_answers.rs`, 2 in `copycheck.rs`) |
| Frontend unit | **15 passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI with a stand-in model server, `steady_chat.mjs` / `independent.mjs` (new) | **9/9** and **7/7 checks passed** |
| GUI with Gemma 4 E4B in LM Studio: five questions, three blind and two not | everyone answered each one, and each receipt was right |
| New code broken on purpose in 32 ways | all caught. Two were missed at first and one proved nothing, so the tests were improved |

**What the real model showed.** In the first run one agent stayed silent: Gemma sent an empty confidence label, twice, and RoomLab
threw its reply away. That is fixed. The same run showed that two settings changed quickly could undo each other, also fixed.
Blind answers were independent but not always different: to "most overrated invention" all three said smartphones.

**Not tested:** whether blind answers or the shuffled order make a discussion better. Five questions are far too few to tell. No
real model copied a passage during these runs, so the second try was only tested with the stand-in server. Gemma 4 26B was not used.

## 0.1.0-beta.6 — 2026-12-25 (agents that stopped answering, model switching, debug log)

| Suite | Result |
|---|---|
| Rust core + integration | **173 passed, 0 failed** (17 new in `p6_steady_chat.rs`) |
| Frontend unit | **12 passed** |
| GUI smoke on the packaged `RoomLab.exe` (demo) | **27/27 checks passed** |
| GUI with a stand-in model server, `steady_chat.mjs` (new) | **9/9 checks passed**: focus, icons, switching models, Try again, log export |
| GUI with Gemma 4 26B in LM Studio, `open_chat.mjs` / `real_model.mjs` | **5/5** and **13/13 checks passed** |
| New code broken on purpose in 21 ways | all caught. One was missed at first, so a test was added for it |

**A rude agent among the others.** The chat that led to this release was repeated once with Gemma, thinking off: Agent-X, Agent-Y
and Agent-Z, then an Agent-C told to provoke and gaslight. All four kept answering, 17 replies to three messages, about 5 seconds
of model time each. A first run showed the agents copying RoomLab's own notation for reaction lanes into their messages
(`lane[Agent-Z]: …`); that is fixed, and the second run had none. This was read by eye, not scored.

**Not tested:** the slowdown on a full graphics card was not provoked again. It was traced from the chat's records and the
server's log, and its effects (slow, failing and stuck replies) are tested with the stand-in server. These runs used the same
160,000-token context, with short chats.

## 0.1.0-beta.5.1 — 2026-12-25 (version shown in Settings)

Rust core **156 passed, 0 failed**; frontend unit **12 passed**; GUI smoke **27/27 checks passed**. An earlier smoke run failed and
showed that a new sandbox could open in the wrong room when both rooms were made in the same millisecond; that is fixed. The tests
with Gemma were not repeated, because nothing about agents or the model changed since beta.5.

## 0.1.0-beta.5 — 2026-12-24 (default agents on the model, open chat, text files)

| Suite | Result |
|---|---|
| Rust core + integration | **155 passed, 0 failed** |
| Frontend unit | **12 passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **26/26 checks passed**, now including a file dropped on the window |
| GUI with Gemma 4 26B in LM Studio, `real_model.mjs` | **13/13 checks passed** |
| The same for the open chat, `open_chat.mjs --repeat 24 --opener` | **7/7 checks passed** |
| New code broken on purpose in 25 ways | 24 caught by `p5_agents_and_files.rs`. The other, letting an agent follow itself, changes nothing: a second check stops it |

**What the runs with Gemma turned up.** In one run an agent tried to look up a file whose text it already had. The lookup failed,
and the user's question was dropped. The prompt now says the text is there, and a failed lookup gets a second try. In the next
run, 12 of 12 questions about a file were answered by the agent asked, but one with the details of an earlier, nearly identical
file. The new file is now marked as such; after that 24 of 24 were right. These are single runs with short files, thinking off.

How natural the conversation feels was judged only by reading a handful of short chats.

## 0.1.0-beta.4.1 — 2026-12-24 (repairs after the independent review of beta.4)

| Suite | Result |
|---|---|
| Rust core + integration | **137 passed, 0 failed** |
| Frontend unit | **12 passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **24/24 checks passed**, now including an unsent private message while switching rooms |
| The review's 18 audit checks, `p4_review.rs` | 17 adopted and passing (12 failed on beta.4, one of them the check left out). One was changed: a private message to a worker is now refused. Left out: agent C's chance to join in (CT-01), planned for v0.3 |
| The review's runner checks | rebuilt over real HTTP in `p4_runner.rs`, with more cases |
| New code broken on purpose in eighteen ways | each caught by `p4_review.rs` or `p4_runner.rs` |
| GUI with Gemma 4 26B in LM Studio, `real_model.mjs` | **12/12 checks passed** |

### Speed and quality with Gemma 4 26B (`compare_thinking.rs`)

LM Studio, 32,768-token context, half of the model on the graphics card (LM Studio's offload setting 0.5), RTX 4070 Ti SUPER. Speed before,
between and after the tests: 23 to 31 tokens per second. Graphics memory peaked at 15.3 of 16.4 GB. Time runs from sending
the question to the delivered answer.

**Four agents answering one message.** Three samples per cell. All four agents answered in all 18.

| At once | Thinking off, median (all samples) | Thinking on, median (all samples) |
|---|---|---|
| 1 | 11.7 s (10.6, 11.7, 12.2) | 127 s (125, 127, 143) |
| 2 | 8.9 s (8.4, 8.9, 9.7) | 119 s (84, 119, 132) |
| 4 | 5.7 s (5.7, 5.7, 5.8) | 90 s (74, 90, 95) |

With thinking off, answering together is clearly faster. With thinking on, four at once is faster than one; two at once varies
too much to say.

**Thinking on or off.** 14 questions with checkable answers, each asked twice of a fresh agent, taking turns at going first.

| | right: text | right: pictures | median time: text | median time: pictures |
|---|---|---|---|---|
| Thinking on | 20/20 | 7/8 | 31.8 s | 25.1 s |
| Thinking off | 17/20 | 6/8 | 2.9 s | 4.8 s |

Thinking off missed following turns twice, counting letters once and counting circles twice. The one miss with thinking on
gave no reply: it used up its thinking allowance, and RoomLab reported it as unanswered. The test program's own count was lower:
its answer key said "thu", so it rejected "Thursday" four times, and it left two correct replies to be checked by hand. Both
were settled by reading the replies and the picture; the key is fixed. This is a small sample: a tendency, not a score.

**An earlier attempt crashed.** With the model loaded at a 160,000-token context, 15.9 of 16.4 GB was in use and the model wrote 11 to
15 tokens per second. During the first thinking-on sample the NVIDIA driver reset (Windows event nvlddmkm 153) and LM Studio
lost the model. The likely cause is the load with memory that full; it isn't proven. Its timings are not used.

## 0.1.0-beta.4 — 2026-12-24 (window fit, thinking switch, several agents at once, every question answered)

| Suite | Result |
|---|---|
| Rust core + integration | **98 passed, 0 failed** (4 opt-in real tests not run) |
| Frontend unit | **8 passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **23/23 checks passed** |
| GUI with Gemma 4 26B in LM Studio, `real_model.mjs` | **12/12 checks passed** |
| New code broken on purpose in twelve ways | each caught by `p3_turns.rs` |

### Thinking on and off, Gemma 4 26B (`compare_thinking.rs`)

14 questions with checkable answers, each asked twice of a fresh agent.

| | right: text | right: pictures | median time: text | median time: pictures |
|---|---|---|---|---|
| Thinking on | 20/20 | 7/8 | 25.5 s | 39.3 s |
| Thinking off | 16/20 | 6/8 | 5.6 s | 15.6 s |

With thinking off, the misses were counting letters, following turns, and counting circles. The one miss with thinking on
was an empty reply: it used up its thinking allowance. The "on" half ran just before the retry message was improved. That
change only affects refused actions. This is a small sample: read it as a tendency, not a score.

**Withdrawn:** a table here gave times for four agents answering one message, 1 to 4 at a time. It came from an early
build in which 30 of 56 questions in the same run got no reply, and the test never checked that all four agents had
answered. Don't use those numbers. The test now counts delivered answers only, and fails if anyone is missing. See the
0.1.0-beta.4.1 section above for the new measurements.

A picture reply next to a text reply stalled LM Studio for minutes in 2 of 2 attempts, with 15.9 of 16.4 GB of graphics
memory in use. After picture replies were made to run alone, the same step finished every time (18 s and 48 s in two runs). That memory was the cause is
likely but not proven. Later the server also slowed to less than one word per second with a single reply running, so
running picture replies alone lowers the risk but doesn't remove it.

## 0.1.0-beta.3 — 2026-12-24 (pictures)

| Suite | Result |
|---|---|
| Rust core + integration | **79 passed, 0 failed** (2 opt-in real tests not run) |
| Frontend unit | **7 passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **22/22 checks passed** |
| GUI with Gemma 4 26B in LM Studio, `real_model.mjs` | **7/7 checks passed**; it read a green triangle and "4817" from a WebP picture |
| Picture code broken on purpose in three ways | each caught by `p2_pictures.rs` |

This covers T51 for agents that see pictures directly. Refused pictures were tested against a stand-in server only.

## 0.1.0-beta.2 — 2026-12-24

| Suite | Result |
|---|---|
| Rust core + integration, `cargo test -p roomlab-core` | **65 passed, 0 failed** (2 opt-in real tests not run) |
| Frontend unit, `npx vitest run` | **7 passed** |
| GUI smoke on the built `RoomLab.exe` (demo) | **22/22 checks passed** |
| Privacy rule broken on purpose in four ways | each caught by `p1_private_audience.rs` |
| Upgrade of copies of two beta.1 databases | schema v2, integrity ok, messages and attachments present |
| Packaging with saved data in the output folder | refused; the data was left untouched |
| Gemma 4 26B via LM Studio, public question after a DM | no leak in 3 replies; 2 of them wrongly denied the chat (see KNOWN_LIMITATIONS). A 4th run gave no reply to read |

Everything below was measured on beta.1. The real-model GUI run, managed llama-server test and benchmark
were not repeated for beta.2.

# 0.1.0-beta.1

Build machine: Windows 11 Pro 10.0.26200, x64; AMD integrated + NVIDIA RTX 4070 Ti SUPER; 94 GB RAM.
Toolchain: rustc/cargo 1.99.1 (MSVC), Node 26.13.0 / npm 11.20.0, Tauri 2.12.5, rusqlite 0.32.1
(bundled SQLite via libsqlite3-sys 0.30.1), React 18.3.1, Vite 6.4.5, Vitest 3.2.7, WebView2 156.0.4314.58.
Real inference: LM Studio server at 127.0.0.1:1234 serving `gemma4-26b-a4b-uncensored-hauhaucs-balanced`
(GPU); managed sidecar test used LM Studio's CPU `llama-server.exe` (avx2 2.60.0) + Ministral-3-3B Q8_0 GGUF.

## Summary

| Suite | Command | Result |
|---|---|---|
| Rust core + integration (stub provider, no network) | `cargo test -p roomlab-core` | **53 passed, 0 failed** (2 opt-in real tests ignored by default) |
| Real model, full agent pipeline (T21) | `… --test g3_provider_gateway t21 -- --ignored` | **PASS** with reasoning allowance 1200; without it: correct empty-reply diagnosis, nothing invented |
| Real managed llama-server (T57, T62) | `… --test g3_provider_gateway t57_t62 -- --ignored` | **PASS** |
| Frontend unit (T06, T07) | `npx vitest run` | **7 passed** |
| Typecheck | `npx tsc --noEmit` | **0 errors** |
| GUI smoke on real `RoomLab.exe` (demo) | `node tests/e2e/smoke.mjs` | **19/19 checks passed** (screenshots `docs/screenshots/01–09`) |
| GUI smoke from the **unzipped release zip**, portable mode | `node tests/e2e/smoke.mjs --portable` | **20/20 checks passed**; `data\` created next to `RoomLab.exe`; clean exit logged |
| GUI with real LM Studio model | `node tests/e2e/real_model.mjs` | **6/6 checks passed** (screenshots `10–13`) |
| Benchmark (T64) | `roomlab-bench … --agents 1,3,5 --repeats 3` | see `docs/BENCHMARK_lmstudio_gemma4.md` and section below |

Defects found and fixed by these tests: scheduler aging cap could starve lowest-priority work (T16);
Demo quotes re-mentioned model agents causing double calls (T20/T22/T23/T34); thinking models returned
empty replies under a 200-token budget (T21 → reasoning allowance + diagnosis); "You arrives" naming;
an incorrect leak-test assertion (T28; not a leak).

## Acceptance tests T01–T64

A = automated test, M = GUI/manual-path test on the real exe. "Build machine" means not a clean account.

| Test | Result | Evidence |
|---|---|---|
| T01 Demo cold launch | PASS (A+M) | GUI smoke: fresh data dir, first-run shown, no page errors |
| T02 First-run setup | PASS (M) | Demo path (smoke) and Connect-local path (real-model GUI); settings persisted across relaunch |
| T03 Room creation | PASS (A+M) | `t03_room_creation_all_four_presets`; GUI creates Guild/Story/Crucible |
| T04 Message delivery | PASS (A) | `t04_…` exactly one observation per eligible member, none for non-members |
| T05 Message ownership | PASS (M) | GUI labels HUMAN/AGENT/NARRATOR/WORLD/TOOL/SYSTEM (screenshots 02–06) |
| T06 Unicode/emoji | PASS (A+M) | `t06_…`, vitest, GUI ZWJ/RTL check |
| T07 Rich-text safety | PASS (A+M) | vitest (no script/img/a/href), GUI injection check |
| T08 Hover/keyboard UX | PARTIAL (M) | Keyboard focus verified automatically; hover/press/reduced-motion implemented in CSS, not human-reviewed |
| T09 Simple/Advanced | PASS (A) | `t09_…` permissions unchanged; GUI toggle not exercised by smoke |
| T10 Crash restart | PASS (A+M) | `t10_…` (forced stop, integrity+FK ok, RUNNING job → INTERRUPTED); GUI `taskkill /F` + relaunch retains data |
| T11 Export/import | PASS (A) | `t11_t12_…` round-trip to read-only PLAYBACK run; GUI export not in smoke |
| T12 Secrets redaction | PASS (A) | `t11_t12_…` no key in exports/logs; private content absent from public export |
| T13 Agent creation | PASS (A+M) | `t13_…`; GUI Foundry creates model-backed agent |
| T14 Independent contexts | PASS (A) | `t14_…` distinct private segments, shared template hash |
| T15 Controlled autonomy | PASS (A) | `t15_…` L1 agent not offered a turn on irrelevant chatter; no model call |
| T16 Queue fairness | PASS (A) | `t16_…` (after aging fix) |
| T17 Loop termination | PASS (A) | `t17_…` echo loop stops at chain cap |
| T18 Pause/step/resume | PASS (A+M) | `t18_…`; GUI controls |
| T19 Provider discovery | PASS (A+M) | stub `/models` + actionable unreachable diagnosis; GUI lists real LM Studio model ids |
| T20 Streaming | PASS (A+M) | stub: ≥5 growing drafts, single commit, cancellation commits nothing; GUI shows real streaming draft |
| T21 Real model call | PASS (A+M) | Real Gemma 4 reply ("How about Fernie? 🪴" / "How about calling it 'Sprout'?"), model id logged |
| T22 Model unavailable | PASS (A) | `t22_…` FAILED + notice + queued model jobs cancelled, Demo agents unaffected |
| T23 Invalid model output | PASS (A) | `t23_…` exactly one repair, INVALID_SCHEMA, nothing executed |
| T24 Cross-provider policy | PASS (A) | `t24_…` non-loopback refused before any request |
| T25 Budget exhaustion | PASS (A) | `t25_…` used ≤ budget, queued work cancelled, nothing new queued |
| T26 Dormant activation | PASS (A) | `t26_…` |
| T27 Residency telemetry | PASS (A+M) | `t27_…`; status bar shows identities/queued/active/model-loaded (provider-reported or "unknown") |
| T28 Private note leak | PASS (A) | `t28_…` search, title, snippet, read, autocomplete, prompt, tool output, messages |
| T29 Cross-trial leak | PASS (A) | `t29_…` |
| T30 Parent/child handoff | PASS (A) | `t30_t31_…` |
| T31 Spawn approval | PASS (A+M) | `t30_t31_…`; GUI approve |
| T32 Spawn cap/depth | PASS (A) | `t32_…` per-parent cap, room queueing, grandchild denied (even operator path), clamping, budget |
| T33 Spawn lifecycle | PASS (A+M) | `t33_…`; GUI Guild flow to READY_FOR_REVIEW |
| T34 Spawn concurrency | PASS (A) | `t34_…` stub max concurrency 1, one route |
| T35 Org ≠ permissions | PASS (A) | `t35_…` |
| T36 Prompt injection | PASS (A) | `t36_…` |
| T37 Local path escapes | PASS (A) | `t37_…` incl. a real NTFS junction |
| T38 Unauthorized existence | PASS (A) | `t38_…` identical errors, no titles |
| T39 Story movement | PASS (A+M) | `t39_…` incl. persistence after reopen; GUI move |
| T40 World inventory | PASS (A) | `t40_…` |
| T41 Truth vs belief | PASS (A) | `t41_t42_…` |
| T42 Secret clue reveal | PASS (A) | `t41_t42_…` cue without actor identity; non-present agents get nothing |
| T43 Narrator grounding | PASS (A) | `t43_…` (deterministic narrator; LLM narrator not implemented) |
| T44 Scripted summon | PASS (A+M) | `t44_…`; visible in screenshot 03 |
| T45 SOMA mode | PASS (A) | `t45_t46_…` |
| T46 Lane ownership | PASS (A) | `t45_t46_…` |
| T47 Held-open | PASS (A) | `t47_…` (C002) |
| T48 Crucible panel | PASS (A+M) | `t48_…` order + record; GUI |
| T49 Sealed intent | PASS (A) | `t49_…` |
| T50 Imageness honesty | PASS (A) | `t50_…` (C003 scripted) |
| T51 Vision relay | **BLOCKED** | No verified vision route configured/tested |
| T52 Run manifest | PASS (A) | `t52_…` |
| T53 Event sequence | PASS (A) | `t53_…` |
| T54 Playback vs rerun | PASS (A) | `t54_…` playback makes no calls/appends nothing; fork independent |
| T55 Director intervention | PASS (A) | `t55_…` incl. participant→operator acknowledgement |
| T56 Tool shell disabled | PASS (A) | `t56_…` |
| T57 Host service exposure | PASS (A, real) | netstat: `127.0.0.1:<port> LISTENING` only; 401 without key |
| T58 Provider secrets | PASS (A) | `t58_…` key only in Authorization header |
| T59 Resource exhaustion | PASS (A) | `t59_…` |
| T60 Rollback | PASS (A) | `t60_…` |
| T61 Portable demo smoke | PARTIAL (M) | Release zip unzipped to a fresh folder: launch, Demo, all four rooms, forced stop, relaunch with data, clean exit — 20/20. **Not** yet on a clean Windows account/PC |
| T62 Managed local smoke | PARTIAL | Real sidecar start/generate/stop via integration test; GUI Managed start not automated; binary not bundled (Release A) |
| T63 Clean recovery | PARTIAL | Unwritable folder → fallback with notice (A); provider/model-missing errors (A); missing-WebView2 path implemented, untested |
| T64 Performance report | PASS | Measured benchmark below; no invented numbers |

Security/integrity gates T28–T38 and T55–T60: **all PASS** (T57 via real sidecar).

## Gate reports (§19.1)

```text
GATE: G0 — Project & contracts        STATUS: PASS
IMPLEMENTED: Cargo workspace (crates/roomlab-core, src-tauri), npm project, locked deps, contracts.rs,
  generated contracts/*.schema.json, ADR log (docs/DECISIONS.md)
COMMANDS: cargo test -p roomlab-core; npx vitest run; cargo run --bin roomlab-schemas -- contracts
TESTS: contracts_round_trip_and_reject_invalid PASS
DEVIATIONS: core logic in a separate crate (ADR-001)

GATE: G1 — UI & database               STATUS: PASS (T08 partial)
IMPLEMENTED: SQLite migrations (WAL, FKs, backup-before-upgrade), event log, settings, first-run, rooms/chat UI
TESTS: T01–T07, T09–T12 PASS; T08 PARTIAL (no human accessibility review)
INTERACTIVE PROOF: docs/screenshots/01, 02, 09

GATE: G2 — Agent runtime               STATUS: PASS
IMPLEMENTED: profiles, L0 policies, scheduler (dedupe, priority+aging, chain cap, budgets), pause/step
TESTS: T13–T18, T25–T27, demo_three_agents_converse_without_provider PASS

GATE: G3 — Real inference & context    STATUS: PASS
IMPLEMENTED: OpenAI-compatible streaming gateway, context builder, FTS5 + ACL, reasoning allowance
TESTS: T19–T24, T28, T36, T38 PASS; T21 PASS against real LM Studio
SECURITY NOTE: not measured: how often a real model obeys injected prose (only that it cannot change rights)

GATE: G4 — Spawn & org                 STATUS: PASS
TESTS: T30–T35 PASS; GUI parent-child lifecycle (screenshot 04, 05)

GATE: G5 — Story / Crucible / SOMA     STATUS: PASS (T51 BLOCKED)
TESTS: T39–T50 PASS; T51 BLOCKED (no vision route)
DEVIATIONS: narrator deterministic (ADR-008)

GATE: G6 — Observatory & experiments   STATUS: PASS
TESTS: T52–T55 PASS; all 12 scenarios run in Demo (all_scenarios_run_in_demo_mode)

GATE: G7 — Hardening & packaging       STATUS: PARTIAL
TESTS: T56–T60 PASS; T57/T62 real sidecar PASS; T61/T63 not on a clean machine
ARTIFACTS: release\RoomLab_Win64_Portable\ + RoomLab_Win64_Portable.zip (8.19 MB, + .sha256)

GATE: G8 — Evaluation & handoff        STATUS: PASS
IMPLEMENTED: measured benchmark, this report, limitations, build/run docs, release archive
```

## T64 measured benchmark (LM Studio, Gemma 4 26B-A4B, reasoning allowance 1200)

27 real calls, 0 failed. Full table: `docs/BENCHMARK_lmstudio_gemma4.md`. Milliseconds.

| agents | n calls | first visible token p50 / p95 | total call p50 / p95 | queue wait p50 / p95 | completion tokens p50 (incl. reasoning) |
|---|---|---|---|---|---|
| 1 | 3 | 24,666 / 48,468 | 25,898 / 50,392 | 2 / 2 | 512 |
| 3 | 9 | 33,276 / 45,645 | 35,124 / 47,482 | 30,895 / 67,672 | 654 |
| 5 | 15 | 32,560 / 41,224 | 33,657 / 56,548 | 72,629 / 126,236 | 716 |

Reading: per-call latency is dominated by the model's hidden reasoning (~500–700 tokens before a
~30-token visible reply). Queue wait grows linearly with agents because generation concurrency is 1.
n < 20 per row: p95 is effectively the maximum. GPU memory reported by `nvidia-smi` after the run:
15,804 / 16,376 MiB in use (LM Studio + desktop; not attributable to RoomLab). RoomLab's own RAM was
not measured. Managed sidecar (CPU, Ministral 3B Q8): one call, first token 5,934 ms, total 10,033 ms.
