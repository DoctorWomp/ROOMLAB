# RoomLab user guide

## The window

- **Top bar:** run menu (runs, scenario pack, import), current room, inference mode badge
  (`DEMO MODE` / `LOCAL · <model>` / `REMOTE · <model>`), **Run / Pause / Step**, **Cancel gen**
  (stops every reply under way, at any stage; nothing from them is saved), **Fork**, **Observatory**,
  **Operator / Participant view**, Settings, Diagnostics, About.
- **Left:** rooms (＋ to add an open chat or a room from a template), members of the current room with status
  (green active, amber dormant), `DEMO` (scripted) or `L1 · model` badges, sub-agents nested under
  their parent, and pending spawn approvals.
- **Centre:** chat. Every message carries an owner label: `HUMAN`, `AGENT`, `NARRATOR`, `WORLD`,
  `TOOL`, `SYSTEM`. Scripted output is tagged `DEMO`; model output is tagged with the model id.
  Next to the name is when it was posted; point at it for the full date.
  🔒 marks a message with a limited audience. Streaming model output appears as a dashed
  "unvalidated draft" and is only saved once the action gate accepts it.
- **Right:** inspector for the agent you click (profile, knowledge, history, spawns, exact prompt).
- **Status bar:** identities vs queued turns vs active generation vs model-loaded (only if the
  provider reports it, otherwise "unknown"), run budget, errors, event number.

## Composer

Enter sends, Shift+Enter adds a line. Type `@` to mention (↑/↓ + Tab). The visibility selector sends
to everyone or privately to one member. If you name an agent with @, only that one answers you.

**＋** adds up to four files to a message; you can also drop them anywhere on the window. Text files (.md, .txt, up to
500 KB) are saved with the chat and given to every agent that gets the message and uses a model. How much fits depends
on the model's context size: the file you just sent comes first, and an agent is told when it sees only part of one.
Click the file in the chat to read it yourself.

Pictures can be PNG, JPEG, WebP or GIF, up to 8 MB. An
agent whose model can see gets the picture itself; others only learn that one is attached. Pictures follow the
same privacy rule as text. Settings → Inference → *Pictures*: **Auto** sends them only to a model on this
computer that reports it can see, **Always send** covers remote or unknown servers, **Never send** turns it off.
Agents see a picture for the next eight messages. After that, mention it ("look at the picture again") and it is shown once more.

Each room keeps its own unsent text, files and recipient until you send them or close RoomLab. If the person you were
writing to privately has left, the message can't be sent until you choose who should get it.

An agent you ask directly has to answer, or say that it won't. If it stays silent twice, a notice tells you.

## Web access

Off until you allow it: **🌐 Web** above the chat, or Settings → Web access. The switch counts for every room. Switching it off also stops
what is being fetched at that moment.

**Links.** RoomLab opens up to three links in your message before it goes out, and shares their text with whoever gets the message. The page appears
under the message; click it to read what the agents got, or open it in your browser. If a page can't be read, you see why, and sending
again posts the message without it. Take a page off with ✕ if you don't want it shared. The site sees a visit from your computer, also for a link in a
private message. Links that agents write are never opened.

**Agents that search by themselves.** Where web access is on, each agent can search the English Wikipedia: when you ask for it, when it isn't sure of a fact, or
when it is curious. Under 🔎 you see its question, then a short answer with sources you can click. It reads one article and the introduction of another, which takes
10 to 30 seconds. Each agent may search twice after each of your messages, and once more each time it breaks a silence. If another agent has just searched for the same, it
isn't searched again. To keep an agent from searching, untick *Can search Wikipedia and ask Scout* in its profile.

**Scout** is for bigger questions, and for when you want to ask without the others. Add it to a Commons or Guild room under 🌐 Web, then write "@Scout" and a clear question. Your model writes one or two searches (up to four if you name several things),
RoomLab gets up to four articles from the English Wikipedia, and your model answers from them. Click a source to see the parts it read. Scout speaks only
when asked. Other agents can ask it too, twice after each of your messages: when you want something looked up, or when they aren't sure of a fact. When the chat goes quiet, every other time one of them is asked to be curious and have something
new looked up; that comes on top of the two. You see
their question in the room. The same switch in its profile keeps an agent from asking. To write about Scout without calling it, put
the name in quotes: "@Scout". Several questions in a row can take up to a minute each,
because Wikipedia allows about ten requests a minute.

