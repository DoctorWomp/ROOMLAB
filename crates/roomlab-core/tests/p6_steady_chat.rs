//! The chat keeps going when the model stumbles or is changed, and can be looked at afterwards.
mod common;

use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use common::*;
use roomlab_core::contracts::*;
use roomlab_core::ids::now_ms;
use roomlab_core::runner::THINKING_ROOM;
use roomlab_core::scheduler::{self, QUIET_MS};
use roomlab_core::soma::{parse_lane_text, take_typed_lane};
use roomlab_core::{agent, room, Engine, ViewRole};

fn say(t: &str) -> String {
    format!(r#"{{"action":"SPEAK","message_text":"{t}"}}"#)
}
const NOTHING: &str = r#"{"action":"NO_OP"}"#;

/// A sandbox with a model connected, and its open chat with Agent-X, Agent-Y and Agent-Z.
async fn open_chat(replies: Vec<String>, chunk_delay_ms: u64) -> (TestEnv, String, String, Stub) {
    let env = engine();
    let stub = start_stub(replies, chunk_delay_ms).await;
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    let run = env.e.first_run("LOCAL_CONNECTED").unwrap();
    let g = env.e.read(|c| Ok(room::list_rooms(c, &run)?.into_iter().find(|r| r.settings.open_chat).unwrap().id)).unwrap();
    (env, run, g, stub)
}

fn post(e: &Engine, run: &str, g: &str, text: &str) {
    e.post_human(run, g, text, AudienceScope::RoomMembers, vec![], vec![]).unwrap();
}

fn said(e: &Engine, run: &str, g: &str) -> Vec<(String, String)> {
    messages_text(e, run, g).into_iter().filter(|m| m.0.starts_with("agent_")).collect()
}

fn lost(e: &Engine, run: &str) -> Vec<String> {
    let mut v: Vec<String> = e.read(|c| scheduler::lost_turns(c, run)).unwrap().into_iter().map(|t| t.agent_id).collect();
    v.sort();
    v
}

fn models(stub: &Stub) -> Vec<String> {
    stub.log.chats().iter().map(|c| c["model"].as_str().unwrap().to_string()).collect()
}

async fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..600 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("waited in vain: {what}");
}

// ───────────── when the model stumbles ─────────────

#[tokio::test]
async fn a_slow_reply_is_never_cut_off_while_it_is_being_written() {
    let words = "one two three four five six seven eight nine ten eleven twelve";
    let (env, run, g, _stub) = open_chat(vec![say(words)], 420).await;
    env.e.update_settings(|s| s.provider.timeout_secs = 5).unwrap();
    post(&env.e, &run, &g, "@Agent-X count to twelve");
    let t = std::time::Instant::now();
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    assert!(t.elapsed() > Duration::from_secs(6), "the reply has to take longer than the limit to prove anything: {:?}", t.elapsed());
    assert_eq!(said(&env.e, &run, &g), vec![("agent_x".into(), words.into())]);
}

/// One agent broke the silence four times in a row, because it was the one with an open question.
#[tokio::test]
async fn nobody_breaks_the_silence_twice_in_a_row() {
    let (env, run, g, _stub) = open_chat(vec![NOTHING.into()], 0).await;
    post(&env.e, &run, &g, "hello everyone");
    drain(&env.e, &run).await;
    env.e.tx(|c| Ok(c.execute(
        "INSERT INTO memories(run_id, id, agent_id, room_id, kind, text, author_id, about_id, status, private, made_by, seq, created_at) SELECT ?1,'q','agent_x',?2,'QUESTION','Which harbour did you grow up near?','agent_x','agent_y','OPEN',0,'RULE',1,'2026-01-01T00:00:00Z'",
        [&run, &g],
    )?)).unwrap();
    let mut who = vec![];
    for _ in 0..2 {
        // Still open each time.
        env.e.tx(|c| Ok(c.execute("UPDATE memories SET status='OPEN' WHERE id='q'", [])?)).unwrap();
        who.push(env.e.tx(|c| scheduler::offer_opener(c, &run, now_ms() + QUIET_MS + 1000)).unwrap().unwrap());
        env.e.tx(|c| Ok(c.execute("UPDATE jobs SET status='DONE' WHERE run_id=?1 AND status='QUEUED'", [&run])?)).unwrap();
    }
    let agents: Vec<String> = env.e.read(|c| who.iter().map(|j| Ok(c.query_row("SELECT agent_id FROM jobs WHERE job_id=?1", [j], |r| r.get(0))?)).collect()).unwrap();
    assert_eq!(agents[0], "agent_x", "an open question goes first");
    assert_ne!(agents[1], "agent_x");
}

