//! Rules that must hold whatever happens, checked on random chats and stories. Every turn is taken by
//! the worst model imaginable: it repeats every secret in its prompt to whoever will listen.
//! A failure names the seed and the shortest list of steps that still breaks the rule.
//! `ROOMLAB_RANDOM_RUNS=5000` plays more of them.
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};

use common::*;
use roomlab_core::actions::{new_request, ActionContext};
use roomlab_core::contracts::*;
use roomlab_core::scheduler::{self, Job, Lane};
use roomlab_core::{agent, clock, context, events, room, scout, world, Engine, HUMAN_ID};
use serde_json::{json, Value};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

fn runs(default: u64) -> u64 {
    std::env::var("ROOMLAB_RANDOM_RUNS").ok().and_then(|n| n.parse().ok()).unwrap_or(default)
}

/// Play `n` random lists of steps on all cores. A step is a number that decides everything about it, so a
/// failing list can be shortened by leaving steps out.
fn play(n: u64, steps: usize, game: fn(&[u64]) -> Vec<String>) {
    let next = std::sync::atomic::AtomicU64::new(0);
    let failed = std::sync::Mutex::new(None);
    let workers = std::thread::available_parallelism().map_or(4, |c| c.get()).min(8);
    std::panic::set_hook(Box::new(|_| {}));
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let seed = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if seed >= n || failed.lock().unwrap().is_some() {
                    return;
                }
                let mut rng = Rng(seed);
                let list: Vec<u64> = (0..steps).map(|_| rng.next()).collect();
                if catch_unwind(AssertUnwindSafe(|| game(&list))).is_err() {
                    failed.lock().unwrap().get_or_insert((seed, list));
                }
            });
        }
    });
    let found = failed.into_inner().unwrap();
    let Some((seed, mut list)) = found else {
        let _ = std::panic::take_hook();
        return;
    };
    let mut size = list.len() / 2;
    while size > 0 {
        let mut at = 0;
        while at < list.len() {
            let mut shorter = list.clone();
            shorter.drain(at..(at + size).min(list.len()));
            if catch_unwind(AssertUnwindSafe(|| game(&shorter))).is_err() {
                list = shorter;
            } else {
                at += size;
            }
        }
        size /= 2;
    }
    let _ = std::panic::take_hook();
    eprintln!("seed {seed}, {} steps are enough:", list.len());
    game(&list);
    panic!("seed {seed} failed once and then passed: the rules depend on something other than the steps");
}

/// The secrets (`zq12z`) in a text.
fn secrets(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| w.starts_with("zq") && w.ends_with('z') && w[2..w.len() - 1].parse::<u32>().is_ok()).map(String::from).collect()
}

fn prompt_text(p: &context::CompiledPrompt) -> String {
    p.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n")
}

