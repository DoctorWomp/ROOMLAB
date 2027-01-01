//! What may happen while a reply is being written: Cancel, new messages, changed permissions, silence.
//! Suggested by the independent review of beta.4, here over real HTTP against the stub server.
mod common;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use roomlab_core::contracts::*;
use roomlab_core::runner::{DraftUpdate, JobReport};
use roomlab_core::{attachments, comms, room, Engine};

const TOOL: &str = r#"{"action":"TOOL","args":{"tool":"CALCULATE","expression":"2+2"}}"#;
const BAD_TOOL: &str = r#"{"action":"TOOL","args":{"tool":"CALCULATE","expression":"2:50 pm + 95 minutes"}}"#;
const SILENT: &str = r#"{"action":"NO_OP"}"#;

fn say(t: &str) -> String {
    format!(r#"{{"action":"SPEAK","message_text":"{t}"}}"#)
}

async fn start(replies: &[&str]) -> (TestEnv, String, String, Stub) {
    let env = engine();
    let (run, g) = sandbox(&env);
    for (id, name) in [("ada", "Ada"), ("bo", "Bo")] {
        add_model_agent(&env.e, &run, &g, id, name);
    }
    let stub = start_stub(replies.iter().map(|r| r.to_string()).collect(), 0).await;
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    env.e.update_settings(|s| s.provider.pictures = PictureMode::On).unwrap();
    (env, run, g, stub)
}

fn post(e: &Engine, run: &str, g: &str, text: &str) {
    e.post_human(run, g, text, AudienceScope::RoomMembers, vec![], vec![]).unwrap();
}

async fn turn(e: &Engine, run: &str, worker: u32) -> JobReport {
    let mut sink = |_: DraftUpdate| {};
    tokio::time::timeout(Duration::from_secs(10), e.process_model(worker, run, &mut sink)).await.expect("the turn hangs").unwrap().expect("a turn was waiting")
}

async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    for _ in 0..1000 {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("never happened: {what}");
}

fn said(e: &Engine, run: &str, g: &str, who: &str) -> Vec<String> {
    messages_text(e, run, g).into_iter().filter(|m| m.0 == who).map(|m| m.1).collect()
}

fn state(e: &Engine, run: &str, who: &str) -> String {
    e.read(|c| Ok(c.query_row("SELECT group_concat(status) FROM (SELECT status FROM jobs WHERE run_id=?1 AND agent_id=?2 ORDER BY enqueued_seq)", [run, who], |r| r.get::<_, String>(0))?)).unwrap()
}

fn picture(e: &Engine, run: &str, g: &str) -> String {
    e.tx(|c| attachments::store(c, &e.paths.attachments, run, g, "human_01", "p.png", roomlab_core::ops::TINY_PNG)).unwrap().id
}

#[tokio::test]
async fn cancel_also_stops_a_second_attempt() {
    // Unreadable output, an action that can't be carried out, and silence each lead to one.
    for first in ["{oops", BAD_TOOL, SILENT] {
        let second = say("Too late.");
        let (env, run, g, stub) = start(&[first, &second]).await;
        let e = &env.e;
        post(e, &run, &g, "@Ada when does it end?");
        stub.log.hold_from.store(2, Ordering::SeqCst);
        let press = async {
            until("the second attempt", || stub.log.chat_calls() == 2).await;
            e.request_cancel();
        };
        let (report, _) = tokio::join!(turn(e, &run, 0), press);
        // It ended without waiting for the server, which is still holding its answer.
        assert_eq!(report.outcome, "CANCELLED", "{first}");
        stub.log.hold_from.store(0, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(said(e, &run, &g, "ada").is_empty(), "{first}");
        assert_eq!(state(e, &run, "ada"), "CANCELLED", "{first}");
        assert_eq!(count(e, "SELECT COUNT(*) FROM provider_requests WHERE run_id=?1 AND status='STARTED'", &run), 0);
    }
}

#[tokio::test]
async fn cancel_wins_until_the_moment_a_reply_is_saved() {
    // Pressed when the whole reply has arrived but isn't saved yet.
    let good = say("Done.");
    let (env, run, g, _stub) = start(&[&good]).await;
    let e = &env.e;
    post(e, &run, &g, "@Ada hi");
    let mut sink = |d: DraftUpdate| {
        if d.done {
            e.request_cancel();
        }
    };
    assert_eq!(e.process_model(0, &run, &mut sink).await.unwrap().unwrap().outcome, "CANCELLED");
    assert!(said(e, &run, &g, "ada").is_empty());
    // The next question is unaffected.
    post(e, &run, &g, "@Ada again?");
    assert_eq!(turn(e, &run, 0).await.outcome, "GENERATED");
    assert_eq!(said(e, &run, &g, "ada"), ["Done."]);
}

/// Bo is writing and Ada's picture turn waits for the model. Returns once that is the case.
async fn ada_waits(e: &Engine, run: &str, stub: &Stub) {
    until("both turns under way", || stub.log.chat_calls() == 1 && state(e, run, "ada").starts_with("RUNNING")).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(stub.log.chat_calls(), 1, "Ada's request isn't sent yet");
}

async fn bo_busy_ada_with_picture() -> (TestEnv, String, String, Stub) {
    let good = say("ok");
    let (env, run, g, stub) = start(&[&good]).await;
    stub.log.hold_from.store(1, Ordering::SeqCst);
    post(&env.e, &run, &g, "@Bo hello");
    let pic = picture(&env.e, &run, &g);
    // Privately, so that Bo's turn has no picture.
    env.e.post_human(&run, &g, "which colour?", AudienceScope::Direct, vec!["ada".into()], vec![pic]).unwrap();
    (env, run, g, stub)
}

#[tokio::test]
async fn a_correction_sent_while_a_picture_reply_waits_is_seen() {
    let (env, run, g, stub) = bo_busy_ada_with_picture().await;
    let e = &env.e;
    let correct = async {
        ada_waits(e, &run, &stub).await;
        let second = picture(e, &run, &g);
        e.post_human(&run, &g, "Correction 999: use this one", AudienceScope::Direct, vec!["ada".into()], vec![second]).unwrap();
        stub.log.hold_from.store(0, Ordering::SeqCst);
    };
    let (a, b, _) = tokio::join!(turn(e, &run, 0), turn(e, &run, 1), correct);
    assert_eq!((a.outcome.as_str(), b.outcome.as_str()), ("GENERATED", "GENERATED"));
    let ada = stub.log.chats().into_iter().find(|c| c.to_string().contains("image_url")).expect("Ada's request has pictures").to_string();
    assert!(ada.contains("Correction 999"));
    assert_eq!(ada.matches("data:image/").count(), 2, "the new picture came along");
    assert_eq!(stub.log.max_concurrent.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_picture_that_arrives_while_a_text_reply_waits_is_seen() {
    let good = say("ok");
    let (env, run, g, stub) = start(&[&good]).await;
    let e = &env.e;
    stub.log.hold_from.store(1, Ordering::SeqCst);
    // Bo's picture turn has the model to itself; Ada's question has no picture yet.
    e.post_human(&run, &g, "look", AudienceScope::Direct, vec!["bo".into()], vec![picture(e, &run, &g)]).unwrap();
    let add = async {
        until("Bo's request", || stub.log.chat_calls() == 1).await;
        e.post_human(&run, &g, "which colour?", AudienceScope::Direct, vec!["ada".into()], vec![]).unwrap();
        let ada = turn(e, &run, 1);
        let late = async {
            ada_waits(e, &run, &stub).await;
            e.post_human(&run, &g, "this one", AudienceScope::Direct, vec!["ada".into()], vec![picture(e, &run, &g)]).unwrap();
            stub.log.hold_from.store(0, Ordering::SeqCst);
        };
        tokio::join!(ada, late).0
    };
    let (_, ada) = tokio::join!(turn(e, &run, 0), add);
    assert_eq!(ada.outcome, "GENERATED");
    let request = stub.log.chats()[1].to_string();
    assert!(request.contains("which colour?") && request.contains("this one"));
    assert_eq!(request.matches("data:image/").count(), 1);
    assert_eq!(stub.log.max_concurrent.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn cancel_works_before_the_first_word_arrives() {
    let good = say("Too late.");
    let (env, run, g, stub) = start(&[&good]).await;
    let e = &env.e;
    post(e, &run, &g, "@Ada hi");
    stub.log.hold_from.store(1, Ordering::SeqCst);
    let press = async {
        until("the request", || stub.log.chat_calls() == 1).await;
        e.request_cancel();
    };
    let mut last = None;
    let mut sink = |d: DraftUpdate| last = Some(d.done);
    let turn = tokio::time::timeout(Duration::from_secs(5), e.process_model(0, &run, &mut sink));
    let (report, _) = tokio::join!(turn, press);
    assert_eq!(report.expect("Cancel waited for the server").unwrap().unwrap().outcome, "CANCELLED");
    assert_eq!(last, Some(true), "the draft on screen is cleared");
}

#[tokio::test]
async fn cancel_frees_a_reply_that_is_waiting_for_the_model() {
    let (env, run, g, stub) = bo_busy_ada_with_picture().await;
    let e = &env.e;
    let press = async {
        ada_waits(e, &run, &stub).await;
        e.request_cancel();
    };
    let (a, b, _) = tokio::join!(turn(e, &run, 0), turn(e, &run, 1), press);
    assert_eq!((a.outcome.as_str(), b.outcome.as_str()), ("CANCELLED", "CANCELLED"));
    assert_eq!(stub.log.chat_calls(), 1, "Ada's request was never sent");
    assert!(said(e, &run, &g, "ada").is_empty());
}

#[tokio::test]
async fn a_direct_question_is_not_settled_by_silence() {
    // One more try, which may be a refusal in words.
    let no = say("I'd rather not say.");
    let (env, run, g, stub) = start(&[SILENT, &no]).await;
    post(&env.e, &run, &g, "@Ada what do you think?");
    assert_eq!(turn(&env.e, &run, 0).await.outcome, "GENERATED");
    assert_eq!(said(&env.e, &run, &g, "ada"), ["I'd rather not say."]);
    assert_eq!(stub.log.chat_calls(), 2);

    // Still silent: the question is reported as unanswered, not as done.
    let (env, run, g, _stub) = start(&[SILENT]).await;
    post(&env.e, &run, &g, "@Ada what do you think?");
    assert_eq!(turn(&env.e, &run, 0).await.outcome, "NO_ANSWER");
    assert_eq!(state(&env.e, &run, "ada"), "FAILED");
    assert!(messages_text(&env.e, &run, &g).iter().any(|m| m.0 == "gateway" && m.1.contains("Ada didn't answer you")));
}

#[tokio::test]
async fn silence_after_a_tool_does_not_settle_a_question_either() {
    let yes = say("Four.");
    let (env, run, g, stub) = start(&[TOOL, SILENT, &yes]).await;
    post(&env.e, &run, &g, "@Ada what is 2 plus 2, in a word?");
    turn(&env.e, &run, 0).await;
    turn(&env.e, &run, 0).await;
    assert_eq!(said(&env.e, &run, &g, "ada"), ["Four."]);
    // The follow-up is told what it is for.
    assert!(stub.log.chats()[1]["messages"][1]["content"].as_str().unwrap().contains("Trigger (tool result): Human said: @Ada what is 2 plus 2"));
}

#[tokio::test]
async fn agents_may_stay_silent_when_nobody_asked_them_directly() {
    let (env, run, g, stub) = start(&[SILENT]).await;
    let e = &env.e;
    e.tx(|c| {
        let p = comms::post(c, &run, comms::PostSpec { room_id: g.clone(), author_id: "moth".into(), text: "@Ada thoughts?".into(), ..Default::default() })?;
        roomlab_core::scheduler::on_message(c, &run, &p)
    }).unwrap();
    assert_ne!(turn(e, &run, 0).await.outcome, "NO_ANSWER");
    assert_eq!(stub.log.chat_calls(), 1);
    assert_eq!(state(e, &run, "ada"), "DONE");
}

#[tokio::test]
async fn a_draft_from_before_blocking_is_thrown_away_and_written_again() {
    let (leak, clean) = (say("The party is on Tidewell."), say("Nothing I can share."));
    let (env, run, g, stub) = start(&["{\"action\":\"SPEAK\",\"message_text\":\"noted\"}", &leak, &clean]).await;
    let e = &env.e;
    let policy = |p| e.tx(|c| {
        let mut s = room::room_settings(c, &run, &g)?;
        s.private_info_policy = p;
        room::set_room_settings(c, &run, &g, &s)
    }).unwrap();
    e.post_human(&run, &g, "The party is on Tidewell.", AudienceScope::Direct, vec!["ada".into()], vec![]).unwrap();
    turn(e, &run, 0).await;
    policy(PrivateInfoPolicy::TrustedDiscretion);
    post(e, &run, &g, "@Ada any news?");
    stub.log.hold_from.store(2, Ordering::SeqCst);
    let switch = async {
        until("the reply to be under way", || stub.log.chat_calls() == 2).await;
        policy(PrivateInfoPolicy::Block);
        stub.log.hold_from.store(0, Ordering::SeqCst);
    };
    let (first, _) = tokio::join!(turn(e, &run, 0), switch);
    assert_eq!(first.outcome, "REQUEUED");
    assert_eq!(turn(e, &run, 0).await.outcome, "GENERATED");
    let public: Vec<String> = e.read(|c| comms::list_messages(c, &run, &g, None, 50)).unwrap().into_iter().filter(|m| m.record.author_id == "ada" && m.record.visibility == AudienceScope::RoomMembers).map(|m| m.record.text).collect();
    assert_eq!(public, ["Nothing I can share."]);
    let prompts = stub.log.chats();
    assert!(prompts[1].to_string().contains("Tidewell"), "allowed at the time");
    assert!(!prompts[2].to_string().contains("Tidewell"), "neither the message nor the old draft");
}

#[tokio::test]
async fn a_live_draft_is_labelled_with_who_really_gets_it() {
    // An operator looking as a participant is shown drafts by this label.
    let good = say("Report.");
    let (env, run, g, _stub) = start(&[&good]).await;
    let e = &env.e;
    e.post_human(&run, &g, "hi", AudienceScope::Direct, vec!["ada".into()], vec![]).unwrap();
    // Ada has since become Moth's worker, so the reply goes to Moth.
    e.tx(|c| {
        c.execute("UPDATE agents SET parent_agent_id='moth' WHERE run_id=?1 AND id='ada'", [&run])?;
        Ok(c.execute("UPDATE memberships SET post_scope='PARENT_ONLY' WHERE run_id=?1 AND agent_id='ada'", [&run])?)
    }).unwrap();
    let seen = Arc::new(Mutex::new(vec![]));
    let s2 = seen.clone();
    let mut sink = move |d: DraftUpdate| s2.lock().unwrap().push(d.private_with);
    e.process_model(0, &run, &mut sink).await.unwrap().unwrap();
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty() && seen.iter().all(|w| w.as_deref() == Some("moth")), "{seen:?}");
}