#[tokio::test]
async fn a_server_that_goes_silent_is_given_up_on() {
    let (env, run, g, stub) = open_chat(vec![say("too late")], 0).await;
    env.e.update_settings(|s| s.provider.timeout_secs = 5).unwrap();
    stub.log.hold_from.store(1, SeqCst);
    post(&env.e, &run, &g, "@Agent-X are you there?");
    let r = env.e.process_next(&run, &mut |_| {}).await.unwrap().unwrap();
    assert_eq!(r.outcome, "FAILED");
    assert!(r.detail.contains("did not answer in time"), "{}", r.detail);
    assert_eq!(lost(&env.e, &run), ["agent_x"]);
}

#[tokio::test]
async fn one_failed_reply_does_not_cost_the_others_their_turn() {
    let (env, run, g, stub) = open_chat(vec![say("Hello."), say("Hi."), NOTHING.into()], 0).await;
    stub.log.fail_next.store(1, SeqCst);
    post(&env.e, &run, &g, "hello everyone");
    drain(&env.e, &run).await;
    let who: Vec<String> = said(&env.e, &run, &g).into_iter().map(|m| m.0).collect();
    let failed: String = env.e.read(|c| Ok(c.query_row("SELECT agent_id FROM jobs WHERE run_id=?1 AND status='FAILED'", [&run], |r| r.get(0))?)).unwrap();
    assert!(["agent_x", "agent_y", "agent_z"].iter().all(|a| failed == *a || who.contains(&a.to_string())), "{who:?}, {failed} failed");
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='CANCELLED'", &run), 0);
}

