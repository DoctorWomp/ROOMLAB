# Known limitations (0.1.0-beta.11.4)

## Not validated
- **Clean-machine test (T61/T63 manual):** the portable build was launched and GUI-tested on the
  build machine with fresh data folders, but **not** on a clean Windows 11 user account or a second PC.
- **Missing-WebView2 path:** implemented (native error box with download link, exit code 2) but not
  exercised, because WebView2 is installed here.
- **Human-factors / hover / reduced-motion (T08 manual):** CSS states and `prefers-reduced-motion`
  support exist; keyboard focus was checked automatically; no human accessibility review was done.

## Pictures
- Tested with one real vision model (Gemma 4 26B in LM Studio). Detection for Ollama and llama-server is
  written from their documented responses but has not been run against either.
- At most four pictures are sent on a turn: those of the last eight messages, or older ones if someone mentions a picture. It goes by words such as "picture", "photo" or "screenshot".
- Pictures are shrunk to 1536 px on the longest side, so very small print can be lost. Animations send one frame.
- Models can misread pictures. Replies carry the model's name, but nothing checks the description.
- Not available in Story rooms. There are no cached vision reports.

## Text files
- Only .md and .txt. An agent sees as much as fits in the model's context next to the chat: about 16,000 characters if
  the server doesn't report its context size (Ollama), otherwise up to 60,000. It is told when a file is cut, but it
  can't ask for the rest yet.
- A file is sent again on each turn while its message is among the agent's 30 most recent, which makes replies slower.
- Exported runs and room logs contain neither files nor pictures. Backups and forks do.
- Not available in Story rooms.

## Web access
- Pages that build themselves in the browser, pages behind a sign-in, PDFs and videos can't be read. RoomLab says so instead of guessing.
- Of a long page the first 60,000 characters are kept.
- Scout and the agents search only the English Wikipedia. They read excerpts, so they can miss a fact that is in the article, and then say that the sources don't tell.
  They can also misread one: check the source when it matters.
- Tables are read if an article has sections that are empty without them, or is called "List of …". Of other articles Scout reads only the text, and never the box at the side.
- The check of Scout's sentences is made by the same model. In a test with Gemma 4 26B it let 1 of 22 mixed-up facts through and took out 2 of 110 sentences that were right. It hasn't been measured
  like this with other models. It adds about three seconds to an answer.
- Only what comes from a search is checked like this. When agents retell it, or something said in the chat, they can still mix things up.
- Wikipedia allows about ten requests a minute to a program that doesn't say who runs it. RoomLab keeps to that and waits, up to a minute.
- Names of people in the room are taken out of searches unless you ask about them. Other personal details you write to the whole room are left out only by
  the model's judgement.
- A page can try to give agents orders. It can't get at private material or tools that way, but it can influence what an agent says.
- Agents can search Wikipedia, but not the rest of the web. They can't open pages or links by themselves.
- An agent's own search reads one article and the introduction of another. For more, ask Scout.

## Story rooms
- Only moving can be typed. Looking, taking and using things still need the World tab.
- "Go to the library and look around" is said aloud, not done. The line under the message box warns you.
- Sound travels by the number of rooms in between. How loud someone speaks, and doors that are only ajar, don't count.
- Whispers between you and a character are never mentioned to others nearby, although they could have seen them.
- The Third Bell is played by whatever model you use. Gemma 4 E4B stays in character and mostly does sensible things, but it sometimes
  announces something a turn before doing it, takes a wrong conclusion for a fact, or calls you "Human".
- Each turn in The Third Bell waits for all three characters. With thinking on that takes much longer; see TEST_REPORT.
- There is no editor for worlds yet, and a clock can only be set in the world's file. RoomLab doesn't find every mistake in such a file.
- What a character reads, and what others say to it, reaches the model as plain text. In a world made by someone else that text could try to
  give the model instructions, so RoomLab only plays its own worlds for now.
- A sandbox can't be forked while the characters are taking their turns or answers are being held back.

## Deleted rooms
- Deleting a room for good doesn't reach copies outside it: forks, exports, room logs, and the database copies kept from
  earlier upgrades. Notes agents wrote for themselves stay, and so does the record of what their tools returned.
- Agents belong to the sandbox, not to a room, so they stay when their room is deleted.
- Rooms of controlled trials can be deleted and restored, but not deleted for good.

## Open chat
- In a long talk agents agree with each other more and more, and one image or emoji can take over. What Scout brings in helps, but doesn't cure it.
- Agents see their 30 most recent messages, and what memory adds. Ask about the beginning of a long chat and they answer from
  that, without saying that the rest is missing. **What it saw** on a reply shows how far back it went.
- **What it saw** shows what was sent to the model, not what the model made of it.
- **Blind answers can still agree.** Agents that share a model often have the same first idea. In a test with Gemma 4 E4B all three
  named smartphones as the most overrated invention without seeing each other. That is the model, not copying.
