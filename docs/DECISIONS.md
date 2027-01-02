# Architecture decisions (ADR log)

**ADR-001 Workspace split.** The trusted core is a separate crate (`crates/roomlab-core`) and the
Tauri crate (`src-tauri`) is a thin, allowlisted command layer. Rationale: the security-relevant
logic is testable with `cargo test` without a window; the spec's `src-tauri/src/*.rs` module list
maps to `crates/roomlab-core/src/*.rs` (`comms.rs`, `scheduler.rs`, `spawn.rs`, `knowledge.rs`,
`world.rs`, `narrative.rs`, `soma.rs`, `experiments.rs`, `providers/`, `tools.rs` = `tools/broker.rs`).
`state.rs`/`auth.rs`/`migrations.rs` are `lib.rs`, `auth.rs`, `db.rs`.

**ADR-002 Run-scoped composite keys.** Every entity row is keyed by `(run_id, id)`. Fork = copy rows
with a new run id; cross-trial isolation (T29) falls out of every query being run-scoped.

**ADR-003 One authoritative log.** `events.seq` is allocated with `UPDATE … RETURNING` inside the
mutation's transaction, so a rolled-back action never consumes a seq (T53/T60). JSONL is export-only.

**ADR-004 Observation-mediated context.** Agents never read `messages` directly. Delivery writes an
observation per eligible recipient; the context builder joins only the reader's observations. This
makes "what was delivered" auditable and is the basis of the leak tests.

**ADR-005 Authorization inside SQL.** Knowledge search applies the ACL predicate in the FTS query's
WHERE clause, so titles/snippets of unauthorized rows are never produced (T28/T38). Unauthorized and
nonexistent reads return the same error.

**ADR-006 Plain prose = SPEAK.** Model replies with no `{` are accepted as SPEAK (lowest privilege)
when the room allows it (default on; off in Story). Any JSON-shaped reply must validate strictly
(`deny_unknown_fields`, closed enums); otherwise one bounded repair request, then NO_OP + INVALID_SCHEMA.

**ADR-007 Reasoning allowance.** Real testing with Gemma 4 26B showed thinking models can spend the
whole output budget on hidden reasoning (197/200 tokens) and return no content. RoomLab adds a
configurable allowance on top of the visible ceiling, charges actual usage, records reasoning tokens,
and posts an operator notice when a reply is empty for this reason. Nothing is invented.

**ADR-008 Deterministic narrator.** The M beta narrates with a deterministic renderer over a grounded
packet; an LLM narrator is FUTURE. The grounding validator (T43) is implemented and tested.

**ADR-009 Secrets in memory only.** Provider keys are never serialized (`#[serde(skip)]`), never
written to settings/DB/exports, and are redacted from logs/exports. Users re-enter keys per session.
(OS credential storage is a later enhancement.)

**ADR-010 Concurrency 1 (replaced by ADR-018).** One runner task processes one job at a time (spec default). Identities
are multiplexed on one route without per-identity model processes (T34).

**ADR-011 Scheduler fairness.** Effective priority = `priority×20 − min(age_in_seq, 240) + min(usage,10)`.
The first version capped aging at 60 — equal to the largest priority gap — and T16 caught that a
lowest-priority job could starve. Cap raised to 240.

**ADR-012 Portable exe, no installer.** `tauri build --no-bundle` + `tools/package_portable.ps1`.
The UI is embedded in `RoomLab.exe`; WebView2 is an OS prerequisite with a native error box if missing.

**ADR-013 GUI testing over CDP.** GUI tests drive the real `RoomLab.exe` through WebView2's
DevTools port with `playwright-core` (no bundled browser). This tests the shipped binary, not a mock.

**ADR-014 Human identity.** The operator participates as `human_01` ("Human"), a member of every room
and a character in Story worlds, subject to the same world rules.

**ADR-015 The audience is fixed before the prompt is built.** Owner decision, 2026-12-24: private
information is blocked from public speech by default. Each queued turn stores who it answers
(`jobs.private_with`). A private turn may use private material but can only answer that person;
anything that would publish (ASSIGN_TASK, REQUEST_SPAWN, task notes, whispers to others) is refused.
A public turn is built by `audience::Gate` without DMs, private notes, other rooms' documents or tool
results from private turns, so the model has nothing to paraphrase. Consequences:
- Queued turns merge only within the same room and audience, so a DM and a public question are both answered.
- Material is released deliberately: "Share with room" on a message, or "OK to use in public" on a note.
- Guild assignments are posted once in the room instead of as private briefs, because the findings are public work.
  A worker's report stays with its parent and the operator until shared.
