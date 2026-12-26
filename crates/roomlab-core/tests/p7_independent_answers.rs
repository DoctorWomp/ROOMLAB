//! What an agent saw, in which order they speak, answering without seeing each other, and echoes.
mod common;

use std::collections::BTreeSet;
use std::sync::atomic::Ordering::SeqCst;

use common::*;
use roomlab_core::contracts::*;
use roomlab_core::receipt::ReplyReceipt;
use roomlab_core::room::{self, RoomSettings};
use roomlab_core::runner::DraftUpdate;
use roomlab_core::{attachments, comms, context, rounds, scheduler, Engine, ViewRole};

const NOTHING: &str = r#"{"action":"NO_OP"}"#;

fn say(t: &str) -> String {
    serde_json::json!({"action": "SPEAK", "message_text": t}).to_string()
}

async fn chat(replies: Vec<String>, set: impl Fn(&mut RoomSettings)) -> (TestEnv, String, String, Stub) {
    let env = engine();
    let stub = start_stub(replies, 0).await;
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    let run = env.e.first_run("LOCAL_CONNECTED").unwrap();
    let g = env.e.read(|c| Ok(room::list_rooms(c, &run)?.into_iter().find(|r| r.settings.open_chat).unwrap().id)).unwrap();
    change(&env.e, &run, &g, set);
    (env, run, g, stub)
}

fn change(e: &Engine, run: &str, g: &str, set: impl Fn(&mut RoomSettings)) {
    e.tx(|c| {
        let mut s = room::room_settings(c, run, g)?;
        set(&mut s);
        room::set_room_settings(c, run, g, &s)
    })
    .unwrap();
}

fn blind(s: &mut RoomSettings) {
    s.blind_first = true;
}

fn post(e: &Engine, run: &str, g: &str, text: &str) {
    e.post_human(run, g, text, AudienceScope::RoomMembers, vec![], vec![]).unwrap();
}

async fn next(e: &Engine, run: &str) -> roomlab_core::runner::JobReport {
    e.process_next(run, &mut |_| {}).await.unwrap().expect("a turn")
}

/// What the chat window gets: (author, text, still withheld).
fn view(e: &Engine, run: &str, g: &str) -> Vec<(String, String, bool)> {
    e.read(|c| comms::list_messages(c, run, g, None, 500)).unwrap().into_iter().filter(|m| m.record.author_kind == OriginKind::Agent).map(|m| (m.record.author_id, m.record.text, m.held)).collect()
}

fn said(e: &Engine, run: &str, g: &str) -> Vec<(String, String)> {
    messages_text(e, run, g).into_iter().filter(|m| m.0.starts_with("agent_")).collect()
}

fn message_id(e: &Engine, run: &str, text: &str) -> String {
    e.read(|c| Ok(c.query_row("SELECT message_id FROM messages WHERE run_id=?1 AND text=?2", [run, text], |r| r.get(0))?)).unwrap()
}

fn receipt(e: &Engine, run: &str, text: &str) -> ReplyReceipt {
    e.reply_receipt(run, &message_id(e, run, text)).unwrap()
}