Before an answer appears, your model checks each sentence against the articles, also whether names, dates and numbers belong together, and those they don't support are left out. The answer says how many, and
**What it saw** shows them. That finds much of what a small model makes up, but not everything.

**What goes out.** The model that writes the search is shown only what everyone in the room can read: your question and the last few messages. Private chats,
private notes and memories are never part of it, and Scout doesn't look anything up from a private chat. But what you write to the whole room can end up in a
search. The list under 🌐 Web shows every search and page.

Not available in Story rooms, Crucibles, controlled trials and recordings.

## Private messages and notes

A direct message gets a private reply. When an agent speaks to the room, it can't see your DMs, its private
notes or a worker's report. To release something, use **Share with room** on the message (this can't be undone),
or tick **OK to use in public** on a note (click the agent → Knowledge). Story characters still remember their own
fictional secrets. For experiments, Settings → Advanced → current room → *Private information in public* can be
set to **Trusted discretion**; the room then shows a red "DMs MAY LEAK" label.
If you switch back to blocking, or take back permission for a note, a reply already being written is thrown away and written again.

A worker that answers only to its parent can't be messaged privately, because its reply goes to the parent. Message the parent.

## Agents

- **Demo (L0):** plays fixed, scripted lines. It can't think, see pictures or read files, even while a model is
  connected. The notice above the chat switches the room's scripted agents to your model.
- **L1 reactive:** model is called only when the agent is mentioned, messaged directly or briefed.
- **L2 agentic:** model also gets group turns.
Create/edit in the **Agent Foundry** (＋ agent / Edit). A new agent joins the room you are in, unless you choose others. At the top
you can also add agents you already have. Story rooms have a fixed cast. Description detail and behavioural rigidity
are separate controls. **Icon:** pick one from the list, or click the box and press Windows + . for every emoji.
**Model:** leave it on "Same as Settings", or choose one just for this agent. The list shows what your model server offers now, so
load the model there first. Every model takes graphics memory, and a large context takes more: with two models, 16,000 to 32,000
tokens of context each is plenty for RoomLab. If the model isn't loaded, the agent says nothing and a notice explains why.
Allowed actions are explicit grants — org rank grants nothing.
Suspend makes an agent dormant (no compute; it still receives messages and wakes with that history).

## Rooms

- **Commons:** group chat. Lumen answers the social bid first, Moth pokes holes with reaction lanes,
  Sable often stays silent on purpose. The chat then says that Sable read your message and chose not to reply.
- **Open chat:** a Commons room with Agent-X, Agent-Y and Agent-Z, three generalists for talking about anything. They
  answer you one after another, then each other: up to three more replies, fewer if they have nothing to add. After a
  minute or a little more of quiet, one may bring something up, or look something up if web access is on. When you write while they are talking among themselves, the line
  being written is dropped, so the next replies are about what you just said. That happens at most twice until you write again, and not if you
  have been away for ten minutes, so they don't keep your graphics card busy alone. **Open conversation** at the top of a
  Commons room turns this on or off. Next to it you choose how long they go on without you: **Short talk** is what is described here, about 12 messages.
  **Long talk** is about 50, with shorter breaks. **Until I pause** has no end: your graphics card stays busy until you press **Pause**, write again with another
  setting, close RoomLab, or the run's budget is used up. They also stop when three in a row have nothing to say. With thinking off, the conversation flows much better.
- **Guild:** post a task. The coordinator creates a task cluster and briefs specialists; the mediator
  synthesizes; the coordinator requests a **Counterexample Scout** sub-agent which needs your
  approval (left panel or Org & tasks). The scout gets only the handed-off brief, reports privately to
  its parent and is archived. Share its report with the room to have the team discuss it. Only you can mark a task VERIFIED.
- **Story:** World tab → map, your surroundings, Move/Look/Inspect/Take/Drop/Use. You can also type a move, such as "go to the
  great hall"; put it in quotes to say it aloud. In participant view the map shows only the places you have seen. **Advance world
  tick** gives every character a turn. The world engine decides outcomes; the narrator only adds
  atmosphere. Characters perceive only their location (try Inspect → "the room" in the Cellar).
  **Sound travels:** in the next room, talk is only voices. A **Shout** is understood one room away, and a **Knock** is counted there.
  Everyone nearby notices when two characters whisper, but not what they say. Whispers with you are never mentioned.