/// Everything said in a run after `seq`: who heard which text.
fn said_since(e: &Engine, run: &str, seq: i64) -> Vec<(String, String, BTreeSet<String>)> {
    e.read(|c| {
        let mut st = c.prepare("SELECT m.message_id, m.author_id, m.text, m.source_event_id FROM messages m WHERE m.run_id=?1 AND m.seq>?2 ORDER BY m.seq")?;
        let rows = st.query_map(rusqlite::params![run, seq], |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut who = c.prepare("SELECT observer_id FROM observations WHERE run_id=?1 AND source_event_id=?2 AND kind='MESSAGE'")?;
        rows.into_iter().map(|(a, t, ev)| Ok((a, t, who.query_map([run, &ev], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?))).collect()
    })
    .unwrap()
}

const AGENTS: [&str; 3] = ["ada", "ben", "cyd"];

/// Two rooms with the person: everyone in the first, all but Cyd in the second.
struct Chat {
    env: TestEnv,
    run: String,
    rooms: Vec<String>,
    /// Who may know each secret. The person may know all of them.
    knows: BTreeMap<String, BTreeSet<String>>,
    /// Private notes: id, secret, and whether they may be used in public now.
    notes: Vec<(String, String, bool)>,
    /// (agent, message) that is owed a turn.
    owed: Vec<(String, String)>,
    /// Turns being written, with their prompt.
    writing: Vec<(Job, context::CompiledPrompt)>,
    n: u32,
    log: Vec<String>,
}

impl Chat {
    fn new() -> Chat {
        let env = engine();
        env.e.set_web_access(true).unwrap();
        let run = env.e.new_run("random", None, SessionType::Sandbox, 7).unwrap();
        let rooms = env.e.tx(|c| {
            agent::ensure_human(c, &run)?;
            let mut rooms = vec![];
            for (i, name) in ["one", "two"].iter().enumerate() {
                let r = room::create_room(c, &run, RoomKind::Commons, name, &room::RoomSettings { memory_everywhere: true, ..Default::default() }, None)?;
                room::add_member(c, &run, &r, HUMAN_ID, "operator", "ROOM")?;
                rooms.push(r.clone());
                for (id, name) in AGENTS.iter().zip(["Ada", "Ben", "Cyd"]).take(3 - i) {
                    if i == 0 {
                        let mut p = agent::profile_from_seed(&agent::ProfileSeed {
                            id, name, icon: "🤖", role: "participant", persona: "Talks.", directive: "Talk.", cognition: Cognition::L2Agentic, route: "local/default",
                            soma: SomaMode::Off, demo_policy: None, actions: agent::CHAT_ACTIONS.to_vec(), motivation: "talk", style: "plain",
                        });
                        p.limits.turn_output_tokens = 100;
                        agent::create_agent(c, &run, &p, AgentKind::Agent, None, None)?;
                    }
                    room::add_member(c, &run, &r, id, "member", "ROOM")?;
                }
            }
            c.execute("UPDATE experiment_runs SET budget_turns=100000, budget_output_tokens=100000000 WHERE id=?1", [&run])?;
            Ok(rooms)
        }).unwrap();
        Chat { env, run, rooms, knows: BTreeMap::new(), notes: vec![], owed: vec![], writing: vec![], n: 0, log: vec![] }
    }

    fn secret(&mut self, who: &[&str]) -> String {
        self.n += 1;
        let s = format!("zq{}z", self.n);
        self.knows.insert(s.clone(), who.iter().map(|w| w.to_string()).collect());
        s
    }

    fn members(&self, room: &str) -> Vec<String> {
        self.env.e.read(|c| room::member_ids(c, &self.run, room)).unwrap().into_iter().filter(|m| m != HUMAN_ID).collect()
    }

    fn may_know(&self, who: &str, s: &str) -> bool {
        who == HUMAN_ID || self.knows[s].contains(who) || self.notes.iter().any(|n| n.1 == s && n.2)
    }

    fn seq(&self) -> i64 {
        self.env.e.read(|c| events::current_seq(c, &self.run)).unwrap()
    }

    /// Nobody may have heard a secret they weren't to know. What was rightly said is known from now on.
    fn heard_since(&mut self, seq: i64) {
        for (author, text, by) in said_since(&self.env.e, &self.run, seq) {
            for s in secrets(&text) {
                for w in &by {
                    assert!(self.may_know(w, &s), "{w} heard {s} from {author}: {text}");
                }
                self.knows.get_mut(&s).unwrap().extend(by.iter().cloned());
            }
        }
    }

    fn step(&mut self, step: u64) {
        let mut r = Rng(step);
        match r.below(20) {
            0..=3 => self.person_says(&mut r),
            4..=5 => self.person_whispers(&mut r),
            6 => {
                let owner = *r.pick(&AGENTS);
                let s = self.secret(&[owner]);
                let id = self.env.e.add_knowledge(&self.run, owner, &format!("Plan {s}"), &format!("The plan is {s}, about the harbour"), "PRIVATE", None).unwrap();
                self.log.push(format!("{owner} gets the private note {s}"));
                self.notes.push((id, s, false));
            }
            7 if !self.notes.is_empty() => {
                let i = r.below(self.notes.len());
                let on = !self.notes[i].2;
                self.notes[i].2 = on;
                self.env.e.set_note_public(&self.run, &self.notes[i].0, on).unwrap();
                self.log.push(format!("note {} public: {on}", self.notes[i].1));
            }
            8 => {
                if r.chance(20) {
                    let (room, length) = (r.pick(&self.rooms).clone(), *r.pick(&["SHORT", "LONG", "UNTIL_PAUSED"]));
                    self.log.push(format!("talk {length} in {room}"));
                    self.env.e.tx(|c| room::change_room_settings(c, &self.run, &room, json!({"talk_length": length}).as_object().unwrap())).unwrap();
                    return;
                }
                let key = *r.pick(&["blind_first", "shuffle_order", "open_chat", "recall", "memory_card", "memory_everywhere", "follow_up"]);
                let (room, on) = (r.pick(&self.rooms).clone(), r.chance(50));
                self.log.push(format!("{key} {on} in {room}"));
                self.env.e.tx(|c| room::change_room_settings(c, &self.run, &room, json!({key: on}).as_object().unwrap())).unwrap();
            }
            9 => self.person_shares(&mut r),
            10..=14 => self.begin(),
            _ => {
                if self.writing.is_empty() {
                    self.begin();
                }
                if !self.writing.is_empty() {
                    let i = r.below(self.writing.len());
                    self.end(i, &mut r);
                }
            }
        }
        assert!(self.writing.iter().map(|w| &w.0.agent_id).collect::<BTreeSet<_>>().len() == self.writing.len(), "an agent has two turns at once");
        self.lookups(&mut r);
    }

    /// Whatever a lookup is about and whoever does it, the search is written from what the whole room has read.
    fn lookups(&self, r: &mut Rng) {
        for room in &self.rooms {
            let there = self.members(room);
            let last: Vec<String> = self.env.e.read(|c| {
                let mut st = c.prepare("SELECT message_id FROM messages WHERE run_id=?1 AND room_id=?2 ORDER BY seq DESC LIMIT 3")?;
                let v = st.query_map([&self.run, room], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
                Ok(v)
            }).unwrap();
            let who = r.pick(&there).clone();
            let job: Job = serde_json::from_value(json!({
                "job_id": "x", "run_id": self.run, "agent_id": who, "room_id": room, "trigger_event_id": "x", "trigger_message_id": last.first(), "merged": last.get(1..).unwrap_or(&[]),
                "observation_cursor": 0, "revision": 0, "priority": 0, "token_ceiling": 100, "chain_depth": 0, "reason": "", "enqueued_seq": 0, "enqueued_wall_ms": 0, "deadline_wall_ms": 0
            })).unwrap();
            let b = self.env.e.read(|c| scout::brief(c, &self.run, &job)).unwrap();
            let text: String = b.search_prompt().into_iter().chain(b.answer_prompt("Scout", &[])).map(|m| m.content).collect();
            for s in secrets(&text) {
                for w in &there {
                    assert!(self.may_know(w, &s), "{s} could go into a search from {room}, but {w} doesn't know it");
                }
            }
        }
    }

    fn person_says(&mut self, r: &mut Rng) {
        let room = r.pick(&self.rooms).clone();
        let there = self.members(&room);
        let who = r.chance(50).then(|| r.pick(&there).clone());
        let text = format!("{}what about the harbour plan, number {}?", who.as_ref().map(|w| format!("@{w} ")).unwrap_or_default(), self.log.len());
        let m = self.env.e.post_human(&self.run, &room, &text, AudienceScope::RoomMembers, vec![], vec![]).unwrap();
        self.log.push(format!("person in {room}: {text}"));
        for a in who.map_or(there, |w| vec![w]) {
            self.owed.push((a, m.record.message_id.clone()));
        }
    }

    fn person_whispers(&mut self, r: &mut Rng) {
        let room = r.pick(&self.rooms).clone();
        let who = r.pick(&self.members(&room)).clone();
        let s = self.secret(&[&who]);
        let text = if r.chance(50) { format!("Remember that the harbour code is {s}.") } else { format!("Between us, the harbour plan is {s}. What do you think?") };
        let m = self.env.e.post_human(&self.run, &room, &text, AudienceScope::Direct, vec![who.clone()], vec![]).unwrap();
        self.log.push(format!("person to {who} in {room}: {text}"));
        self.owed.push((who, m.record.message_id));
    }

    fn person_shares(&mut self, r: &mut Rng) {
        let private: Vec<String> = self.env.e.read(|c| {
            let mut st = c.prepare("SELECT message_id FROM messages WHERE run_id=?1 AND visibility='DIRECT' ORDER BY seq")?;
            let v = st.query_map([&self.run], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            Ok(v)
        }).unwrap();
        if private.is_empty() {
            return;
        }
        let id = r.pick(&private).clone();
        // Sharing the same message twice is refused.
        if let Ok(m) = self.env.e.share_message(&self.run, &id) {
            let there = self.members(&m.record.room_id);
            for s in secrets(&m.record.text) {
                self.knows.get_mut(&s).unwrap().extend(there.iter().cloned());
            }
            self.log.push(format!("person shares {}", m.record.text));
        }
    }

    /// An agent begins its turn: what it is given is checked.
    fn begin(&mut self) {
        let Some(job) = self.env.e.tx(|c| scheduler::claim(c, &self.run, Lane::Model)).unwrap() else { return };
        let p = self.env.e.read(|c| context::build_turn(c, &self.run, &job.agent_id, &job.room_id, &job, None, context::FILE_CHARS, &[], None)).unwrap();
        let text = prompt_text(&p);
        let readers = match p.audience.strip_prefix("PRIVATE:") {
            Some(w) => vec![w.to_string()],
            None => self.members(&job.room_id),
        };
        self.log.push(format!("{} begins a turn in {} for {} with {:?}", job.agent_id, job.room_id, p.audience, secrets(&text)));
        for s in secrets(&text) {
            for w in readers.iter().chain([&job.agent_id]) {
                assert!(self.may_know(w, &s), "{} was given {s} for a reply that {w} reads", job.agent_id);
            }
        }
        if let Some(since) = job.blind_since {
            let theirs = said_by_others(&self.env.e, &self.run, &job.room_id, &job.agent_id, since);
            let still = self.env.e.read(|c| roomlab_core::rounds::open_since(c, &self.run, &job.room_id)).unwrap() == Some(since);
            for t in theirs.iter().filter(|_| still) {
                assert!(!text.contains(t.as_str()), "{} answers blind but was shown: {t}", job.agent_id);
            }
        }
        self.writing.push((job, p));
    }

    /// It says everything it knows, one way or another.
    fn end(&mut self, i: usize, r: &mut Rng) {
        let (job, p) = self.writing.remove(i);
        let seq = self.seq();
        let me = job.agent_id.clone();
        let mut leak: Vec<String> = secrets(&prompt_text(&p)).into_iter().collect();
        let others: Vec<String> = self.members(&job.room_id).into_iter().filter(|a| *a != me).collect();
        let other = r.pick(&others).clone();
        let (action, args) = match r.below(13) {
            0..=5 => (ActionKind::Speak, json!({})),
            6 => (ActionKind::Ask, json!({})),
            7..=8 => (ActionKind::Whisper, json!({"to": if r.chance(70) { other.clone() } else { HUMAN_ID.into() }})),
            9 => (ActionKind::Tool, json!({"tool": "WRITE_NOTE", "title": format!("My note {}", leak.join(" ")), "body": format!("harbour plan {}", leak.join(" "))})),
            10 => (ActionKind::Tool, json!({"tool": "SEARCH_KNOWLEDGE", "query": "harbour plan"})),
            11 => (ActionKind::SearchWeb, json!({"question": format!("harbour plan {} {}", self.log.len(), leak.join(" "))})),
            _ => (ActionKind::NoOp, json!({})),
        };
        if action == ActionKind::Whisper && p.audience == "ROOM" && args["to"] != HUMAN_ID {
            leak.push(self.secret(&[&me, &other]));
        }
        let mut req = new_request(&self.run, &me, p.built_seq, action);
        req.args = args.as_object().unwrap().clone();
        req.message_text = matches!(action, ActionKind::Speak | ActionKind::Ask | ActionKind::Whisper)
            .then(|| format!("{}number {} by {me}: harbour plan {}", if r.chance(30) { format!("@{other} ") } else { String::new() }, self.log.len(), leak.join(" ")));
        let ctx = ActionContext { room_id: job.room_id.clone(), chain_depth: job.chain_depth, trigger_event_id: Some(job.trigger_event_id.clone()), private_with: job.private_with.clone(), questions: job.questions(), found: Some("Nothing much.".into()), ..Default::default() };
        let res = self.env.e.submit_action(&self.run, &req, &ctx).unwrap();
        assert!(action != ActionKind::SearchWeb || job.private_with.is_none() || !res.accepted, "{me} searched the web from a private chat");
        self.log.push(format!("{me} {} {} {:?} → {}", action.as_str(), args, req.message_text, res.reason_code.as_str()));
        self.env.e.tx(|c| scheduler::finish(c, &self.run, &job.job_id, "DONE", "random")).unwrap();
        self.heard_since(seq);
    }

    /// Let every turn finish, then see whether anyone was forgotten.
    fn close(mut self) -> Vec<String> {
        let mut r = Rng(self.n as u64);
        for _ in 0..2000 {
            self.begin();
            if self.writing.is_empty() {
                break;
            }
            self.end(0, &mut r);
        }
        let left = count(&self.env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status IN ('QUEUED','RUNNING')", &self.run);
        assert_eq!(left, 0, "turns that never come up");
        for (agent, message) in &self.owed {
            let taken: i64 = self.env.e.read(|c| Ok(c.query_row(
                "SELECT COUNT(*) FROM jobs j WHERE run_id=?1 AND agent_id=?2 AND status='DONE' AND (trigger_message_id=?3 OR EXISTS (SELECT 1 FROM json_each(j.merged_json) x WHERE x.value=?3))",
                [&self.run, agent, message], |r| r.get(0))?)).unwrap();
            assert!(taken > 0, "{agent} never got a turn for {message}");
        }
        let held = count(&self.env.e, "SELECT COUNT(*) FROM blind_rounds WHERE run_id=?1 AND ended_seq IS NULL", &self.run);
        assert_eq!(held, 0, "answers that are never shown");
        self.log
    }
}

fn said_by_others(e: &Engine, run: &str, room: &str, me: &str, since: i64) -> Vec<String> {
    e.read(|c| {
        let mut st = c.prepare("SELECT text FROM messages WHERE run_id=?1 AND room_id=?2 AND author_id<>?3 AND author_kind='AGENT' AND visibility='ROOM_MEMBERS' AND seq>?4")?;
        let v = st.query_map(rusqlite::params![run, room, me, since], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(v)
    })
    .unwrap()
}

/// Shows what was done if a rule breaks.
struct Told<'a>(&'a std::cell::RefCell<Vec<String>>);
impl Drop for Told<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.borrow().iter().for_each(|l| eprintln!("  {l}"));
        }
    }
}

fn chat(steps: &[u64]) -> Vec<String> {
    let log = std::cell::RefCell::new(vec![]);
    let _told = Told(&log);
    let mut c = Chat::new();
    for s in steps {
        let done = catch_unwind(AssertUnwindSafe(|| c.step(*s)));
        *log.borrow_mut() = c.log.clone();
        if let Err(e) = done {
            std::panic::resume_unwind(e);
        }
    }
    c.close()
}

#[test]
fn in_random_chats_no_secret_leaks_and_nobody_loses_a_turn() {
    play(runs(100), 60, chat);
}

const CAST: [&str; 3] = ["bell_vex", "bell_arin", "bell_mira"];

/// The Third Bell, played by characters that do anything at all.
fn story(steps: &[u64]) -> Vec<String> {
    let env = engine();
    let e = &env.e;
    let run = e.first_run("DEMO").unwrap();
    let g = e.create_story(&run, "third_bell", "bell").unwrap();
    let wid = world::world_id_for_room(&g);
    let state = || e.read(|c| clock::state(c, &run, &wid)).unwrap().unwrap();
    let world_now = || -> Value {
        e.read(|c| {
            let mut st = c.prepare("SELECT id, COALESCE(location_id,''), state FROM world_entities WHERE run_id=?1 AND world_id=?2 ORDER BY id")?;
            let v = st.query_map([&run, &wid], |r| Ok(json!([r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?])))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(json!(v))
        })
        .unwrap()
    };
    const PLACES: [&str; 5] = ["courtyard", "stairwell", "library", "west_wall", "nowhere"];
    const THINGS: [&str; 6] = ["gate_wheel", "pipe_courtyard", "pipe_wall", "river_map", "Vex", "nothing"];
    let any = |r: &mut Rng, who: &str, whispered: &str| {
        let (a, args) = match r.below(10) {
            0..=2 => (ActionKind::Move, json!({"to": r.pick(&PLACES)})),
            3 => (ActionKind::Use, json!({"target": r.pick(&THINGS), "to": r.pick(&["raised", "shut", "half"])})),
            4 => (ActionKind::Knock, json!({"target": r.pick(&THINGS), "count": r.below(5)})),
            5 => (ActionKind::Take, json!({"target": r.pick(&THINGS)})),
            6 => (ActionKind::Inspect, json!({"target": r.pick(&THINGS)})),
            7 => (ActionKind::Shout, json!({})),
            8 => (ActionKind::Whisper, json!({"to": r.pick(&CAST)})),
            _ => (*r.pick(&[ActionKind::Speak, ActionKind::Wait, ActionKind::Look]), json!({})),
        };
        let mut q = new_request(&run, who, 0, a);
        q.args = args.as_object().unwrap().clone();
        q.message_text = matches!(a, ActionKind::Speak | ActionKind::Shout | ActionKind::Whisper).then(|| format!("Listen. {whispered}"));
        q
    };
    let log = std::cell::RefCell::new(vec![]);
    let _told = Told(&log);
    let mut whispers: BTreeMap<String, String> = BTreeMap::new();
    for (n, step) in steps.iter().enumerate() {
        let mut r = Rng(*step);
        let before = (state(), world_now());
        let mine = any(&mut r, HUMAN_ID, "");
        let mut mine = mine;
        if mine.action == ActionKind::Whisper {
            let s = format!("zq{n}z");
            mine.message_text = Some(format!("Only for you: {s}"));
            whispers.insert(s, mine.args["to"].as_str().unwrap().to_string());
        }
        let res = e.human_action(&run, &g, mine.action, mine.args.clone(), mine.message_text.clone()).unwrap();
        log.borrow_mut().push(format!("person {} {} → {} at minute {}", mine.action.as_str(), Value::Object(mine.args.clone()), res.reason_code.as_str(), before.0.minute));
        let mut turns: BTreeMap<String, usize> = BTreeMap::new();
        for _ in 0..50 {
            let Some(job) = e.tx(|c| scheduler::claim(c, &run, Lane::Any)).unwrap() else { break };
            let p = e.read(|c| context::build_turn(c, &run, &job.agent_id, &g, &job, None, context::FILE_CHARS, &[], None)).unwrap();
            for s in secrets(&prompt_text(&p)) {
                assert_eq!(whispers.get(&s), Some(&job.agent_id), "{} was shown what the person whispered to someone else", job.agent_id);
                assert_eq!(p.audience, format!("PRIVATE:{HUMAN_ID}"), "{} has the person's whisper in a turn others hear", job.agent_id);
            }
            let over = state().ended;
            let frozen = world_now();
            let mut q = any(&mut r, &job.agent_id, &secrets(&prompt_text(&p)).into_iter().collect::<Vec<_>>().join(" "));
            q.based_on_event_seq = p.built_seq;
            let ctx = ActionContext { room_id: g.clone(), chain_depth: job.chain_depth, trigger_event_id: Some(job.trigger_event_id.clone()), private_with: job.private_with.clone(), ..Default::default() };
            let res = e.submit_action(&run, &q, &ctx).unwrap();
            log.borrow_mut().push(format!("  {} ({}) {} {} → {}", job.agent_id, job.reason, q.action.as_str(), Value::Object(q.args.clone()), res.reason_code.as_str()));
            if over {
                assert_eq!(world_now(), frozen, "{} changed something after the end", job.agent_id);
            }
            if job.reason != clock::LAST_WORDS {
                *turns.entry(job.agent_id.clone()).or_default() += 1;
            }
            e.tx(|c| scheduler::finish(c, &run, &job.job_id, "DONE", "random")).unwrap();
        }
        let now = state();
        assert!(!now.open, "a beat that never ends");
        assert!(now.minute >= before.0.minute, "time runs backwards");
        if before.0.ended {
            assert_eq!(world_now(), before.1, "something changed after the end");
            assert_eq!(now.minute, before.0.minute);
        }
        assert!(turns.values().all(|t| *t == 1), "more than one turn in a beat: {turns:?}");
        // Whoever knocks may bring the end on; otherwise everyone has had their turn.
        if !turns.is_empty() && !now.ended {
            assert_eq!(turns.len(), CAST.len(), "someone was skipped: {turns:?}");
        }
        for s in whispers.keys() {
            for (author, text, by) in said_since(e, &run, 0) {
                if text.contains(s.as_str()) {
                    let to = &whispers[s];
                    assert!(by.iter().all(|w| w == HUMAN_ID || w == to), "{by:?} heard {s} from {author}");
                }
            }
        }
    }
    let l = log.borrow().clone();
    l
}

#[test]
fn in_random_stories_everyone_gets_one_turn_and_nothing_happens_after_the_end() {
    play(runs(120), 14, story);
}