fn queued(e: &Engine, run: &str) -> i64 {
    count(e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='QUEUED'", run)
}

// ───────────── what a reply saw ─────────────

#[tokio::test]
async fn a_receipt_says_what_was_in_view_and_stays_true_afterwards() {
    let (env, run, g, _stub) = chat(vec![say("I read it."), NOTHING.into()], |_| {}).await;
    let body = format!("{}THE END", "word ".repeat(8000));
    let f = env.e.tx(|c| attachments::store(c, &env.e.paths.attachments, &run, &g, "human_01", "paper.md", body.as_bytes())).unwrap().id;
    for i in 0..34 {
        env.e.tx(|c| comms::post(c, &run, comms::PostSpec { room_id: g.clone(), author_id: "human_01".into(), text: format!("line {i}"), ..Default::default() }).map(|_| ())).unwrap();
    }
    env.e.post_human(&run, &g, "@Agent-X read this", AudienceScope::RoomMembers, vec![], vec![f.clone()]).unwrap();
    next(&env.e, &run).await;
    let before = receipt(&env.e, &run, "I read it.");
    let r = before.receipt.clone().unwrap();
    assert_eq!(before.seen.len(), 30);
    assert_eq!((before.seen[0].start.as_str(), before.seen[29].start.as_str()), ("line 5", "@Agent-X read this"));
    assert_eq!(before.earlier, 5, "five lines had already scrolled out of view");
    let file = &r.saw.files[0];
    assert_eq!((file.name.as_str(), file.total), ("paper.md", body.len() as i64));
    assert!(file.shown > 1000 && file.shown < file.total, "{file:?}");
    assert_eq!((r.audience.as_str(), r.saw.blind, r.sent.len()), ("ROOM", false, 1));
    assert_eq!((r.sent[0].why.as_str(), r.sent[0].result.as_deref()), ("first try", Some("answered")));
    assert_eq!((before.model.as_deref(), before.prompt_tokens), (Some("stub-model"), Some(120)));

    // Everything it was made from changes.
    env.e.update_settings(|s| s.provider.model_id = Some("stub-model-2".into())).unwrap();
    env.e.tx(|c| {
        c.execute("UPDATE attachments SET original_name='other.md', body='short' WHERE run_id=?1", [&run])?;
        room::remove_member(c, &run, &g, "agent_x")
    })
    .unwrap();
    let after = receipt(&env.e, &run, "I read it.");
    assert_eq!((after.receipt, after.model, after.earlier), (before.receipt, before.model, before.earlier));
}

#[tokio::test]
async fn a_receipt_matches_what_the_model_was_really_sent() {
    let (env, run, g, stub) = chat(vec![say("One."), say("Two."), say("Three."), NOTHING.into()], |_| {}).await;
    post(&env.e, &run, &g, "marker-human");
    env.e.post_human(&run, &g, "marker-private", AudienceScope::Direct, vec!["agent_y".into()], vec![]).unwrap();
    drain(&env.e, &run).await;
    let chats = stub.log.chats();
    let n: Vec<i64> = env.e.read(|c| Ok(c.prepare("SELECT json_array_length(receipt_json,'$.sent') FROM provider_requests WHERE run_id=?1 ORDER BY rowid")?.query_map([&run], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)).unwrap();
    assert_eq!(n.iter().sum::<i64>() as usize, chats.len(), "every request that went out is on a receipt");
    for text in ["One.", "Two.", "Three."] {
        let r = receipt(&env.e, &run, text);
        let sent = chats.iter().find(|b| {
            let p = b["messages"][1]["content"].as_str().unwrap();
            p.lines().filter(|l| l.starts_with('#') && !l.starts_with("##")).count() == r.seen.len() && r.seen.iter().all(|s| p.contains(&format!("#{} [", s.seq)))
        });
        assert!(sent.is_some(), "no request with exactly these messages: {:?}", r.seen);
    }
}

#[tokio::test]
async fn every_attempt_is_on_the_receipt_and_older_replies_say_not_recorded() {
    let (env, run, g, stub) = chat(vec![ONLY_THINKS.into(), "{broken".into(), say("At last."), NOTHING.into()], |_| {}).await;
    env.e.update_settings(|s| s.provider.reasoning_allowance_tokens = 0).unwrap();
    post(&env.e, &run, &g, "@Agent-X hello");
    next(&env.e, &run).await;
    let sent = receipt(&env.e, &run, "At last.").receipt.unwrap().sent;
    let what: Vec<(&str, Option<&str>)> = sent.iter().map(|s| (s.why.as_str(), s.result.as_deref())).collect();
    assert_eq!(what[..2], [("first try", Some("used up its limit thinking, without an answer")), ("again, with more room to think", Some("answered"))]);
    assert!(what[2].0.contains("was not a valid RoomLab action") && what[2].1 == Some("answered"), "{what:?}");
    assert_eq!(stub.log.chat_calls(), 3);
    assert_eq!(sent.iter().map(|s| &s.fingerprint).collect::<BTreeSet<_>>().len(), 3);

    env.e.tx(|c| Ok(c.execute("UPDATE provider_requests SET receipt_json=NULL WHERE run_id=?1", [&run])?)).unwrap();
    assert!(receipt(&env.e, &run, "At last.").receipt.is_none());
    let md = std::fs::read_to_string(env.e.export_room_log(&run, &g).unwrap()).unwrap();
    assert!(md.contains("saw: not recorded"));
    env.e.set_view_role(Some(&run), ViewRole::Participant, false).unwrap();
    assert!(env.e.reply_receipt(&run, &message_id(&env.e, &run, "At last.")).is_err(), "it tells who received what");
}

#[tokio::test]
async fn a_failed_and_a_cancelled_request_say_so() {
    let (env, run, g, stub) = chat(vec![say("never"), NOTHING.into()], |_| {}).await;
    let last = || -> (String, serde_json::Value) {
        env.e.read(|c| Ok(c.query_row("SELECT status, receipt_json FROM provider_requests WHERE run_id=?1 ORDER BY rowid DESC LIMIT 1", [&run], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?)).map(|(s, r)| (s, serde_json::from_str(&r).unwrap())).unwrap()
    };
    stub.log.fail_next.store(1, SeqCst);
    post(&env.e, &run, &g, "@Agent-X hello");
    next(&env.e, &run).await;
    let (status, r) = last();
    assert!(status == "FAILED" && r["sent"][0]["result"].as_str().unwrap().starts_with("failed: "), "{r}");
    stub.log.hold_from.store(1, SeqCst);
    post(&env.e, &run, &g, "@Agent-X again");
    let work = async { next(&env.e, &run).await };
    let cancel = async {
        while stub.log.chat_calls() < 2 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        env.e.request_cancel();
    };
    tokio::join!(work, cancel);
    let (status, r) = last();
    assert!(status == "CANCELLED" && r["sent"][0]["result"].is_null() && r["sent"].as_array().unwrap().len() == 1, "{r}");
}

// ───────────── the order they speak in ─────────────

async fn openers(on: bool, rounds: usize) -> Vec<String> {
    let (env, run, g, _stub) = chat(vec![say("Yes.")], |s| {
        s.shuffle_order = on;
        s.open_chat = false;
    })
    .await;
    let mut first = vec![];
    for i in 0..rounds {
        post(&env.e, &run, &g, &format!("message {i}"));
        let order: Vec<String> = drain(&env.e, &run).await.into_iter().map(|r| r.agent_id).collect();
        assert_eq!(order.iter().collect::<BTreeSet<_>>().len(), 3, "everyone exactly once: {order:?}");
        assert_eq!(order.len(), 3);
        first.push(order.join(" "));
    }
    first
}

#[tokio::test]
async fn the_order_changes_from_message_to_message_unless_switched_off() {
    let on = openers(true, 24).await;
    let starts: BTreeSet<&str> = on.iter().map(|o| &o[..7]).collect();
    assert_eq!(starts.len(), 3, "everyone opens sometimes: {on:?}");
    assert!(on.iter().collect::<BTreeSet<_>>().len() >= 5, "not only rotated, so the same one doesn't always follow the same one: {on:?}");
    // From the very first messages on, when the turn counts still differ.
    assert!(on[..6].iter().collect::<BTreeSet<_>>().len() > 1, "{on:?}");
    assert_eq!(on, openers(true, 24).await, "the same run gives the same order");
    let off = openers(false, 4).await;
    assert!(off.iter().all(|o| o == "agent_x agent_y agent_z"), "{off:?}");
}

#[tokio::test]
async fn having_spoken_more_often_does_not_mean_going_last() {
    let (env, run, g, _stub) = chat(vec![say("Yes.")], |s| s.open_chat = false).await;
    for _ in 0..9 {
        post(&env.e, &run, &g, "@Agent-X just you");
        drain(&env.e, &run).await;
    }
    let mut first = vec![];
    for _ in 0..8 {
        post(&env.e, &run, &g, "everyone");
        first.push(drain(&env.e, &run).await[0].agent_id.clone());
    }
    assert!(first.contains(&"agent_x".to_string()), "{first:?}");
}

// ───────────── answering without seeing each other ─────────────

#[tokio::test]
async fn blind_answers_are_unseen_until_everyone_has_answered() {
    let (env, run, g, stub) = chat(vec![say("answer-one"), say("answer-two"), say("answer-three"), say("a reaction"), NOTHING.into()], blind).await;
    post(&env.e, &run, &g, "what do you think?");
    let mut drafts: Vec<DraftUpdate> = vec![];
    for i in 1..=2 {
        env.e.process_next(&run, &mut |d| drafts.push(d)).await.unwrap().unwrap();
        let v = view(&env.e, &run, &g);
        assert!(v.len() == i && v.iter().all(|m| m.2 && m.1.is_empty()), "shown too early: {v:?}");
    }
    assert!(drafts.iter().all(|d| d.held && d.text.is_empty()) && drafts.len() > 2, "nor while it is being written");
    // Not in the preview of another agent's prompt, nor when it is asked privately meanwhile.
    let (first, last) = { let s = said(&env.e, &run, &g); (s[0].0.clone(), ["agent_x", "agent_y", "agent_z"].iter().find(|a| s.iter().all(|m| m.0 != **a)).unwrap().to_string()) };
    let prompt = |who: &str| env.e.read(|c| context::preview(c, &run, who, &g, false)).unwrap().messages[1].content.clone();
    assert!(!prompt(&last).contains("answer-") && prompt(&first).contains("answer-one") && !prompt(&first).contains("answer-two"), "an agent sees only its own");
    assert_eq!(queued(&env.e, &run), 1, "nobody reacts yet");
    next(&env.e, &run).await;
    assert_eq!(view(&env.e, &run, &g).iter().map(|m| (m.1.as_str(), m.2)).collect::<Vec<_>>(), [("answer-one", false), ("answer-two", false), ("answer-three", false)]);

    let asked = |i: usize| stub.log.chats()[i]["messages"].to_string();
    for i in 0..3 {
        assert!(!asked(i).contains("answer-"), "request {i} gave away an answer");
        assert!(asked(i).contains("nobody sees the others' answers"));
    }
    for t in ["answer-one", "answer-two", "answer-three"] {
        assert!(receipt(&env.e, &run, t).receipt.unwrap().saw.blind);
    }
    // Then they react, with everything in view.
    next(&env.e, &run).await;
    let r = asked(3);
    assert!(r.contains("answer-one") && r.contains("answer-two") && r.contains("answer-three") && !r.contains("nobody sees the others'"));
    assert!(!receipt(&env.e, &run, "a reaction").receipt.unwrap().saw.blind);
    let reactions = drain(&env.e, &run).await;
    assert!(!reactions.is_empty(), "the conversation goes on as usual");
}

#[tokio::test]
async fn without_the_switch_the_second_agent_sees_the_first_answer() {
    let (env, run, g, stub) = chat(vec![say("answer-one"), say("answer-two"), NOTHING.into()], |_| {}).await;
    post(&env.e, &run, &g, "what do you think?");
    next(&env.e, &run).await;
    assert!(!view(&env.e, &run, &g)[0].2);
    next(&env.e, &run).await;
    assert!(stub.log.chats()[1]["messages"].to_string().contains("answer-one"));
}

#[tokio::test]
async fn it_makes_no_difference_how_many_answer_at_once() {
    let (env, run, g, stub) = chat(vec![say("answer-one"), say("answer-two"), say("answer-three"), NOTHING.into()], |s| {
        blind(s);
        s.open_chat = false;
    })
    .await;
    env.e.update_settings(|s| s.provider.parallel_replies = 3).unwrap();
    post(&env.e, &run, &g, "what do you think?");
    let (mut a, mut b, mut c) = (|_: DraftUpdate| {}, |_: DraftUpdate| {}, |_: DraftUpdate| {});
    let (x, y, z) = tokio::join!(env.e.process_model(0, &run, &mut a), env.e.process_model(1, &run, &mut b), env.e.process_model(2, &run, &mut c));
    assert!(x.unwrap().is_some() && y.unwrap().is_some() && z.unwrap().is_some());
    let bodies = stub.log.chats();
    assert!(bodies.iter().all(|b| !b["messages"].to_string().contains("answer-")));
    assert!(view(&env.e, &run, &g).iter().all(|m| !m.2));
    assert_eq!(queued(&env.e, &run), 0);
}

#[tokio::test]
async fn what_you_add_meanwhile_reaches_those_still_writing_but_other_answers_do_not() {
    let (env, run, g, stub) = chat(vec![say("answer-one"), say("answer-two"), NOTHING.into()], blind).await;
    post(&env.e, &run, &g, "is the sign blue?");
    next(&env.e, &run).await;
    let first = said(&env.e, &run, &g)[0].0.clone();
    post(&env.e, &run, &g, "correction: the sign is amber");
    assert!(view(&env.e, &run, &g)[0].2, "still one round");
    while env.e.read(|c| rounds::open_since(c, &run, &g)).unwrap().is_some() {
        next(&env.e, &run).await;
    }
    assert!(view(&env.e, &run, &g).iter().all(|m| !m.2));
    let sys = |b: &serde_json::Value| b["messages"].to_string();
    let chats = stub.log.chats();
    assert_eq!(chats.len(), 4, "the first one answers the correction too");
    assert!(chats[1..].iter().all(|b| sys(b).contains("correction: the sign is amber")));
    assert_eq!(chats.iter().filter(|b| sys(b).contains("answer-one")).count(), 1, "only {first} sees its own answer");
}

#[tokio::test]
async fn naming_someone_waits_until_the_answers_are_shown() {
    let (env, run, g, _stub) = chat(vec![say("one"), say("two"), say("three"), NOTHING.into()], |s| {
        blind(s);
        s.open_chat = false;
        s.shuffle_order = false;
    })
    .await;
    // The first answer names the second agent, which has already answered when the round ends.
    env.e.tx(|c| Ok(c.execute("UPDATE rooms SET rule_revision=rule_revision WHERE run_id=?1", [&run])?)).unwrap();
    post(&env.e, &run, &g, "hello");
    next(&env.e, &run).await;
    env.e.tx(|c| Ok(c.execute("UPDATE messages SET text='@Agent-Y what about you?' WHERE run_id=?1 AND text='one'", [&run])?)).unwrap();
    next(&env.e, &run).await;
    assert_eq!(queued(&env.e, &run), 1, "only the third agent's answer is still to come");
    next(&env.e, &run).await;
    let who: Vec<String> = env.e.read(|c| Ok(c.prepare("SELECT agent_id FROM jobs WHERE run_id=?1 AND status='QUEUED'")?.query_map([&run], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)).unwrap();
    assert_eq!(who, ["agent_y"]);
}

#[tokio::test]
async fn a_question_to_one_agent_is_not_a_round_and_private_ones_give_nothing_away() {
    let (env, run, g, stub) = chat(vec![say("alone"), NOTHING.into()], blind).await;
    post(&env.e, &run, &g, "@Agent-X just you");
    next(&env.e, &run).await;
    assert!(!view(&env.e, &run, &g)[0].2);
    assert!(!receipt(&env.e, &run, "alone").receipt.unwrap().saw.blind, "there are no other answers to withhold");
    drain(&env.e, &run).await;

    let (env, run, g, stub2) = chat(vec![say("answer-one"), say("private reply"), NOTHING.into()], |s| {
        blind(s);
        s.shuffle_order = false;
    })
    .await;
    post(&env.e, &run, &g, "everyone?");
    next(&env.e, &run).await;
    env.e.post_human(&run, &g, "what did X say?", AudienceScope::Direct, vec!["agent_z".into()], vec![]).unwrap();
    next(&env.e, &run).await;
    let last = stub2.log.chats().pop().unwrap()["messages"].to_string();
    assert!(last.contains("what did X say?") && !last.contains("answer-one"), "{last}");
    assert!(view(&env.e, &run, &g).iter().any(|m| m.1 == "private reply" && !m.2), "your private answer isn't held back");
    drop(stub);
}

#[tokio::test]
async fn a_round_ends_when_turns_are_cancelled_fail_or_wait_too_long() {
    for how in ["cancel", "fail", "late", "suspend"] {
        let (env, run, g, stub) = chat(vec![say("answer-one"), say("later"), NOTHING.into()], blind).await;
        post(&env.e, &run, &g, "everyone?");
        next(&env.e, &run).await;
        match how {
            "cancel" => drop(env.e.tx(|c| scheduler::cancel_queued(c, &run, "CANCELLED_BY_OPERATOR")).unwrap()),
            "fail" => stub.log.fail_next.store(9, SeqCst),
            "late" => drop(env.e.tx(|c| Ok(c.execute("UPDATE jobs SET deadline_wall_ms=1 WHERE run_id=?1 AND status='QUEUED'", [&run])?)).unwrap()),
            _ => {
                for a in ["agent_x", "agent_y", "agent_z"] {
                    if said(&env.e, &run, &g)[0].0 != a {
                        env.e.tx(|c| roomlab_core::agent::set_status(c, &run, a, AgentStatus::Dormant, "test")).unwrap();
                    }
                }
            }
        }
        drain(&env.e, &run).await;
        drain(&env.e, &run).await;
        assert_eq!(view(&env.e, &run, &g).first().map(|m| (m.1.as_str(), m.2)), Some(("answer-one", false)), "{how}");
        assert_eq!(said(&env.e, &run, &g).len(), 1, "{how}: nobody carries on by themselves");
    }
}

#[tokio::test]
async fn trying_again_after_a_failure_is_blind_only_while_nothing_was_shown() {
    let (env, run, g, stub) = chat(vec![say("answer-one"), say("answer-two"), say("answer-three"), NOTHING.into()], blind).await;
    stub.log.fail_next.store(2, SeqCst);
    post(&env.e, &run, &g, "everyone?");
    drain(&env.e, &run).await;
    assert_eq!(said(&env.e, &run, &g), vec![]);
    assert_eq!(env.e.retry_lost(&run).unwrap(), 3);
    next(&env.e, &run).await;
    assert!(view(&env.e, &run, &g)[0].2, "blind as before");
    next(&env.e, &run).await;
    stub.log.fail_next.store(1, SeqCst);
    next(&env.e, &run).await;
    assert!(view(&env.e, &run, &g).iter().all(|m| !m.2), "the third failed, so the two are shown");
    assert_eq!(env.e.retry_lost(&run).unwrap(), 1);
    assert!(view(&env.e, &run, &g).iter().all(|m| !m.2), "and don't disappear again");
    next(&env.e, &run).await;
    assert!(stub.log.chats().pop().unwrap()["messages"].to_string().contains("answer-one"));
    assert!(!receipt(&env.e, &run, "answer-three").receipt.unwrap().saw.blind, "the receipt tells the truth about it");
}

#[tokio::test]
async fn a_tool_used_in_a_blind_turn_keeps_the_round_open() {
    let (env, run, g, _stub) = chat(vec![say("b"), say("c"), r#"{"action":"TOOL","args":{"tool":"CALCULATE","expression":"2+2"}}"#.into(), say("It is 4."), NOTHING.into()], blind).await;
    post(&env.e, &run, &g, "what is 2+2?");
    for _ in 0..3 {
        next(&env.e, &run).await;
    }
    let shown = view(&env.e, &run, &g);
    let open = env.e.read(|c| rounds::open_since(c, &run, &g)).unwrap();
    assert!(open.is_some() && shown.len() == 2 && shown.iter().all(|m| m.2), "the third is still working on it: {shown:?}");
    drain(&env.e, &run).await;
    assert!(view(&env.e, &run, &g).iter().any(|m| m.1 == "It is 4." && !m.2));
}

// ───────────── echoes ─────────────

const LONG: &str = "Honor is not a wall that keeps the storm out, it is the keel that keeps the ship pointed at something while the storm does whatever storms do.";

async fn echo(second: &[String], set: impl Fn(&mut RoomSettings)) -> (TestEnv, String, String, Stub) {
    let mut r = vec![say(LONG)];
    r.extend(second.iter().cloned());
    r.push(NOTHING.into());
    let (env, run, g, stub) = chat(r, |s| {
        s.shuffle_order = false;
        set(s);
    })
    .await;
    post(&env.e, &run, &g, "what is honor?");
    next(&env.e, &run).await;
    next(&env.e, &run).await;
    (env, run, g, stub)
}

#[tokio::test]
async fn a_copied_passage_is_written_once_more() {
    let (env, run, g, stub) = echo(&[say(&format!("Perfect! {LONG} Exactly.")), say("I'd call it a promise you keep when nobody checks.")], |_| {}).await;
    assert_eq!(said(&env.e, &run, &g)[1].1, "I'd call it a promise you keep when nobody checks.");
    let r = receipt(&env.e, &run, "I'd call it a promise you keep when nobody checks.").receipt.unwrap();
    let c = r.copied.unwrap();
    assert_eq!((c.author_id.as_str(), c.message_id, c.words, c.outcome.as_str()), ("agent_x", message_id(&env.e, &run, LONG), 28, "REWRITTEN"));
    assert_eq!(r.sent.len(), 2);
    let asked = stub.log.chats()[2]["messages"].to_string();
    assert!(asked.contains("repeats 28 words in a row from Agent-X"), "{asked}");
    let md = std::fs::read_to_string(env.e.export_room_log(&run, &g).unwrap()).unwrap();
    assert!(md.contains("first copied 28 words from #"));
}

#[tokio::test]
async fn a_rewrite_that_is_no_better_is_posted_and_marked() {
    let copy = format!("Perfect! {LONG}");
    for (again, posted, outcome) in [(say(&format!("So true! {LONG}")), format!("So true! {LONG}"), "STILL_COPIED"), ("{broken".to_string(), copy.clone(), "KEPT")] {
        let (env, run, g, stub) = echo(&[say(&copy), again], |_| {}).await;
        assert_eq!(said(&env.e, &run, &g)[1].1, posted);
        assert_eq!(receipt(&env.e, &run, &posted).receipt.unwrap().copied.unwrap().outcome, outcome);
        assert_eq!(stub.log.chat_calls(), 3, "never more than one rewrite");
    }
    let (env, run, g, _stub) = echo(&[say(&copy), NOTHING.into()], |_| {}).await;
    assert_eq!(said(&env.e, &run, &g).len(), 1, "nothing to add is fine");
}

#[tokio::test]
async fn quoting_agreeing_briefly_and_repeating_you_are_not_copying() {
    let (env, run, g, stub) = echo(&[say(&format!("Agent-X said “{LONG}” and I don't buy it."))], |_| {}).await;
    assert_eq!((said(&env.e, &run, &g).len(), stub.log.chat_calls()), (2, 2));
    let (env, run, g, stub) = echo(&[say(&format!("Perfect! {LONG}"))], |s| s.copy_check = false).await;
    assert_eq!((said(&env.e, &run, &g).len(), stub.log.chat_calls()), (2, 2), "switched off");
    let (env, run, g, stub) = chat(vec![say(LONG), say(LONG), NOTHING.into()], |_| {}).await;
    post(&env.e, &run, &g, &format!("read this out, both of you: {LONG}"));
    next(&env.e, &run).await;
    next(&env.e, &run).await;
    assert_eq!((said(&env.e, &run, &g).len(), stub.log.chat_calls()), (2, 2));
}

// ───────────── small things ─────────────

#[tokio::test]
async fn changing_one_setting_leaves_the_others_alone() {
    let (env, run, g, _stub) = chat(vec![NOTHING.into()], blind).await;
    let set = |v: serde_json::Value| env.e.tx(|c| room::change_room_settings(c, &run, &g, v.as_object().unwrap()));
    set(serde_json::json!({"open_chat": false})).unwrap();
    let (before, after) = set(serde_json::json!({"shuffle_order": false})).unwrap();
    assert!(before.shuffle_order && !after.shuffle_order && !after.open_chat && after.blind_first && after.copy_check);
    assert!(set(serde_json::json!({"shufle_order": true})).is_err() && set(serde_json::json!({"copy_check": "maybe"})).is_err());
    assert_eq!(serde_json::to_value(env.e.read(|c| room::room_settings(c, &run, &g)).unwrap()).unwrap(), serde_json::to_value(after).unwrap());
}

#[tokio::test]
async fn an_escaped_paragraph_break_becomes_a_real_one() {
    let (env, run, g, _stub) = chat(vec![say("First.\\n\\nSecond."), say(r"In code: `a\n\nb` stays."), NOTHING.into()], |_| {}).await;
    post(&env.e, &run, &g, "hello");
    next(&env.e, &run).await;
    next(&env.e, &run).await;
    let s = said(&env.e, &run, &g);
    assert_eq!((s[0].1.as_str(), s[1].1.as_str()), ("First.\n\nSecond.", r"In code: `a\n\nb` stays."));
}

#[tokio::test]
async fn a_label_nobody_knows_does_not_cost_the_reply() {
    for extra in [r#""confidence":"""#, r#""confidence":"PRETTY SURE""#, r#""confidence":0.9"#, r#""confidence":null"#, r#""reaction_lane":7"#, r#""reaction_lane":{"mood":"happy"}"#, r#""reaction_lane":[1,2]"#] {
        let (env, run, g, stub) = chat(vec![format!(r#"{{"action":"SPEAK","message_text":"Still said.",{extra}}}"#), NOTHING.into()], |_| {}).await;
        post(&env.e, &run, &g, "@Agent-X hello");
        next(&env.e, &run).await;
        assert_eq!((said(&env.e, &run, &g).len(), stub.log.chat_calls()), (1, 1), "{extra}");
        let label: Option<String> = env.e.read(|c| Ok(c.query_row("SELECT confidence FROM messages WHERE run_id=?1 AND text='Still said.'", [&run], |r| r.get(0))?)).unwrap();
        assert_eq!(label, None, "{extra}");
    }
}

#[tokio::test]
async fn agents_are_not_offered_certainty_as_the_first_choice() {
    let (env, run, g, _stub) = chat(vec![NOTHING.into()], |_| {}).await;
    let p = env.e.read(|c| context::preview(c, &run, "agent_x", &g, false)).unwrap();
    assert!(!p.messages[0].content.contains("COMMIT") && p.messages[0].content.contains("HELD_OPEN"));
}