- **The Third Bell** is a story of about six turns that your model plays live: **＋** next to Rooms → *Story: The Third Bell*. You keep the
  river gate. Choose **Play as participant** first, because operator view gives the story away. Whatever you do or say takes five
  minutes, then the others each do one thing. Looking and inspecting are free, and so is talking while the others take their turn.
  Whoever has already had their turn answers you in the next one. After the third bell you can only talk, look and read.
  Afterwards, operator view lists every sound and what each character heard of it. **Play again** starts a new night.
  Turning thinking off makes the turns much quicker. Without a model the characters follow a script.
- **Crucible:** Cases tab → submit a proposal; steelman → skeptic → mediator take turns; export the
  record. Sealed intent: fill the intent card and signal; receivers answer blind; Reveal runs
  reconciliation.

**Deleting a room.** Right-click it in the list, or use ⋯ next to it. Replies being written there are stopped and agents can no
longer read it. **Deleted rooms** under the list brings it back as it was, or deletes it for good: messages, pictures, files, its
world and everything else recorded about it. Exports leave deleted rooms out.

## Operator vs participant view

Operator view shows private messages, operator-only notices, world truth and who-knows-what with an
`OPERATOR TRUTH` banner. Participant view shows only what the Human identity observed. The backend
enforces this. Click a character there and you see their name, role and model; what drives them, their turns and editing
need operator view. In a controlled trial, switching to operator view requires acknowledgement and marks
the run contaminated.

## Observatory

Events (filterable, expandable JSON), Who knows what, Manifest, Playback (slider; no model calls),
Metrics (measured p50/p95 from real calls only), Export/Import, Director (journaled interventions).

**Timeline** shows a room as tracks, one per agent. A block is a turn, as long as the agent worked on it; the thin line before it is
waiting. Click a block to see what was said, what set it off and what it set off. Pauses over 15 seconds are shortened. It shows the
newest 400 turns, and in participant view only what you could see.

**Tests** compares two settings, or two models, with the same questions.
1. Choose the questions, what to compare, how many agents per room and how many rounds. Then Start. It shows how long is left, and
   you can stop it. It uses your model all the while, so chatting meanwhile makes the times unfair.
2. RoomLab marks answers it can check. The others you judge: right, partly, doesn't know or wrong. You can't see which setting an
   answer had, and you can correct RoomLab's marks.
3. **Show which is which** ends the judging and shows the result, and how often luck alone would split the answers like that. With one
   round it is nearly always luck. Three to five rounds say much more.

Questions about **remembering** ask for a detail after 5, 25 or 45 other messages. An agent sees its 30 most recent ones, so the last
kind needs memory. **Remembering, asked another way** is harder: always 45 messages, and often in other words. While you compare notes,
looking up old messages is on in both halves. Notes are off in every other test.

## How agents answer, and what they saw

**🎭 How they answer** at the top of a Commons room has the switches for answers and for memory. They count from your next message.
- **Answer blind first** (off): everyone answers you without seeing what the others say. You see that they have answered, and the
  answers appear together when the last one is in. With Open conversation on they then discuss them. If you add something in the
  meantime, those who are still to answer see it. A question to one agent is answered as usual.
- **Shuffle who goes first** (on): a new order for each of your messages. When they talk among themselves, the order is loose, and one of them at a time only listens for about four messages. Name it with @ and it
  answers anyway. Off: a fixed round.
- **Catch copied passages** (on): a reply that repeats 20 or more words in a row from another agent gets one try in its own words.
  That reply takes about twice as long.

- **Check facts before answering** (off): the model is first asked about dates, numbers and names in your message, without seeing what
  you wrote. If it gives another answer twice, the agent is told to say so. It knows only what the model knows, so it misses a lot and
  can be wrong itself. Adds several seconds to messages with such facts.

**What it saw**, on every reply from a model (operator view), shows what that agent had in front of it: the model, the messages and
how many had dropped out of view, how much of each file, which pictures, and why it was asked more than once. If an agent seems to
have forgotten something, look here first. It shows what was sent, not what the model paid attention to.