- Story characters keep fictional secrets, in-world whispers and reports in mind. The user's own whispers stay private.
- TRUSTED_DISCRETION is a per-room experiment setting that lifts the filter. DM replies stay private even there.
- The prompt never tells an agent that something was held back, since that would reveal a private message exists.
Fixes a beta defect: a reply to a DM was posted to the whole room.

**ADR-016 Pictures go to the model as pictures, chosen by the same filter as text.** The context builder lists the
attachments of messages the turn's audience may see, so a DM picture can't enter a public turn. The gateway sends
at most four, re-encoded as PNG or JPEG, numbered to match the text. RoomLab asks the server whether the model can
see instead of guessing from its name. If a request with pictures is refused, the turn is retried once without them,
the agent is told it can't see, and the operator gets a notice. Those pictures are not sent to that model again
until RoomLab restarts.

**ADR-017 Every question gets a turn.** A message the human addresses to an agent is never merged with another one
until that agent owes eight replies in the room; from then on, further messages join the last turn, which lists all of
them. Other offers of the same kind still merge (so agents can't flood each other), and the merged turn also lists every
message. Before, merging kept only the newest message and the rest went unanswered. Questions wait up to 24 hours
instead of 10 minutes, so pausing a run doesn't drop them.

**A usable answer is never thrown away for a detail.** A malformed reaction lane is dropped and journaled, and the message
is kept. An action refused as unusable gets one more try, with the reason and the advice to answer in words.

**ADR-018 Several agents may use the model at once.** The default is 2, the setting goes up to 4. There is one worker
for scripted agents and one per allowed reply; claiming a turn is a single database transaction. An agent never has two
turns at once. Story and Crucible rooms still run one turn at a time, and so does everything in a controlled trial and
when stepping, because order matters there. If the next turn due belongs to the other kind of worker, a worker leaves
the room alone instead of overtaking. A reply that includes pictures runs alone: with Gemma 4 26B nearly filling a
16 GB card, a picture reply next to a text reply stalled LM Studio for minutes, twice, while text replies together and
picture replies alone were fine. Cancel stops every reply being written at that moment.

**ADR-019 Thinking is a switch, and each reply says how it was made.** ON leaves the model alone. OFF sends
`reasoning_effort: "none"`, plus llama-server's `enable_thinking: false` on this computer only, because cloud services
reject fields they don't know. A server that refuses is asked again without the switch, the operator is told, and the
reply is labelled as it was really made. An agent can override the setting, which allows side-by-side comparison. In a
controlled trial, a change is journaled as an intervention.

**ADR-020 Permission is checked again when it is used.** An independent review of beta.4 found places where a check made
earlier was trusted later. The rule now: whatever reaches a prompt or the room is checked at that moment, not when it was
first read, queued or typed.
- The messages that caused a turn pass the same filter as all others. Stored tool results are checked again for every
  document they contain, including its version.
- An agent's action carries the point in the log its prompt was built from. If "private information in public" was
  tightened for that room, or a note's permission taken back, after that point, a public action is refused. The turn goes
  back in the queue and its text is not reused. Loosening a rule or changing another room outdates nothing. A reply to the
  user is not outdated either, since the user may hear all of it.
- What an agent looked up on a public turn while a room was in TRUSTED_DISCRETION is marked, and disappears when blocking returns.
- A member that posts only to its parent can't be messaged privately by anyone else, because its answer would carry the message along.
- A picture belongs to one room and one message until it is deliberately shared.
- An action taken in private keeps only arguments that name existing things if the room can see its result.
What this does not cover: a model that paraphrases something it was allowed to see. Checking the text itself is planned for v0.3.

**ADR-021 Cancel wins until a reply is saved.** Cancel takes the same lock as a commit. Once it returns, nothing from a
turn already under way can be posted. A turn notes the cancel counter when it is claimed, every wait can be interrupted,
and the counter is compared again inside the transaction that commits.

**ADR-022 Silence doesn't settle a direct question.** Agents may stay silent among themselves. When the user addresses one,
in any room but Story, silence gets one more try, and a refusal in words is accepted. If it stays silent the turn is
recorded as failed (NO_ANSWER) and the user gets a notice. A question's turn is never merged with anything but another
question, and a turn that follows a tool still owes the answer.

**ADR-023 A connected model is used.** The default agents were scripted by design, so the first start always works. But they
stayed scripted after the user connected a model, and the only way out was a field in the agent editor. Now agents that
the app creates in Commons and Guild rooms use the model if one is connected. Existing agents are never switched silently;
a notice says what DEMO means and offers it. The script stays in the profile, so it can be undone. Story and Crucible
templates and the scenario pack stay scripted, because they are walk-throughs written for those scripts.

**ADR-024 Open chat is bounded by counting, not by judgment.** In a Commons room with `open_chat` on, one reply is written at
a time, so each agent has read the one before. After an agent speaks, the agent it named gets the next turn, or else the one
that has been silent longest. Nobody does if it named only the human. The number of replies since the human's last message is
capped (everyone asked, plus three). When it is quiet for 90 seconds an agent may start, twice at most and only within ten
minutes. Nothing starts in controlled trials, while paused, or without a model. Agents can always choose silence.

**ADR-025 A text file belongs to its message.** It is stored in the database, so backups and forks include it, and it passes the
same filter as its message on every turn: a file sent in private never reaches a public prompt. Its contents are marked as
untrusted data, and it can't close its own data block. Space is shared out with the current message's files first, using the
context size the server reports. Whatever is cut or left out is stated in the prompt, so an agent doesn't take a part for the whole. The current message's file is marked, because a model mixed up similar ones.

**ADR-026 Silence, not duration, is failure.** A local model may need minutes for one reply, so a total time limit cut off
replies that were being written. A request is now given up only when the server sends nothing for the time set. One failure
costs one turn; the second in a row, or a server that is not there, sets the rest aside. They stay in the database as
failed, and the user puts them back with one click. Nothing is retried by itself, so a broken server is not flooded.

**ADR-027 The person comes first.** What agents say among themselves is only worth posting if it still fits. When the person
speaks to the room, such turns are dropped, also while being written. Answers to the person are never dropped this way.

**ADR-028 The room log tells the operator everything RoomLab knows, and nothing it doesn't keep.** It has private messages and
instructions, because problems often lie there, so it needs the operator view and says so in the file. Hidden thinking is
counted but was never stored, so it can't be shown.

**ADR-029 A receipt is written when the request goes out.** What an agent was given is recorded at the moment of sending and never
worked out later from the current state, because files, members and settings change. It has references and numbers, not a second
copy of the texts. It says what was sent, not what the model paid attention to, and the screen says so too.

**ADR-030 Blind answers are stored at once and only withheld.** Keeping them in memory until everyone is done would lose them if
the app stops. So they are committed as usual, and left out of the other agents' prompts, the chat and the drafts until no turn of
the round is waiting or running. Reactions are decided at that moment. A round whose last turn failed or was cancelled still shows
its answers but sets nothing off. A failed turn that is asked again stays blind only if no answer was shown yet.

**ADR-031 Shuffled, not rotated.** With a rotating order the same agent still always follows the same one. The order comes from the
run's seed and the message, so a repeated run repeats it.

**ADR-032 Copying is measured in words in a row, and gets one second try.** Twenty identical words are no coincidence, and the test
is cheap, explainable and the same every time. Quotes, files and the person's own words don't count. The result of the second try
is posted whatever it is, and the receipt says what happened, so an agent is never silenced by the check. Similar ideas in
different words are not detected.

**ADR-033 A deleted room loses its members.** Every permission starts from membership: speaking, being woken, reading shared notes,
being named. So deleting sets the members aside with the room instead of asking every query to remember that it is gone. Restoring
puts them back. Turns that were waiting stay cancelled, because their moment has passed.

**ADR-034 Deleting for good removes rows from every table that names the room**, found from the database's own structure, so a table
added later is included. What only points there indirectly is listed by hand, and a test searches the whole database and the file
itself for a word said in that room. Deleted data is overwritten. Trials keep their record.

**ADR-035 An agent's own model is a promise.** LM Studio answers a request for a model it doesn't have with whatever is loaded. For an
agent with its own model, RoomLab therefore asks what is loaded first and checks who answered. A missing reply is better than one by
the wrong model, because comparing models would mean nothing otherwise. Agents without one keep the old behaviour.

**ADR-036 Tests run in rooms of their own, in a database of their own.** Agents who have never met can't carry anything over from one
question to the next, and the person's chats can't be touched by mistake. The results are one file each, not part of any run.

**ADR-037 A person judges without knowing the setting.** Until the reveal the backend leaves out the setting, the model, times and
counts, and shuffles the answers; hiding them only on the screen would be easy to undo by accident. Marks can't change after the
reveal. Questions are compared one by one with a sign test, so the result can say how likely plain luck is. Small tests usually can't
tell, and the screen says so.

**ADR-038 The timeline is worked out from turns that are stored anyway.** Nothing is recorded for it, so old rooms have one too. It
follows the same view as the chat: a participant isn't shown that others talked in private, or that a cause exists they can't see.

**ADR-039 Memory is what was said, never what is true.** Every note has the person who said it and the message it rests on, and is shown to
the agent that way. Small models repeat whatever stands in their prompt as fact, so a note without its source would turn one mistake into many.

**ADR-040 RoomLab saves, the model only points.** Small models say "saved" without saving, and change numbers when they retell something. So the
model names a message and a wording. The wording is kept only if every word that carries meaning is in that message; otherwise a sentence of the message
is kept. "Remember that …" needs no model at all.

**ADR-041 The original messages are searched, not summaries.** Looking up is a word search over what this agent really received. It needs no model and no index,
takes a few milliseconds, and can be explained. Rare words count more, a question counts less than a statement. Finding by meaning would need another model.

**ADR-042 Memory goes through the same gate as everything else** (ADR-015). Private messages and notes are left out before the prompt is built. Something from another
room may be used only if everyone who will read the reply was given it as well. Public and private messages are reviewed in separate
requests, so that a public note can't pick up something private.

**ADR-043 Notes are written only when nobody needs the model.** It stops at once when a turn is waiting, and doesn't start in a chat that ended more than ten minutes ago.
It costs tokens, which are counted, but no turns.

**ADR-044 An open question is brought up once.** The agent is told what it asked, not made to ask again. After that the question is closed, whatever the agent did with it.

**ADR-045 The fact check asks without showing the claim.** Gemma 4 E4B knows when Apollo 11 landed, but repeats a wrong year it has just read, whatever the instructions
say. Asked separately it gives its own answer. It counts only if it says the same twice and both differ from the claim, and the agent is told that its memory can
be wrong too. Off by default: it costs several requests and helps only where the model knows better.

**ADR-046 One event, one version per observer.** What was really done is a single operator-only event. From it, each character within reach is told what they could perceive.
Nobody is told that something is missing, because the characters, and you, must be able to be wrong. A sound never names a way its listener hasn't found.

**ADR-047 Story time moves in beats, not seconds.** You do one thing, every character does one thing, then the minutes pass. So a slow model never costs you story time, and
a deadline means the same on every computer. The beat closes when no turn is left in the room, also when turns fail or are cancelled.

**ADR-048 A key moment waits for its cue.** The second bell of The Third Bell rings with the lookout's first knock, at the latest at a set time. With a fixed time, a character that
dawdled for one turn would have undone the scene. What the characters decide is never scripted, only the world is.

**ADR-049 What a character says goes with what it does.** Gemma 4 E4B wrote a line and then chose "look", so the line was lost and the characters hardly spoke. Now words that come
with an action are said aloud. In a private conversation they are dropped, because others nearby would hear them.

**ADR-050 Each turn starts with where you are and what is new.** Small models attend to the end of the prompt. With the news of the last beat listed there, the lookout reacts
when the gate goes up; without it, it said that all was well.

**ADR-051 One turn per beat, whoever speaks to you.** Speaking to a character while the others acted gave it a second action, and so more to do before the deadline than the rest.
Now what is said to it stands at the top of its next turn. A whisper from the person gets a private turn instead of the ordinary one, because an ordinary turn may not use it.

**ADR-052 A story's cast stays in its story.** What a character is told about itself is the plot, and in a chat it would talk about it. So it can't join other rooms, in either view.
Participant view stays a point of view and not a lock: it hides what gives something away, and leaves the owner of the app all controls.

**ADR-053 Rewording a note makes it yours.** A private note may be used with another agent if that agent heard the message it came from. That holds for the message's words, not for
the person's new ones, so after an edit the note counts as written by the person.

**ADR-054 The end waits for everyone.** A bell due in the same turn as a knock falls together with it and covers the last blow. For the bell that ends a scene this cost the others
their last turn, just when it mattered, and in two of twelve recorded scenes it did. So an end only comes when the turn is over, unless the story itself ties it to a knock.

**ADR-055 RoomLab takes the steps, the model only writes.** A small model that decides for itself when to search, what to open and when to stop loses its way, and it could be talked into
opening an address that carries a secret. So Scout's steps are fixed: the model writes searches, RoomLab fetches, the model answers from what it is given. It never names an address.

**ADR-056 What can't be seen can't be searched for.** A filter on finished searches would miss a secret in other words. Instead, the request that writes the search contains only what everyone in the
room has read. For the same reason Scout refuses private chats, although a careful search would often be harmless there.

**ADR-057 Links are opened before the message goes out.** Afterwards the agents would already be answering without the page. It also lets the person see that a page can't be read, while the
message can still be changed.

**ADR-058 A cited page is shown by name, a shared page in full.** Everyone gets the text of a page the person shares. Of Scout's sources the others see only the titles, or three articles would push
the chat out of a small model's view.

**ADR-059 RoomLab doesn't tell sites who runs it.** Wikipedia allows twenty times as many requests to programs that give a contact address. That would be the user's, so it stays out unless they choose
otherwise. Instead Scout gets the introductions of all hits in one request, reuses articles it has read, and waits for its turn.

**ADR-060 Asking Scout is an action, not a way of writing.** Gemma 4 E4B knew that Scout can be asked with its name, but wrote "Could you ask Scout" to the person instead. With `LOOK_UP` the model only
gives the question and RoomLab writes the message, so the question is still seen by everyone. The offer stands at the end of the prompt (see ADR-050) and disappears once the agents have asked enough.

**ADR-061 The chat helps to understand the question, not to answer it.** With the chat in front of it, the model repeated an agent's idea as a fact from Wikipedia, and another agent then took it as confirmed.
So the first request turns the question into one that makes sense by itself, and the second sees only that and the articles.

**ADR-062 The model checks its own answer.** Told to say only what the sources say, a small model still adds things. Asked afterwards whether a source says a sentence, it is much better at noticing. That costs one
short request. A sentence without a clear verdict stays, so a muddled check can't empty an answer.

**ADR-063 Curiosity is a job.** With Scout in the room and a reminder in every prompt, Gemma 4 26B took 30 turns among agents without asking anything once; all its questions followed a message from the
person. So a quiet moment is no longer only an invitation: every other time, the turn consists of having something looked up. Every other time, because the rest should come from the agents themselves.

**ADR-064 The date stands at the end of the prompt.** It changes every minute, and a model server reads everything again that comes after a change. Story rooms have their own time, and controlled trials
must be the same each time, so neither gets it.

**ADR-065 Tables are fetched only when the text shows that they are missing.** They come from another address of Wikipedia, and ten requests a minute aren't many. Each row is written out with its section and
the names of its columns, because Scout reads excerpts, and a row by itself says nothing.

**ADR-066 Rows of tables are chosen differently from paragraphs.** By shared words alone, old rows with long notes beat "GPT-6.3; Dec 11", and a ranked list was read at random places. So words that are in most
rows don't count, months match their short forms, "latest" reserves half of the room for the newest rows, and words like "tallest" or "top" start at the top of the list whose name fits best.

**ADR-067 An agent's own search is the agent's message.** Without Scout, agents searched their notes and then said nothing useful. RoomLab now takes the same steps for them in the middle of their turn, only
shorter: two searches, one article and an introduction. The checked answer is posted as it is, under the question, instead of being told again in the agent's words: the second telling would be unchecked.
The 🔎 is set by RoomLab alone and taken out of everything else an agent writes, so a made-up search doesn't look like a real one.

**ADR-068 Notebooks also read pages without the person.** Skipping them would have been cheaper, but then agents forget what they agreed on. In return, a full notebook lets go of what agents said first.

**ADR-069 Pictures go along for eight messages.** In a real chat, replies with pictures took a median of 68 seconds and those without 13. An agent has said what it saw by then, and its words stay in the chat.

**ADR-070 The check quotes before it judges.** Asked only for YES or NO, the model approved a sentence with the date of one eclipse and the kind of another, 13 times out of 13, while it caught the same sentence among other wrong ones.
Several ways of asking were measured with Gemma 4 26B on 44 answers made from real ones, half of them with one mixed-up fact at the end. Showing only the nearest lines caught most but rejected about a fifth of the right sentences; asking about
each sentence alone missed five of 22. Copying the closest words first and then judging missed one, rejected two of 110 instead of nine, and caught the eclipse 13 times out of 13. On the other mixed-up facts it is no better than before.

**ADR-071 RoomLab decides who listens.** In a real chat no agent stayed silent in over 250 turns, and telling the model that listening is just as good changed nothing (0 of 14 turns). So one agent at a time sits out four messages of the
agents' own talk, by the run's seed. Answers to the person are never skipped, and naming an agent brings it back.

**ADR-072 Being talked about earns no turns.** In that chat one provoking agent was named in 63 of 70 messages by the others. Giving the next turn to whoever is named without an @ would have handed it the conversation.
