//! Every question gets its turn, several agents can reply at once, and thinking can be switched off.
mod common;

use common::*;
use roomlab_core::contracts::*;
use std::sync::atomic::Ordering;

use roomlab_core::actions::ActionContext;
use roomlab_core::runner::DraftUpdate;
use roomlab_core::scheduler::{self, Lane, MAX_QUESTIONS};
use roomlab_core::Engine;

fn post(e: &Engine, run: &str, room: &str, text: &str) {
    e.post_human(run, room, text, AudienceScope::RoomMembers, vec![], vec![]).unwrap();
}

/// Model agents only, on a stub.
async fn agents(names: &[(&str, &str)], reply: &str, delay_ms: u64) -> (TestEnv, String, String, Stub) {
    let env = engine();
    let (run, room) = sandbox(&env);
    env.e.tx(|c| {
        for a in ["lumen", "moth", "sable"] {
            roomlab_core::room::remove_member(c, &run, &room, a)?;
        }
        Ok(())
    }).unwrap();
    for (id, name) in names {
        add_model_agent(&env.e, &run, &room, id, name);
    }
    let stub = start_stub(vec![format!(r#"{{"action":"SPEAK","message_text":"{reply}"}}"#)], delay_ms).await;
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    (env, run, room, stub)
}

/// The TRIGGER section of each request, in order.
fn triggers(stub: &Stub) -> Vec<String> {
    stub.log.chats().iter().map(|c| c["messages"][1]["content"].as_str().unwrap().split("## TRIGGER").nth(1).unwrap().to_string()).collect()
}

#[tokio::test]
async fn each_question_to_an_agent_gets_its_own_turn_in_order() {
    let (env, run, room, stub) = agents(&[("ada", "Ada")], "ok", 0).await;
    post(&env.e, &run, &room, "@Ada what is the capital of France?");
    post(&env.e, &run, &room, "@Ada and how tall is Everest?");
    post(&env.e, &run, &room, "just thinking out loud");
    post(&env.e, &run, &room, "@Ada last one, who wrote Emma?");
    drain(&env.e, &run).await;
    let t = triggers(&stub);
    assert_eq!(t.len(), 3, "{t:#?}");
    assert!(t[0].contains("capital of France") && t[1].contains("Everest") && t[2].contains("Emma"), "{t:#?}");
}

#[tokio::test]
async fn dms_also_get_one_turn_each() {
    let (env, run, room, stub) = agents(&[("ada", "Ada")], "ok", 0).await;
    for q in ["first secret", "second secret"] {
        env.e.post_human(&run, &room, q, AudienceScope::Direct, vec!["ada".into()], vec![]).unwrap();
    }
    drain(&env.e, &run).await;
    let t = triggers(&stub);
    assert_eq!(t.len(), 2);
    assert!(t[0].contains("first secret") && t[1].contains("second secret"));
}

#[tokio::test]
async fn an_unaddressed_message_does_not_replace_a_question() {
    // Scripted agents are offered every human message, so this used to overwrite the mention.
    let env = engine();
    let (run, room) = sandbox(&env);
    post(&env.e, &run, &room, "@Lumen what do you make of this plan?");
    post(&env.e, &run, &room, "nice weather today by the way");
    let asked: i64 = count(&env.e, "SELECT COUNT(*) FROM jobs j JOIN messages m ON m.run_id=j.run_id AND m.message_id=j.trigger_message_id WHERE j.run_id=?1 AND j.agent_id='lumen' AND m.text LIKE '@Lumen%'", &run);
    assert_eq!(asked, 1);
}

#[tokio::test]
async fn a_long_queue_does_not_expire_your_questions() {
    let (env, run, room, stub) = agents(&[("ada", "Ada")], "ok", 0).await;
    post(&env.e, &run, &room, "@Ada are you still there?");
    // Pretend the run was paused for half an hour.
    env.e.tx(|c| Ok(c.execute("UPDATE jobs SET deadline_wall_ms = deadline_wall_ms - 1800000 WHERE run_id=?1", [&run])?)).unwrap();
    drain(&env.e, &run).await;
    assert_eq!(triggers(&stub).len(), 1);
}

fn say_as(e: &Engine, run: &str, room: &str, who: &str, text: &str) {
    let mut r = roomlab_core::actions::new_request(run, who, 0, ActionKind::Speak);
    r.message_text = Some(text.into());
    let r = e.submit_action(run, &r, &ActionContext { room_id: room.into(), chain_depth: 1, ..Default::default() }).unwrap();
    assert!(r.accepted, "{r:?}");
}

#[tokio::test]
async fn a_merged_turn_is_shown_every_message() {
    let (env, run, room, stub) = agents(&[("ada", "Ada"), ("bo", "Bo"), ("cy", "Cy")], "ok", 0).await;
    say_as(&env.e, &run, &room, "bo", "@Ada is the bridge safe?");
    say_as(&env.e, &run, &room, "cy", "@Ada who has the map?");
    drain(&env.e, &run).await;
    let t = triggers(&stub);
    assert_eq!(t.len(), 1, "agents talking to agents still merge");
    assert!(t[0].contains("1. Bo said: @Ada is the bridge safe?") && t[0].contains("2. Cy said: @Ada who has the map?"), "{}", t[0]);
}

#[tokio::test]
async fn beyond_the_limit_questions_share_the_last_turn() {
    let (env, run, room, stub) = agents(&[("ada", "Ada")], "ok", 0).await;
    for i in 1..=10 {
        post(&env.e, &run, &room, &format!("@Ada question number {i}."));
    }
    drain(&env.e, &run).await;
    let t = triggers(&stub);
    assert_eq!(t.len() as i64, MAX_QUESTIONS);
    for i in 1..=10 {
        assert_eq!(t.iter().filter(|t| t.contains(&format!("question number {i}."))).count(), 1, "question {i} is asked exactly once");
    }
    assert!(t[0].contains("answer only this one"), "she knows the rest are coming");
}

#[tokio::test]
async fn two_agents_reply_at_the_same_time() {
    let (env, run, room, stub) = agents(&[("ada", "Ada"), ("bo", "Bo")], "a reply that takes a moment", 15).await;
    post(&env.e, &run, &room, "@Ada @Bo hello");
    let (mut s1, mut s2) = (|_: DraftUpdate| {}, |_: DraftUpdate| {});
    let (a, b) = tokio::join!(env.e.process_model(0, &run, &mut s1), env.e.process_model(1, &run, &mut s2));
    let mut who = vec![a.unwrap().unwrap().agent_id, b.unwrap().unwrap().agent_id];
    who.sort();
    assert_eq!(who, ["ada", "bo"]);
    assert_eq!(stub.log.max_concurrent.load(Ordering::SeqCst), 2);
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND author_id IN ('ada','bo')", &run), 2);
}

#[tokio::test]
async fn the_limit_is_respected_and_one_agent_never_doubles_up() {
    let (env, run, room, stub) = agents(&[("ada", "Ada"), ("bo", "Bo")], "a reply that takes a moment", 5).await;
    let mut sink = |_: DraftUpdate| {};
    post(&env.e, &run, &room, "@Ada one");
    post(&env.e, &run, &room, "@Ada two");
    // Two workers, but both questions are for Ada.
    let mut s2 = |_: DraftUpdate| {};
    let (_, b) = tokio::join!(env.e.process_model(0, &run, &mut sink), env.e.process_model(1, &run, &mut s2));
    assert!(b.unwrap().is_none());
    assert_eq!(stub.log.max_concurrent.load(Ordering::SeqCst), 1);
    drain(&env.e, &run).await;
    env.e.update_settings(|s| s.provider.parallel_replies = 1).unwrap();
    post(&env.e, &run, &room, "@Bo hi");
    assert!(env.e.process_model(1, &run, &mut sink).await.unwrap().is_none(), "a worker beyond the setting stays idle");
    // Nobody can set more than four.
    env.e.update_settings(|s| s.provider.parallel_replies = 99).unwrap();
    assert!(env.e.process_model(4, &run, &mut sink).await.unwrap().is_none());
    assert!(env.e.process_model(3, &run, &mut sink).await.unwrap().is_some());
}

fn claim(e: &Engine, run: &str) -> Option<String> {
    e.tx(|c| scheduler::claim(c, run, Lane::Any)).unwrap().map(|j| j.agent_id)
}

#[test]
fn turn_order_is_kept_where_it_matters() {
    let queue = |e: &Engine, run: &str, room: &str, who: &str| {
        let ev = e.tx(|c| Ok(roomlab_core::events::append(c, run, roomlab_core::events::NewEvent::system(EventType::SystemNotice, serde_json::json!({})))?.event_id)).unwrap();
        e.tx(|c| scheduler::enqueue(c, run, scheduler::EnqueueSpec { agent_id: who, room_id: room, trigger_event_id: &ev, trigger_message_id: None, priority: 1, chain_depth: 0, reason: "test", private_with: None })).unwrap();
    };
    // Story: one at a time.
    let env = engine();
    let (run, commons) = sandbox(&env);
    let story = env.e.create_room_from_template(&run, RoomKind::Story, "keep").unwrap();
    queue(&env.e, &run, &story, "mira");
    queue(&env.e, &run, &story, "vex");
    assert!(claim(&env.e, &run).is_some());
    assert!(claim(&env.e, &run).is_none(), "Story waits for the turn under way");
    // Another room carries on meanwhile.
    queue(&env.e, &run, &commons, "lumen");
    assert_eq!(claim(&env.e, &run).as_deref(), Some("lumen"));
    // Controlled trial: one at a time even in Commons.
    let env = engine();
    let (run, commons) = sandbox(&env);
    env.e.tx(|c| Ok(c.execute("UPDATE experiment_runs SET session_type='CONTROLLED_TRIAL' WHERE id=?1", [&run])?)).unwrap();
    queue(&env.e, &run, &commons, "lumen");
    queue(&env.e, &run, &commons, "moth");
    assert!(claim(&env.e, &run).is_some());
    assert!(claim(&env.e, &run).is_none());
}

#[test]
fn turns_under_way_count_against_the_budget() {
    let env = engine();
    let (run, room) = sandbox(&env);
    env.e.tx(|c| Ok(c.execute("UPDATE experiment_runs SET budget_turns = used_turns + 1 WHERE id=?1", [&run])?)).unwrap();
    post(&env.e, &run, &room, "hello all");
    assert!(claim(&env.e, &run).is_some());
    assert!(claim(&env.e, &run).is_none(), "one turn left means one worker");
}

#[tokio::test]
async fn cancel_stops_every_reply_under_way_but_not_later_ones() {
    let (env, run, room, _stub) = agents(&[("ada", "Ada"), ("bo", "Bo")], &"x".repeat(200), 15).await;
    post(&env.e, &run, &room, "@Ada @Bo hello");
    let (mut s1, mut s2) = (|_: DraftUpdate| {}, |_: DraftUpdate| {});
    let cancel = async {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        env.e.request_cancel();
    };
    let (a, b, _) = tokio::join!(env.e.process_model(0, &run, &mut s1), env.e.process_model(1, &run, &mut s2), cancel);
    assert_eq!((a.unwrap().unwrap().outcome, b.unwrap().unwrap().outcome), ("CANCELLED".into(), "CANCELLED".into()));
    post(&env.e, &run, &room, "@Ada again");
    let r = drain(&env.e, &run).await;
    assert_eq!(r[0].accepted, [true]);
}

fn asked_to_skip(stub: &Stub) -> Vec<bool> {
    stub.log.chats().iter().map(|c| c["reasoning_effort"] == "none").collect()
}

#[tokio::test]
async fn thinking_can_be_switched_and_each_reply_says_how_it_was_made() {
    let (env, run, room, stub) = agents(&[("ada", "Ada")], "ok", 0).await;
    let ask = || post(&env.e, &run, &room, "@Ada hi");
    ask();
    drain(&env.e, &run).await;
    env.e.set_thinking(ThinkingMode::Off).unwrap();
    ask();
    drain(&env.e, &run).await;
    assert_eq!(asked_to_skip(&stub), [false, true], "on by default, off when switched");
    let made: Vec<_> = env.e.read(|c| roomlab_core::comms::list_messages(c, &run, &room, None, 100)).unwrap().into_iter().filter(|m| m.record.author_id == "ada").map(|m| m.made.unwrap()).collect();
    assert_eq!(made.iter().map(|m| m.thinking).collect::<Vec<_>>(), [ThinkingMode::On, ThinkingMode::Off]);
    assert!(made.iter().all(|m| m.ms >= 0));
}

#[tokio::test]
async fn one_agent_can_differ_from_the_setting() {
    let (env, run, room, stub) = agents(&[("ada", "Ada"), ("bo", "Bo")], "ok", 0).await;
    env.e.tx(|c| {
        let mut p = roomlab_core::agent::get_profile(c, &run, "bo")?;
        p.thinking = Some(ThinkingMode::Off);
        Ok(c.execute("UPDATE agent_profiles SET profile_json=?2 WHERE run_id=?1 AND agent_id='bo'", [&run, &serde_json::to_string(&p)?])?)
    }).unwrap();
    post(&env.e, &run, &room, "@Ada hi");
    drain(&env.e, &run).await;
    post(&env.e, &run, &room, "@Bo hi");
    drain(&env.e, &run).await;
    assert_eq!(asked_to_skip(&stub), [false, true]);
}

#[tokio::test]
async fn a_server_that_cannot_skip_thinking_still_answers() {
    let (env, run, room, stub) = agents(&[("ada", "Ada")], "ok", 0).await;
    stub.log.refuse_no_thinking.store(true, Ordering::SeqCst);
    env.e.set_thinking(ThinkingMode::Off).unwrap();
    for _ in 0..2 {
        post(&env.e, &run, &room, "@Ada hi");
        drain(&env.e, &run).await;
    }
    assert_eq!(asked_to_skip(&stub), [true, false, false], "refused once, then not asked again");
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND author_id='ada'", &run), 2);
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND author_id='gateway'", &run), 1, "you are told once");
    let made: Vec<_> = env.e.read(|c| roomlab_core::comms::list_messages(c, &run, &room, None, 100)).unwrap().into_iter().filter_map(|m| m.made).collect();
    assert!(made.len() == 2 && made.iter().all(|m| m.thinking == ThinkingMode::On), "labelled as it was really made: {made:?}");
}

#[test]
fn separate_workers_do_not_change_the_order_where_it_matters() {
    // A model agent is due first and a scripted one second. The scripted worker must not jump in.
    let setup = |trial: bool, step: bool| {
        let env = engine();
        let (run, room) = sandbox(&env);
        add_model_agent(&env.e, &run, &room, "ada", "Ada");
        env.e.tx(|c| {
            if trial {
                c.execute("UPDATE experiment_runs SET session_type='CONTROLLED_TRIAL' WHERE id=?1", [&run])?;
            }
            for (who, priority) in [("ada", 0), ("lumen", 5)] {
                let ev = roomlab_core::events::append(c, &run, roomlab_core::events::NewEvent::system(EventType::SystemNotice, serde_json::json!({})))?.event_id;
                scheduler::enqueue(c, &run, scheduler::EnqueueSpec { agent_id: who, room_id: &room, trigger_event_id: &ev, trigger_message_id: None, priority, chain_depth: 0, reason: "test", private_with: None })?;
            }
            if step {
                scheduler::step(c, &run)?;
            }
            Ok(())
        }).unwrap();
        (env, run, room)
    };
    let take = |e: &Engine, run: &str, lane| e.tx(|c| scheduler::claim(c, run, lane)).unwrap().map(|j| j.agent_id);
    for (trial, step) in [(true, false), (false, true)] {
        let (env, run, _) = setup(trial, step);
        assert_eq!(take(&env.e, &run, Lane::Scripted), None, "trial={trial} step={step}");
        assert_eq!(take(&env.e, &run, Lane::Model).as_deref(), Some("ada"));
    }
    // Story and Crucible rooms: the same, within the room.
    let (env, run, room) = setup(false, false);
    env.e.tx(|c| Ok(c.execute("UPDATE rooms SET kind='STORY' WHERE run_id=?1 AND id=?2", [&run, &room])?)).unwrap();
    assert_eq!(take(&env.e, &run, Lane::Scripted), None);
    // An ordinary room carries on.
    let (env, run, _) = setup(false, false);
    assert_eq!(take(&env.e, &run, Lane::Scripted).as_deref(), Some("lumen"));
}

#[tokio::test]
async fn an_internal_error_does_not_leave_a_turn_running() {
    let (env, run, room, _stub) = agents(&[("ada", "Ada")], "ok", 0).await;
    post(&env.e, &run, &room, "@Ada hi");
    env.e.tx(|c| Ok(c.execute_batch("ALTER TABLE provider_requests RENAME TO broken")?)).unwrap();
    let mut sink = |_: DraftUpdate| {};
    assert!(env.e.process_next(&run, &mut sink).await.is_err());
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='RUNNING'", &run), 0);
}

/// Ask Ada one thing; the server gives these replies in turn. Returns what she posted, and the requests.
async fn ask(replies: &[&str]) -> (Vec<String>, usize) {
    let (env, run, room, _) = agents(&[("ada", "Ada")], "unused", 0).await;
    let stub = start_stub(replies.iter().map(|r| r.to_string()).collect(), 0).await;
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    post(&env.e, &run, &room, "@Ada when does it end?");
    drain(&env.e, &run).await;
    let said = env.e.read(|c| roomlab_core::comms::list_messages(c, &run, &room, None, 100)).unwrap().into_iter().filter(|m| m.record.author_id == "ada").map(|m| m.record.text).collect();
    (said, stub.log.chats().len())
}

#[tokio::test]
async fn a_bad_reaction_does_not_cost_the_answer() {
    // Real Gemma output: a correct answer with one reaction step instead of two or more.
    for lane in [r#"{"owner":"SOMA_EXPRESSION","steps":["🔵"]}"#, r#"{"owner":"CHARACTER","steps":["🔵","💡"]}"#] {
        let (said, calls) = ask(&[&format!(r#"{{"action":"SPEAK","message_text":"At 4:25.","reaction_lane":{lane}}}"#)]).await;
        assert_eq!((said, calls), (vec!["At 4:25.".to_string()], 1), "{lane}");
    }
}

#[tokio::test]
async fn an_unusable_action_gets_one_more_try() {
    // Also real: a calculation the calculator can't read ended the turn in silence.
    let bad = r#"{"action":"TOOL","args":{"tool":"CALCULATE","expression":"2:50 pm + 95 minutes"}}"#;
    let good = r#"{"action":"SPEAK","message_text":"At 4:25."}"#;
    assert_eq!(ask(&[bad, good]).await, (vec!["At 4:25.".to_string()], 2));
    // Only one more.
    assert_eq!(ask(&[bad, bad, good]).await, (vec![], 2));
}

#[tokio::test]
async fn a_reply_with_pictures_runs_alone() {
    // Real: with Gemma nearly filling the graphics card, a picture reply and a text reply together
    // stalled the model server for minutes. Text replies together were fine.
    let (env, run, room, stub) = agents(&[("ada", "Ada"), ("bo", "Bo")], "a reply that takes a moment", 15).await;
    env.e.update_settings(|s| s.provider.pictures = PictureMode::On).unwrap();
    let pic = env.e.tx(|c| roomlab_core::attachments::store(c, &env.e.paths.attachments, &run, &room, "human_01", "p.png", roomlab_core::ops::TINY_PNG)).unwrap().id;
    env.e.post_human(&run, &room, "@Ada what is this?", AudienceScope::Direct, vec!["ada".into()], vec![pic]).unwrap();
    post(&env.e, &run, &room, "@Bo hello");
    let (mut s1, mut s2) = (|_: DraftUpdate| {}, |_: DraftUpdate| {});
    let (a, b) = tokio::join!(env.e.process_model(0, &run, &mut s1), env.e.process_model(1, &run, &mut s2));
    assert!(a.unwrap().is_some() && b.unwrap().is_some(), "both are answered");
    let chats = stub.log.chats();
    assert_eq!(chats.iter().filter(|c| c.to_string().contains("image_url")).count(), 1, "only Ada's has the picture");
    assert_eq!(stub.log.max_concurrent.load(Ordering::SeqCst), 1);
}