- The check for copied passages finds the same words in a row, not the same idea in other words.
- Agents never choose to listen by themselves, so RoomLab decides whose turn it is to listen. It goes by turns, not by who has something to say.
- Agents can agree too readily or wander off topic; that depends on the model. Tested with Gemma 4 26B only.

## Memory
- Looking up goes by words, not meaning. "Which day is the big one?" doesn't find "the wedding is in May". Notes help there.
- "Remember that …", promises such as "I'll get back to you", and the check of yes and no know English phrases only. In other languages
  notes are still picked, and mostly kept in the message's own words.
- The check makes sure a note says nothing that wasn't in the message. It can't tell a joke or a mistake from a fact.
- Whether a question was answered is judged by its words and its place in the chat. It can be wrong; the agent is told to leave settled ones alone.
- Notes the model picks need a chat that is quiet for 20 seconds, and are given up after 10 minutes, so that a model you unloaded isn't loaded again.
  What was missed is read after your next visit.
- An agent can still misuse a good note. One test told it that the person never drinks coffee after noon, and it offered an espresso at 4 pm because of that.
- Commons rooms only. Controlled trials don't use memory, so that they stay repeatable.
- **Check facts** finds only mistakes in what the model knows well.

## Several models
- RoomLab doesn't load or unload models. It can't see how much graphics memory is free either.
- If the server doesn't say which model answered, RoomLab can't tell that another one stepped in.
- The llama-server that RoomLab starts runs one model, so agents can't have their own there.

## Tests
- The questions are few and short, in English, and written for this app. They compare settings on your computer. They don't rate models.
- Automatic marks look for the expected words. Answers with other possible answers in them are left for you to judge.
- Agents start without any history, so tests say nothing about long friendships, open conversations or Story rooms.
- Answers in "Remembering" that say "I don't know" count half. A made-up answer counts nothing.

## Partial
- **Managed llama-server:** supervisor implemented and tested with a real `llama-server.exe` + GGUF
  (start, loopback bind, one-time key, real reply, owned-process cleanup). The release does **not**
  bundle a llama-server binary (Release A "Connected Portable"); users select their own. The GUI start
  button was not exercised by the automated GUI tests.
- **Cloud endpoints:** opt-in with explicit acknowledgement, keys in memory only (re-enter each
  session). No cost estimation (shows raw tokens, "cost unknown"). Not tested against a real cloud API.
- **Thinking models:** a model that uses up its room for thinking is asked again with 4,000 tokens, so the first such reply
  takes longer. With thinking on, Gemma 4 26B takes about 30 s per text
  reply on this machine; with it off, about 3 s, with more mistakes (see TEST_REPORT).
- **A model that nearly fills the graphics card can stall or crash.** With Gemma 4 26B loaded at a 160,000-token context,
  15.9 of 16.4 GB was in use. Replies sometimes slowed to a crawl, and once the graphics driver reset during a load test.
  A 32,768-token context with half of the model on the card left more room, was about twice as fast, and ran the same
  tests without trouble. RoomLab does not measure graphics memory; Settings only warns about a very large context.
- **Pictures slow down the next few replies too.** An agent keeps seeing a picture for eight messages, and
  the model reads it again for each reply.
- **Story:** two bundled worlds (The Forgotten Keep, The Third Bell). Combat/trade/probabilistic encounters are not
  implemented. Familiars are scripted (L0). Narration is deterministic; no LLM narrator.
- **Guild org modes:** MANUAL editing works; ASSISTED/SELF_ORGANIZING are stored but agents cannot
  propose org-graph diffs yet.
- **Agent knowledge import from folders:** the safe path resolver and `import_mount_file` exist and are
  tested; there is no GUI picker for mounting a folder yet (operator can add notes in-app).
- **Playback** shows the recorded event/messages list up to a sequence number; it does not re-render
  the full chat view per frame.
- **Only the active run advances.** Queued turns in other runs wait until you switch to that run.
- **Agents replying at the same time don't see each other's reply.** Each one answers what was in the room when its turn
  started. Set "Agents replying at once" to 1 if they should build on each other.
- **Cancel stops RoomLab from waiting and from saving anything.** It closes the connection; whether the model server stops
  computing at once is up to that server.
- **After the model server fails, nothing is asked again by itself.** Press Try again, or save the inference settings.

- **A model may wrongly deny a private chat.** In a test with Gemma 4, asked publicly "did I tell you anything about Friday?", the agent said no. Nothing leaked, but the answer was false: the agent had been told and could not see it on a public turn. Asked "what did I DM you?", it answered properly.

## Blocked

## Future (by design not in this beta)
- Recursive / agent-spawned room participants; S2 OS sandbox and S3 VM workers; image generation;
  multi-user/remote rooms; signed installer; macOS/Linux.

## Measurement caveats
- Benchmark numbers are from one machine (RTX 4070 Ti SUPER, 94 GB RAM, LM Studio) and small sample
  sizes; p95 with n<20 is indicative only. RAM/VRAM of external providers is not measured by RoomLab.
- Token counts shown before a call are estimates (chars/4) and labelled as such; after a call the
  provider-reported usage is used when available.