#[tokio::test]
async fn failures_only_add_up_when_nothing_worked_in_between() {
    let (env, run, g, stub) = open_chat(vec![say("Hello."), say("Hi."), NOTHING.into()], 0).await;
    for text in ["hello everyone", "and again, everyone"] {
        stub.log.fail_next.store(1, SeqCst);
        post(&env.e, &run, &g, text);
        drain(&env.e, &run).await;
        assert_eq!(count(&env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='CANCELLED'", &run), 0, "after {text}");
    }
}

#[tokio::test]
async fn after_two_failures_the_rest_wait_and_try_again_brings_everyone_back() {
    let (env, run, g, stub) = open_chat(vec![say("Hello."), say("Hi."), say("Hey."), NOTHING.into()], 0).await;
    stub.log.fail_next.store(2, SeqCst);
    post(&env.e, &run, &g, "hello everyone");
    drain(&env.e, &run).await;
    assert_eq!(said(&env.e, &run, &g), vec![], "nothing was invented");
    assert_eq!(stub.log.chat_calls(), 2, "the third isn't sent to a model that keeps failing");
    assert_eq!(lost(&env.e, &run), ["agent_x", "agent_y", "agent_z"]);
    let status = env.e.read(|c| scheduler::runtime_status(c, &run)).unwrap();
    assert!(status.lost_turns.iter().any(|t| t.why.contains("Model reloaded")), "{:?}", status.lost_turns);
    // Nor do they start chatting on their own meanwhile.
    assert_eq!(env.e.tx(|c| scheduler::offer_opener(c, &run, now_ms() + QUIET_MS + 1000)).unwrap(), None);

    assert_eq!(env.e.retry_lost(&run).unwrap(), 3);
    assert_eq!(lost(&env.e, &run), Vec::<String>::new());
    drain(&env.e, &run).await;
    let mut who: Vec<String> = said(&env.e, &run, &g).into_iter().map(|m| m.0).collect();
    who.sort();
    assert_eq!(who, ["agent_x", "agent_y", "agent_z"]);
    assert_eq!(env.e.retry_lost(&run).unwrap(), 0, "answered, so nothing is asked twice");
}

#[tokio::test]
async fn an_old_failure_is_forgotten_once_the_agent_has_answered_later() {
    let (env, run, g, stub) = open_chat(vec![say("Here now.")], 0).await;
    stub.log.fail_next.store(1, SeqCst);
    post(&env.e, &run, &g, "@Agent-X first question");
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    assert_eq!(lost(&env.e, &run), ["agent_x"]);
    // Being silent in some other turn doesn't answer it.
    env.e.tx(|c| Ok(c.execute("INSERT INTO jobs(run_id, job_id, agent_id, room_id, trigger_event_id, trigger_message_id, observation_cursor, revision, priority, token_ceiling, status, chain_depth, reason, enqueued_seq, enqueued_wall_ms, started_wall_ms, finished_wall_ms, outcome, deadline_wall_ms, private_with, merged_json) SELECT run_id, 'job_quiet', agent_id, room_id, trigger_event_id, trigger_message_id, observation_cursor, revision, 2, token_ceiling, 'DONE', chain_depth, 'conversation', enqueued_seq+1, enqueued_wall_ms, started_wall_ms, finished_wall_ms+1, 'ACTION; NO_OP', deadline_wall_ms, private_with, merged_json FROM jobs WHERE run_id=?1 AND status='FAILED'", [&run])?)).unwrap();
    assert_eq!(lost(&env.e, &run), ["agent_x"]);
    post(&env.e, &run, &g, "@Agent-X second question");
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    assert_eq!(lost(&env.e, &run), Vec::<String>::new());
}

// ───────────── changing the model ─────────────

#[tokio::test]
async fn choosing_another_model_stops_the_stuck_reply_and_asks_the_new_one() {
    let (env, run, g, stub) = open_chat(vec![say("stuck"), say("Hello from the new one."), NOTHING.into()], 0).await;
    stub.log.hold_from.store(1, SeqCst);
    post(&env.e, &run, &g, "@Agent-X hello");
    let work = async { env.e.process_next(&run, &mut |_| {}).await.unwrap().unwrap() };
    let change = async {
        until("the first request", || stub.log.chat_calls() == 1).await;
        env.e.update_settings(|s| s.provider.model_id = Some("stub-model-2".into())).unwrap();
        env.e.restart_replies(&run).unwrap();
    };
    let (first, _) = tokio::join!(work, change);
    assert_eq!(first.outcome, "REQUEUED");
    stub.log.hold_from.store(0, SeqCst);
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    assert_eq!(models(&stub), ["stub-model", "stub-model-2"]);
    assert_eq!(said(&env.e, &run, &g), vec![("agent_x".into(), "Hello from the new one.".into())]);
}

#[tokio::test]
async fn cancel_after_a_change_of_model_still_cancels() {
    let (env, run, g, stub) = open_chat(vec![say("stuck")], 0).await;
    stub.log.hold_from.store(1, SeqCst);
    env.e.restart_replies(&run).unwrap();
    post(&env.e, &run, &g, "@Agent-X hello");
    let work = async { env.e.process_next(&run, &mut |_| {}).await.unwrap().unwrap() };
    let cancel = async {
        until("the request", || stub.log.chat_calls() == 1).await;
        env.e.request_cancel();
    };
    let (r, _) = tokio::join!(work, cancel);
    assert_eq!(r.outcome, "CANCELLED");
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='QUEUED'", &run), 0);
}

// ───────────── when you speak while they talk ─────────────

#[tokio::test]
async fn agents_drop_what_they_were_telling_each_other_when_you_speak() {
    let (env, run, g, stub) = open_chat(vec![say("Hello."), say("about the old topic")], 0).await;
    post(&env.e, &run, &g, "@Agent-X hello");
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    // The next turn continues the agents' own talk. You write while it is being written.
    stub.log.hold_from.store(2, SeqCst);
    let work = async { env.e.process_next(&run, &mut |_| {}).await.unwrap().unwrap() };
    let speak = async {
        until("the follow-up", || stub.log.chat_calls() == 2).await;
        post(&env.e, &run, &g, "something else entirely");
    };
    let (r, _) = tokio::join!(work, speak);
    assert_eq!(r.outcome, "OUTDATED");
    assert_eq!(said(&env.e, &run, &g).len(), 1, "the outdated line never appears");
    let waiting = count(&env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='QUEUED' AND reason LIKE 'group turn%'", &run);
    assert_eq!(waiting, 3, "everyone gets a turn for what you said now");
}

#[tokio::test]
async fn an_answer_to_you_is_not_dropped_when_you_write_again() {
    let (env, run, g, stub) = open_chat(vec![say("Yes, I'm here.")], 0).await;
    stub.log.hold_from.store(1, SeqCst);
    post(&env.e, &run, &g, "@Agent-X are you there?");
    let work = async { env.e.process_next(&run, &mut |_| {}).await.unwrap().unwrap() };
    let speak = async {
        until("the answer", || stub.log.chat_calls() == 1).await;
        post(&env.e, &run, &g, "take your time");
        stub.log.hold_from.store(0, SeqCst);
    };
    let (r, _) = tokio::join!(work, speak);
    assert_eq!(r.accepted, [true]);
    assert_eq!(said(&env.e, &run, &g).len(), 1);
}

// ───────────── room to think ─────────────

#[tokio::test]
async fn a_model_that_needs_more_room_to_think_gets_it() {
    let (env, run, g, stub) = open_chat(vec![ONLY_THINKS.into(), say("Now I know."), NOTHING.into()], 0).await;
    env.e.update_settings(|s| s.provider.reasoning_allowance_tokens = 0).unwrap();
    post(&env.e, &run, &g, "@Agent-X hello");
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    assert_eq!(said(&env.e, &run, &g), vec![("agent_x".into(), "Now I know.".into())]);
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    let limits: Vec<i64> = stub.log.chats().iter().map(|c| c["max_tokens"].as_i64().unwrap()).collect();
    assert_eq!(limits, [300, 300 + THINKING_ROOM, 300 + THINKING_ROOM], "remembered for the next agent");
}

#[tokio::test]
async fn a_model_that_only_ever_thinks_is_reported() {
    let (env, run, g, stub) = open_chat(vec![ONLY_THINKS.into()], 0).await;
    env.e.update_settings(|s| s.provider.reasoning_allowance_tokens = 0).unwrap();
    post(&env.e, &run, &g, "@Agent-X hello");
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    assert_eq!(stub.log.chat_calls(), 2, "one more try, no more");
    assert!(messages_text(&env.e, &run, &g).iter().any(|m| m.0 == "gateway" && m.1.contains("Thinking off")));
}

// ───────────── expression and names ─────────────

#[tokio::test]
async fn the_generalists_may_use_emoji_from_the_start() {
    let (env, run, g, _stub) = open_chat(vec![say(r"Nice one 😄🎉\n\n> Reaction lane: 🤨 → 💡 → 😄"), NOTHING.into()], 0).await;
    post(&env.e, &run, &g, "@Agent-X use some emoji");
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    assert_eq!(said(&env.e, &run, &g), vec![("agent_x".into(), "Nice one 😄🎉".into())]);
    let lane: String = env.e.read(|c| Ok(c.query_row("SELECT reaction_lane_json FROM messages WHERE run_id=?1 AND author_id='agent_x'", [&run], |r| r.get(0))?)).unwrap();
    assert!(lane.contains(r#"["🤨","💡","😄"]"#), "{lane}");
}

#[test]
fn a_lane_written_into_the_text_becomes_a_real_one() {
    let steps = |t: &str| take_typed_lane(t, SomaMode::Standard).1.map(|l| l.steps);
    // Faces contain the same characters as a typed arrow.
    assert_eq!(steps("Hi.\n> Reaction lane: @_@ -> -_- -> >_<").unwrap(), ["@_@", "-_-", ">_<"]);
    assert_eq!(steps("Hi.\n**Reaction lane:** 🤨 → 💡").unwrap(), ["🤨", "💡"]);
    assert_eq!(parse_lane_text("😤 > 😳"), ["😤", "😳"]);
    // As Gemma copied it from the history, after the text on the same line.
    let (text, lane) = take_typed_lane("Hi Womp! 🌀✨ lane[Agent-Z]: 🔵 → 🌀 → ✨", SomaMode::Standard);
    assert_eq!((text.as_str(), lane.unwrap().steps.len()), ("Hi Womp! 🌀✨", 3));
    // Text that only mentions one, and a message with nothing else in it, stay as they are.
    for t in ["A reaction lane is a row of faces.", "Reaction lane: 🤨 → 💡", "Hi.\nReaction lane: curious, then sure of it", "See lane[2]: the bowling one is free"] {
        assert_eq!(take_typed_lane(t, SomaMode::Standard), (t.to_string(), None));
    }
    // Expression off: no line with only arrows left in it, but plain characters are plain text.
    assert_eq!(take_typed_lane("Hi.\n\n> Reaction lane: 🤨 → 💡", SomaMode::Off).0, "Hi.");
    let ascii = "Hi.\n> Reaction lane: @_@ -> =)";
    assert_eq!(take_typed_lane(ascii, SomaMode::Off), (ascii.to_string(), None));
}

#[tokio::test]
async fn agents_know_you_by_the_name_you_choose() {
    let (env, run, g, stub) = open_chat(vec![say("Hi @Womp."), NOTHING.into()], 0).await;
    let name = |n: &str| env.e.tx(|c| agent::set_human(c, n, "🧑"));
    for bad in ["", "  ", "Agent-x", "everyone", "a@b", "<<DATA"] {
        assert!(name(bad).is_err(), "{bad:?} was accepted");
    }
    name(" Womp ").unwrap();
    post(&env.e, &run, &g, "@Agent-X hello");
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    assert!(stub.log.bodies().iter().any(|b| b.contains("[HUMAN] Womp: @Agent-X hello")));
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='QUEUED'", &run), 0, "naming you isn't an invitation to the others");
    let next = env.e.new_sandbox("another").unwrap();
    let kept: String = env.e.read(|c| Ok(c.query_row("SELECT display_name FROM agents WHERE run_id=?1 AND id='human_01'", [&next], |r| r.get(0))?)).unwrap();
    assert_eq!(kept, "Womp");
}

// ───────────── the debug log ─────────────

#[tokio::test]
async fn the_room_log_shows_what_was_said_and_what_was_behind_it() {
    let (env, run, g, stub) = open_chat(vec![say("Hello."), say("Hi."), say("Hey."), NOTHING.into()], 0).await;
    env.e.set_secret("provider", Some("my-very-secret-1234567890".into()));
    post(&env.e, &run, &g, "hello everyone, the key is my-very-secret-1234567890");
    drain(&env.e, &run).await;
    env.e.post_human(&run, &g, "just between us", AudienceScope::Direct, vec!["agent_y".into()], vec![]).unwrap();
    stub.log.fail_next.store(1, SeqCst);
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    let md = env.e.export_room_log(&run, &g).unwrap();
    let text = std::fs::read_to_string(&md).unwrap();
    for part in ["hello everyone", "Agent-X gets a turn (group turn offered", "stub-model", "read 120 tokens", "just between us", "→ Agent-Y (private)", "MODEL_UNAVAILABLE", "posted nothing", "## Numbers per agent", "Directive:"] {
        assert!(text.contains(part), "no {part:?} in:\n{text}");
    }
    let raw = std::fs::read_to_string(md.with_extension("json")).unwrap();
    assert!(!text.contains("very-secret") && !raw.contains("very-secret"), "keys never leave");
    let log: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(log["format"], "roomlab-room-log-v1");
    assert!(log["turns"].as_array().unwrap().len() >= 5 && log["model_requests"].as_array().unwrap().len() >= 5);
    assert!(log["model_settings_now"].get("api_key").is_none());

    env.e.set_view_role(Some(&run), ViewRole::Participant, false).unwrap();
    assert!(env.e.export_room_log(&run, &g).is_err(), "it holds private messages, so not in Participant view");
}

#[tokio::test]
async fn the_room_log_is_about_one_room_only() {
    let (env, run, g, _stub) = open_chat(vec![say("Hello."), NOTHING.into()], 0).await;
    let other = env.e.read(|c| Ok(room::list_rooms(c, &run)?.into_iter().find(|r| r.kind == RoomKind::Commons && r.id != g).unwrap().id)).unwrap();
    post(&env.e, &run, &other, "only in the other room");
    drain(&env.e, &run).await;
    let md = env.e.export_room_log(&run, &g).unwrap();
    assert!(!std::fs::read_to_string(&md).unwrap().contains("only in the other room"));
    assert!(!std::fs::read_to_string(md.with_extension("json")).unwrap().contains("only in the other room"));
}

/// Who speaks in a long talk, one letter each, after the three have answered.
async fn order(seed: i64, loose: bool) -> String {
    let stub = start_stub((0..60).map(|i| say(&format!("Thought number {i} about {}.", i * 7919))).collect(), 0).await;
    let env = engine();
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    let run = env.e.new_run("order", None, SessionType::Sandbox, seed).unwrap();
    let g = env.e.create_open_chat(&run, "talk").unwrap();
    change_room(&env.e, &run, &g, |s| (s.talk_length, s.shuffle_order, s.memory_card, s.follow_up) = (TalkLength::UntilPaused, loose, false, false));
    post(&env.e, &run, &g, "Hello");
    while said(&env.e, &run, &g).len() < 44 {
        if env.e.process_next(&run, &mut |_d| {}).await.unwrap().is_none() {
            assert!(env.e.offer_opener(&run, now_ms() + QUIET_MS).unwrap());
        }
    }
    said(&env.e, &run, &g).into_iter().filter(|(who, _)| who.starts_with("agent")).map(|(who, _)| who.chars().last().unwrap()).skip(3).collect()
}

#[tokio::test]
async fn their_own_talk_is_no_round_and_one_of_them_listens() {
    let a = order(1, true).await;
    assert_eq!(a, order(1, true).await, "the same run repeats itself");
    assert_ne!(a, order(2, true).await);
    let c: Vec<char> = a.chars().collect();
    assert!(c.windows(2).all(|w| w[0] != w[1]), "nobody answers themselves: {a}");
    // In a round each speaks again after exactly two others.
    let round = c.windows(4).filter(|w| w[0] == w[3] && w[0] != w[2]).count();
    assert!(round * 3 < c.len() * 2, "{a}");
    assert!(c.windows(4).any(|w| w[0] == w[2] && w[1] == w[3]), "two of them have an exchange: {a}");
    for x in ['x', 'y', 'z'] {
        assert!(a.split(x).all(|gap| gap.len() <= 8), "{x} is away for too long: {a}");
        assert!(a.matches(x).count() * 5 >= c.len(), "{x} gets a fair share: {a}");
    }
    let fixed: Vec<char> = order(1, false).await.chars().take(5).collect();
    assert!(fixed[0] == fixed[3] && fixed[1] == fixed[4], "switched off, they go round: {fixed:?}");
}