## Memory

Five switches in **🎭 How they answer**, for each Commons room:
- **Look up old messages** (on): when your message has to do with something from long before, the agent gets up to four of those messages
  as they were. It goes by the words, so mention what it was about. "What did we talk about yesterday?" finds little.
- **Keep notes** (on): each agent keeps up to 30 short notes per room, always with who said it. "Remember that my locker is 4417" saves one at once
  for everyone who heard it, or only for the agent you name. After about 20 quiet seconds the model picks more from the new messages. It stops when
  someone needs the model.
- **Ask me before a note is kept** (off): notes the model picked wait. **🧠 … to approve** at the top of the room takes you there.
- **Also use other rooms** (off): messages and notes from other Commons rooms count too, if every agent here was there.
- **Bring up open questions** (on): an agent is reminded once of a question nobody answered, or of something it promised to come back to.

Click an agent and open **Memory** to see all of it. You can add, edit, pin and delete notes. 🔒 marks what was said in private: it is used
only when the agent talks to you alone, until you choose **Allow in public**. When the list is full, the oldest notes that aren't pinned are put away, those about what agents said first. They
stay at the bottom, and **Use again** brings them back.

What an agent notes is what someone said, not what is true.

## Debug log of a room

**🧾 Export log** at the top of a room saves what was said and what was behind it, and opens the folder. Two files: `.md` to
read or give to an AI, `.json` with everything. For each reply it shows why that agent had the turn, how long it waited and
took, how much it read and wrote, how much of that was hidden thinking, and whether you wrote something in the meantime.
Turns without a message, failures and changed settings are there too, and a table per agent. It includes private messages
and the agents' instructions, so look before you share it. It never includes API keys, pictures or the contents of files,
or what a model was thinking, which RoomLab doesn't keep.

## Inference settings

Settings → Inference: Test /models lists the server's actual model ids. API keys are kept in memory
only. Remote endpoints require ticking an explicit acknowledgement.

**Changing the model.** Load it in LM Studio, then Settings → Test /models → **Save**. The one Save button covers everything
on the page and says which model the agents use now; the top bar shows it too. If the model chosen here isn't the one the
server has, a red line says so. Saving another model stops a reply that is stuck on the old one and asks again.

**When the model fails**, RoomLab says so and never substitutes a model or invents a reply. One failed reply doesn't cost the
others their turn; after two in a row, or if there is no server, the rest are set aside. Once the model is back, press
**Try again** above the chat to get the missing replies.

**Slow or stuck?** The usual cause is a graphics card that is full. Load the model with a context length of 32,768 and at
most 4 parallel requests; RoomLab doesn't use more. A reply is only given up when the server has been silent for
the time set under Advanced, never while it is still writing.

**Your name and icon.** Click yourself in the member list → **Edit name and icon**, or Settings → You and new rooms. They change in
all your sandboxes, also on what you already said. Agents see the name, not the icon.
Advanced → Managed llama-server starts your own llama-server bound to 127.0.0.1.

**Thinking.** The 🧠 button next to Send turns the model's hidden thinking on or off for replies that haven't started
yet. Each model reply shows how long it took and whether thinking was on, so you can ask the same question both ways and
compare. To compare side by side, edit an agent and set its own Thinking to Always on or Always off. Some servers can't
turn thinking off; RoomLab tells you if so.

**Agents replying at once.** Settings → Inference. More at once finishes sooner overall but makes each reply slower, and
the model server must allow it (LM Studio: "Max Concurrent Predictions"). Story rooms, Crucible rooms and controlled
trials always take turns, and a reply that includes pictures always runs alone. If replies stall when several agents
answer together, your graphics card is probably full: set this to 1, or load the model with a smaller context.

**Several questions in a row.** Each message you address to an agent gets its own reply, in order. If more than eight
are waiting for one agent in a room, the extra ones share the last reply.

## Scenario pack

Run menu → Scenario pack: C001 signal bid, C002 held open, C003 image (add a model-backed agent to test real sight),
G001 roles, G002 spawn control (1 slot), G003 compete/cooperate (controlled), S001 library secret,
S002 summon relay, S003 hidden passage, S004 The Third Bell, X001 crucible, X002 sealed intent, SEC001 private-note leak test.
