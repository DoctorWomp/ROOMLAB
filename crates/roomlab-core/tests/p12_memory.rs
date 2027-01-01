//! beta.9: looking up old messages, notes, open questions, and the fact check. The model server is a
//! stub: these tests are about what may be used where, and that nothing is stored that nobody said.
mod common;

use std::sync::atomic::Ordering::SeqCst;

use common::*;
use roomlab_core::audience::Audience;
use roomlab_core::contracts::*;
use roomlab_core::ids::now_ms;
use roomlab_core::memory::{self, Change, Memory};
use roomlab_core::room::{self, RoomSettings};
use roomlab_core::{context, scheduler, Engine, ViewRole, HUMAN_ID};
use serde_json::json;

const QUIET: &str = r#"{"action":"NO_OP"}"#;

fn say(text: &str) -> String {
    json!({"action": "SPEAK", "message_text": text}).to_string()
}

fn set(e: &Engine, run: &str, room: &str, changes: serde_json::Value) {
    e.tx(|c| room::change_room_settings(c, run, room, changes.as_object().unwrap())).unwrap();
}

/// Ada and Bo in the commons, connected to a stub.
async fn pair(replies: Vec<String>) -> (TestEnv, String, String, Stub) {
    let env = engine();
    let stub = start_stub(replies, 0).await;
    let (run, g) = sandbox(&env);
    env.e.tx(|c| ["lumen", "moth", "sable"].iter().try_for_each(|a| room::remove_member(c, &run, &g, a))).unwrap();
    add_model_agent(&env.e, &run, &g, "ada", "Ada");
    add_model_agent(&env.e, &run, &g, "bo", "Bo");
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    (env, run, g, stub)
}

/// Said without anyone getting a turn for it.
fn put(e: &Engine, run: &str, g: &str, who: &str, text: &str, to: Option<&str>) -> MessageRecord {
    e.tx(|c| {
        roomlab_core::comms::post(c, run, roomlab_core::comms::PostSpec {
            room_id: g.into(), author_id: who.into(), text: text.into(), recipients: to.iter().map(|t| t.to_string()).collect(),
            visibility: to.map(|_| AudienceScope::Direct), ..Default::default()
        })
    })
    .unwrap()
    .message
}

fn chatter(e: &Engine, run: &str, g: &str, n: usize) {
    for i in 0..n {
        put(e, run, g, HUMAN_ID, &format!("The kettle takes a while, part {i}."), None);
    }
}

fn tell(e: &Engine, run: &str, g: &str, text: &str, to: Option<&str>) -> MessageRecord {
    let scope = if to.is_some() { AudienceScope::Direct } else { AudienceScope::RoomMembers };
    e.post_human(run, g, text, scope, to.iter().map(|t| t.to_string()).collect(), vec![]).unwrap().record
}

fn cancel_turns(e: &Engine, run: &str) {
    e.tx(|c| scheduler::cancel_queued(c, run, "test")).unwrap();
}

/// What `agent` would be sent for its next waiting turn.
fn prompt(e: &Engine, run: &str, agent: &str) -> context::CompiledPrompt {
    e.read(|c| {
        let j = scheduler_job(c, run, agent);
        context::build(c, run, agent, &j.room_id.clone(), Some(&j))
    })
    .unwrap()
}

fn scheduler_job(c: &rusqlite::Connection, run: &str, agent: &str) -> scheduler::Job {
    let mut st = c.prepare("SELECT * FROM jobs WHERE run_id=?1 AND agent_id=?2 AND status='QUEUED' ORDER BY enqueued_seq DESC LIMIT 1").unwrap();
    st.query_row([run, agent], |r| {
        Ok(scheduler::Job {
            job_id: r.get("job_id")?, run_id: run.into(), agent_id: agent.into(), room_id: r.get("room_id")?, trigger_event_id: r.get("trigger_event_id")?, trigger_message_id: r.get("trigger_message_id")?,
            observation_cursor: 0, revision: 1, priority: r.get("priority")?, token_ceiling: 200, chain_depth: 1, reason: r.get("reason")?, private_with: r.get("private_with")?, merged: vec![],
            enqueued_seq: r.get("enqueued_seq")?, enqueued_wall_ms: 0, deadline_wall_ms: 0, blind_since: r.get("blind_since")?,
        })
    })
    .unwrap()
}

fn section(p: &context::CompiledPrompt, label: &str) -> String {
    p.segments.iter().find(|s| s.label.starts_with(label)).map(|s| s.text.clone()).unwrap_or_default()
}

fn whole(p: &context::CompiledPrompt) -> String {
    p.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n")
}

fn notes(e: &Engine, run: &str, agent: &str) -> Vec<Memory> {
    e.memories(run, agent).unwrap()
}

fn texts(e: &Engine, run: &str, agent: &str, status: &str) -> Vec<String> {
    notes(e, run, agent).into_iter().filter(|m| m.status == status).map(|m| m.text).collect()
}

// ───────────────────────────── Looking up old messages ─────────────────────────────

#[tokio::test]
async fn an_old_message_comes_back_when_it_matters() {
    let (env, run, g, _stub) = pair(vec![QUIET.into()]).await;
    let e = &env.e;
    let old = put(e, &run, &g, HUMAN_ID, "My locker number at the gym is 4417.", None);
    chatter(e, &run, &g, 45);
    tell(e, &run, &g, "@Ada which locker is mine?", None);
    let p = prompt(e, &run, "ada");
    assert!(!section(&p, "RECENT").contains("4417"));
    assert!(section(&p, "EARLIER").contains("4417") && !section(&p, "EARLIER").contains("kettle"), "{}", section(&p, "EARLIER"));
    assert_eq!(p.saw.recalled, [old.message_id.clone()]);
    set(e, &run, &g, json!({"recall": false}));
    assert_eq!(section(&prompt(e, &run, "ada"), "EARLIER"), "");
    set(e, &run, &g, json!({"recall": true}));
    // What is still in view isn't given twice, and small talk brings nothing up.
    tell(e, &run, &g, "@Ada how long does the kettle take?", None);
    let p = prompt(e, &run, "ada");
    assert!(p.saw.recalled.iter().all(|id| !p.saw.messages.contains(id)));
    put(e, &run, &g, HUMAN_ID, "Ada Lovelace wrote the first program.", None);
    chatter(e, &run, &g, 31);
    tell(e, &run, &g, "@Ada hello there, how are you?", None);
    assert!(prompt(e, &run, "ada").saw.recalled.is_empty(), "who is asked isn't what is asked");
}

#[tokio::test]
async fn what_was_said_in_private_is_never_looked_up_for_the_room() {
    let (env, run, g, _stub) = pair(vec![QUIET.into()]).await;
    let e = &env.e;
    put(e, &run, &g, HUMAN_ID, "The surprise party for Bo is on Tidewell at the lighthouse.", Some("ada"));
    put(e, &run, &g, "bo", "My own surprise: I have a lighthouse key.", Some("ada"));
    chatter(e, &run, &g, 45);
    tell(e, &run, &g, "@Ada @Bo anything about a lighthouse surprise?", None);
    for a in ["ada", "bo"] {
        assert!(!whole(&prompt(e, &run, a)).contains("Tidewell") && !whole(&prompt(e, &run, a)).contains("key"), "{a}");
    }
    // Asked in private by the person who said it, it may be used.
    tell(e, &run, &g, "Where was the surprise party again, the lighthouse?", Some("ada"));
    assert!(section(&prompt(e, &run, "ada"), "EARLIER").contains("Tidewell"));
    // Answering Bo in private: not what the person told Ada.
    cancel_turns(e, &run);
    e.tx(|c| {
        let p = roomlab_core::comms::post(c, &run, roomlab_core::comms::PostSpec { room_id: g.clone(), author_id: "bo".into(), text: "Is there a surprise party at the lighthouse?".into(), visibility: Some(AudienceScope::Direct), recipients: vec!["ada".into()], ..Default::default() })?;
        scheduler::on_message(c, &run, &p)
    }).unwrap();
    let p = prompt(e, &run, "ada");
    assert_eq!(p.audience, "PRIVATE:bo");
    assert!(!whole(&p).contains("Tidewell"));
}

#[tokio::test]
async fn another_rooms_messages_need_the_switch_and_everyone_present() {
    let (env, run, g, _stub) = pair(vec![QUIET.into()]).await;
    let e = &env.e;
    let other = e.create_room_from_template(&run, RoomKind::Commons, "other").unwrap();
    for a in ["ada", "bo"] {
        e.tx(|c| room::add_member(c, &run, &other, a, "member", "ROOM")).unwrap();
    }
    e.tx(|c| room::members(c, &run, &other)?.iter().filter(|m| !["ada", "bo", HUMAN_ID].contains(&m.agent_id.as_str())).try_for_each(|m| room::remove_member(c, &run, &other, &m.agent_id))).unwrap();
    put(e, &run, &other, HUMAN_ID, "The marmalade recipe needs three lemons.", None);
    e.tx(|c| memory::write(c, &run, "ada", &other, "Likes marmalade", false)).unwrap();
    let ask = || { tell(e, &run, &g, "@Ada what goes in the marmalade?", None); whole(&prompt(e, &run, "ada")) };
    assert!(!ask().contains("lemons"), "off by default");
    set(e, &run, &g, json!({"memory_everywhere": true}));
    assert!(ask().contains("lemons"));
    // A third agent who wasn't there would learn it from the answer.
    add_model_agent(e, &run, &g, "cy", "Cy");
    let p = ask();
    assert!(!p.contains("lemons") && !p.contains("Likes marmalade"));
    // Told in private, the person may hear it: they were there.
    tell(e, &run, &g, "What goes in the marmalade?", Some("ada"));
    assert!(whole(&prompt(e, &run, "ada")).contains("lemons"));
    // A deleted room is out of reach.
    e.delete_room(&run, &other).unwrap();
    assert!(!whole(&prompt(e, &run, "ada")).contains("lemons"));
}

#[tokio::test]
async fn answers_that_are_withheld_arent_looked_up_either() {
    let (env, run, g, stub) = pair(vec![say("The zeppelin museum, obviously.")]).await;
    let e = &env.e;
    set(e, &run, &g, json!({"blind_first": true, "shuffle_order": false}));
    tell(e, &run, &g, "@Ada @Bo which zeppelin museum is best?", None);
    let mut sink = |_: roomlab_core::runner::DraftUpdate| {};
    e.process_next(&run, &mut sink).await.unwrap();
    e.process_next(&run, &mut sink).await.unwrap();
    let second = stub.log.chats()[1].to_string();
    assert!(second.contains("zeppelin museum is best") && !second.contains("obviously"), "{second}");
}

// ───────────────────────────── Notes ─────────────────────────────

#[tokio::test]
async fn remember_that_is_saved_by_roomlab_itself() {
    let (env, run, g, _stub) = pair(vec![QUIET.into()]).await;
    let e = &env.e;
    tell(e, &run, &g, "Remember that my sister is called Ana.", None);
    tell(e, &run, &g, "@Bo remember: the code is 4417", None);
    tell(e, &run, &g, "Please remember that I'm planning Bo's party.", Some("ada"));
    assert_eq!(texts(e, &run, "ada", "KEPT"), ["my sister is called Ana.", "I'm planning Bo's party."]);
    assert_eq!(texts(e, &run, "bo", "KEPT"), ["my sister is called Ana.", "the code is 4417"]);
    let secret = notes(e, &run, "ada").pop().unwrap();
    assert!(secret.private);
    tell(e, &run, &g, "@Ada what do you know?", None);
    let card = section(&prompt(e, &run, "ada"), "MEMORY");
    assert!(card.contains("Human said (just now): my sister is called Ana.") && !card.contains("party"), "{card}");
    // Only the person can release it, and take it back.
    e.change_memory(&run, &secret.id, &Change { private: Some(false), ..Default::default() }).unwrap();
    assert!(section(&prompt(e, &run, "ada"), "MEMORY").contains("party"));
    let since = e.read(|c| roomlab_core::events::current_seq(c, &run)).unwrap();
    e.change_memory(&run, &secret.id, &Change { private: Some(true), ..Default::default() }).unwrap();
    assert!(e.read(|c| roomlab_core::actions::outdated(c, &run, &g, since)).unwrap(), "a reply being written is taken again");
    assert!(!section(&prompt(e, &run, "ada"), "MEMORY").contains("party"));
    tell(e, &run, &g, "And here?", Some("ada"));
    assert!(section(&prompt(e, &run, "ada"), "MEMORY").contains("in private): I'm planning"));
    set(e, &run, &g, json!({"memory_card": false}));
    assert_eq!(section(&prompt(e, &run, "ada"), "MEMORY"), "");
    tell(e, &run, &g, "Remember that nothing is written now.", None);
    assert_eq!(notes(e, &run, "ada").len(), 2);
}

#[tokio::test]
async fn an_agent_that_says_it_saved_something_is_made_honest() {
    let (env, run, g, _stub) = pair(vec![say("Got it, I'll remember that!"), say("Noted. Anything else?")]).await;
    let e = &env.e;
    tell(e, &run, &g, "@Ada my train leaves at 6:42 from platform nine.", None);
    drain(e, &run).await;
    let n = notes(e, &run, "ada");
    let kept: Vec<_> = n.iter().filter(|m| m.kind == "NOTE").collect();
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].text.as_str(), kept[0].author_id.as_str(), kept[0].made_by.as_str()), ("my train leaves at 6:42 from platform nine.", HUMAN_ID, "ASKED"));
    tell(e, &run, &g, "@Ada do you know when it leaves?", None);
    drain(e, &run).await;
    assert_eq!(notes(e, &run, "ada").iter().filter(|m| m.kind == "NOTE").count(), 1, "a question holds nothing to save");
}

fn later(e: &Engine, run: &str, ms: i64) -> i64 {
    // Quiet is counted from the last turn.
    e.tx(|c| Ok(c.execute("UPDATE jobs SET enqueued_wall_ms=?2, finished_wall_ms=?2 WHERE run_id=?1", rusqlite::params![run, now_ms()])?)).unwrap();
    now_ms() + ms
}

const PICKS: &str = r#"Here you go: {"keep":[
  {"line":1,"note":"Human's sister Ana lives in Porto."},
  {"line":"[2]","note":"Human's gym locker is 4471."},
  {"line":3,"note":"Human likes olives."},
  {"line":9999,"note":"Human is a pilot."},
  {"line":4,"note":"Human owns a submarine."}]}"#;

#[tokio::test]
async fn a_review_keeps_only_what_was_really_said() {
    let (env, run, g, stub) = pair(vec![PICKS.into()]).await;
    let e = &env.e;
    for t in ["My sister Ana lives in Porto.", "My gym locker is 4417, by the pool.", "I don't like olives.", "What time is it?"] {
        put(e, &run, &g, HUMAN_ID, t, None);
    }
    put(e, &run, &g, HUMAN_ID, "SECRET: the party is on Tidewell.", Some("ada"));
    put(e, &run, &g, "bo", "SECRET: I broke the vase.", Some("ada"));
    tell(e, &run, &g, "@Ada @Bo hm", None);
    cancel_turns(e, &run);
    let epoch = 0;
    assert!(e.review_memory(&run, later(e, &run, 5_000), epoch).await.unwrap().is_none(), "not quiet long enough");
    assert!(e.review_memory(&run, later(e, &run, 60_000), epoch).await.unwrap().is_none(), "too little to bother yet");
    assert_eq!(stub.log.chat_calls(), 0);
    chatter(e, &run, &g, 4);
    let r = e.review_memory(&run, later(e, &run, 60_000), epoch).await.unwrap().unwrap();
    assert_eq!((r.agent_id.as_str(), r.outcome.as_str()), ("ada", "REMEMBERED"));
    let sent = stub.log.chats()[0].to_string();
    assert!(sent.contains("Porto") && !sent.contains("SECRET"), "private messages are reviewed apart");
    assert!(sent.contains("\"reasoning_effort\":\"none\""));
    assert_eq!(texts(e, &run, "ada", "KEPT"), ["Human's sister Ana lives in Porto.", "My gym locker is 4417, by the pool.", "I don't like olives."]);
    // Its private messages come next, and what is picked from them stays private.
    let mut seen = 0;
    while e.review_memory(&run, later(e, &run, 60_000), epoch).await.unwrap().is_some() {
        seen += 1;
        assert!(seen < 9);
    }
    let all: Vec<String> = stub.log.chats().iter().map(|c| c.to_string()).collect();
    assert!(all.iter().any(|c| c.contains("party is on Tidewell") && !c.contains("vase") && !c.contains("Porto") || c.contains("party")) || all.iter().all(|c| !c.contains("vase")));
    assert!(all.iter().all(|c| !c.contains("vase")), "what agents tell each other isn't written down");
    let n = stub.log.chat_calls();
    assert!(e.review_memory(&run, later(e, &run, 60_000), epoch).await.unwrap().is_none());
    assert_eq!(stub.log.chat_calls(), n, "nothing new, nothing to ask");
    // It cost tokens, but nobody's turn.
    assert_eq!(count(e, "SELECT used_turns FROM experiment_runs WHERE id=?1", &run), 0);
    assert!(count(e, "SELECT used_output_tokens FROM experiment_runs WHERE id=?1", &run) > 0);
}

/// The agents can talk for so long that a whole page of messages has nothing from the person. The notebook
/// stopped there for good.
#[tokio::test]
async fn a_long_talk_among_the_agents_doesnt_stop_the_notebook() {
    let (env, run, g, stub) = pair(vec![r#"{"keep":[]}"#.into()]).await;
    let e = &env.e;
    e.tx(|c| room::remove_member(c, &run, &g, "bo")).unwrap();
    tell(e, &run, &g, "@Ada hello", None);
    cancel_turns(e, &run);
    assert!(e.review_memory(&run, later(e, &run, 6 * 60_000), 0).await.unwrap().is_some());
    for i in 0..70 {
        put(e, &run, &g, "ada", &format!("The river bends again, part {i}."), None);
    }
    put(e, &run, &g, HUMAN_ID, "My sister Ana lives in Porto.", None);
    let mut n = 0;
    while e.review_memory(&run, later(e, &run, 6 * 60_000), 0).await.unwrap().is_some() {
        n += 1;
        assert!(n < 9);
    }
    assert_eq!(n, 3);
    assert!(stub.log.chats().last().unwrap().to_string().contains("Porto"));
    // Talk among the agents that doesn't fill a page can wait.
    put(e, &run, &g, "ada", "The river bends once more.", None);
    assert!(e.review_memory(&run, later(e, &run, 6 * 60_000), 0).await.unwrap().is_none());
}

#[tokio::test]
async fn the_persons_words_go_before_the_agents_when_space_is_short() {
    let (env, run, g, _stub) = pair(vec![QUIET.into()]).await;
    let e = &env.e;
    tell(e, &run, &g, "@Ada remember that my sister Ana lives in Porto.", None);
    cancel_turns(e, &run);
    for i in 0..40 {
        let m = put(e, &run, &g, "bo", &format!("The river bends at stone {i}."), None);
        e.tx(|c| Ok(c.execute("INSERT INTO memories(run_id, id, agent_id, room_id, kind, text, message_id, author_id, private, status, made_by, seq, created_at) VALUES (?1,?2,'ada',?3,'NOTE',?4,?2,'bo',0,'KEPT','REVIEW',?5,?6)", rusqlite::params![run, m.message_id, g, m.text, m.seq, "2026-01-01T00:00:00Z"])?)).unwrap();
    }
    tell(e, &run, &g, "@Ada remember that the key is under the pot.", None);
    cancel_turns(e, &run);
    let kept = texts(e, &run, "ada", "KEPT");
    assert!(kept.len() == 30 && kept.iter().any(|t| t.contains("Porto")) && kept.iter().any(|t| t.contains("the pot")), "{kept:?}");
    assert!(!kept.iter().any(|t| t.contains("at stone 0.")) && kept.iter().any(|t| t.contains("at stone 39.")));
}

/// An agent asked the same person the same thing three times while they were away.
#[tokio::test]
async fn one_question_to_the_person_is_enough_until_they_answer() {
    let (env, run, g, _stub) = pair(vec![QUIET.into()]).await;
    let e = &env.e;
    let open = || notes(e, &run, "ada").iter().filter(|m| m.kind == "QUESTION" && m.status == "OPEN").count();
    let says = |text: &str| {
        let mut r = roomlab_core::actions::new_request(&run, "ada", e.read(|c| roomlab_core::events::current_seq(c, &run)).unwrap(), ActionKind::Speak);
        r.message_text = Some(text.into());
        assert!(e.submit_action(&run, &r, &roomlab_core::actions::ActionContext { room_id: g.clone(), chain_depth: 1, ..Default::default() }).unwrap().accepted);
    };
    tell(e, &run, &g, "Hello.", None);
    cancel_turns(e, &run);
    says("@Human what did you think of the lighthouse story?");
    says("@Human would you rather hear about gardens today?");
    assert_eq!(open(), 1);
    says("@Bo which garden would you visit first?");
    assert_eq!(open(), 2, "asking somebody else is fine");
    tell(e, &run, &g, "Back again.", None);
    cancel_turns(e, &run);
    says("@Human how was your walk along the river?");
    assert_eq!(open(), 3, "once they have said something, another may follow");
}

#[tokio::test]
async fn a_review_never_stands_in_the_way() {
    let (env, run, g, stub) = pair(vec![PICKS.into()]).await;
    let e = &env.e;
    tell(e, &run, &g, "@Ada hello", None);
    cancel_turns(e, &run);
    chatter(e, &run, &g, 12);
    for (off, why) in [(json!({"memory_card": false}), "switched off"), (json!({"read_only": true}), "read-only")] {
        set(e, &run, &g, off.clone());
        assert!(e.review_memory(&run, later(e, &run, 60_000), 0).await.unwrap().is_none(), "{why}");
        set(e, &run, &g, json!({"memory_card": true, "read_only": false}));
    }
    assert!(e.review_memory(&run, later(e, &run, 11 * 60_000), 0).await.unwrap().is_none(), "the person has left; the model may be unloaded");
    assert_eq!(stub.log.chat_calls(), 0);
    // A turn that takes long is still a turn.
    e.tx(|c| Ok(c.execute("UPDATE jobs SET status='RUNNING' WHERE run_id=?1 AND agent_id='ada'", [&run])?)).unwrap();
    assert!(e.review_memory(&run, later(e, &run, 60_000), 0).await.unwrap().is_none(), "ada is still writing");
    e.tx(|c| Ok(c.execute("UPDATE jobs SET status='DONE' WHERE run_id=?1 AND agent_id='ada'", [&run])?)).unwrap();
    // Someone needs the model while it is being asked.
    stub.log.hold_from.store(1, SeqCst);
    let now = later(e, &run, 60_000);
    let began = std::time::Instant::now();
    let (r, _) = tokio::join!(e.review_memory(&run, now, 0), async {
        while stub.log.chat_calls() == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        tell(e, &run, &g, "@Ada quick question", None);
    });
    stub.log.hold_from.store(0, SeqCst);
    assert!(r.unwrap().is_none());
    assert!(began.elapsed().as_secs() < 2, "it gives way at once");
    assert!(notes(e, &run, "ada").is_empty(), "nothing half-done");
    cancel_turns(e, &run);
    // Switched off while the model was at it: what it picked isn't kept.
    let before = stub.log.chat_calls();
    stub.log.hold_from.store(1, SeqCst);
    let now = later(e, &run, 60_000);
    let (r, _) = tokio::join!(e.review_memory(&run, now, 0), async {
        while stub.log.chat_calls() == before {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        set(e, &run, &g, json!({"memory_card": false}));
        stub.log.hold_from.store(0, SeqCst);
    });
    assert!(r.unwrap().is_none() && notes(e, &run, "ada").is_empty());
    set(e, &run, &g, json!({"memory_card": true}));
    // Later it is done after all.
    assert!(e.review_memory(&run, later(e, &run, 60_000), 0).await.unwrap().is_some());
}

#[tokio::test]
async fn nonsense_is_skipped_but_a_dead_server_costs_nothing() {
    let (env, run, g, stub) = pair(vec!["I would remember everything!".into()]).await;
    let e = &env.e;
    tell(e, &run, &g, "@Ada hello", None);
    cancel_turns(e, &run);
    e.tx(|c| room::remove_member(c, &run, &g, "bo")).unwrap();
    chatter(e, &run, &g, 12);
    let upto = || count(e, "SELECT COALESCE(MAX(upto_seq),0) FROM memory_reviews WHERE run_id=?1", &run);
    let try_again = || async { e.tx(|c| Ok(c.execute("UPDATE memory_reviews SET not_before_ms=0", [])?)).unwrap(); e.review_memory(&run, later(e, &run, 60_000), 0).await.unwrap() };
    stub.log.fail_next.store(5, SeqCst);
    for _ in 0..5 {
        assert!(try_again().await.is_none());
    }
    let r = e.read(|c| memory::unread(c, &run, "ada", &g, false)).unwrap();
    assert_eq!(r.lines.len(), 13, "still to be read");
    let begun = upto();
    assert!(try_again().await.is_none());
    assert!(e.review_memory(&run, later(e, &run, 60_000), 0).await.unwrap().is_none(), "waits before trying again");
    try_again().await;
    try_again().await;
    assert!(upto() > begun && e.read(|c| memory::unread(c, &run, "ada", &g, false)).unwrap().lines.is_empty());
    assert!(notes(e, &run, "ada").is_empty());
}

#[tokio::test]
async fn notes_can_wait_for_a_yes_and_newer_ones_replace_older() {
    let first = r#"{"keep":[{"line":1,"note":"The meeting with Rosa is on Tuesday."}]}"#;
    let second = r#"{"keep":[{"line":1,"note":"The meeting with Rosa moved to Thursday.","replaces":1}]}"#;
    let (env, run, g, _stub) = pair(vec![first.into(), second.into(), second.into()]).await;
    let e = &env.e;
    e.tx(|c| room::remove_member(c, &run, &g, "bo")).unwrap();
    put(e, &run, &g, HUMAN_ID, "The meeting with Rosa is on Tuesday.", None);
    e.review_now(&run, &g).await.unwrap();
    set(e, &run, &g, json!({"memory_ask": true}));
    put(e, &run, &g, HUMAN_ID, "The meeting with Rosa moved to Thursday.", None);
    e.review_now(&run, &g).await.unwrap();
    assert_eq!((texts(e, &run, "ada", "KEPT").len(), texts(e, &run, "ada", "PROPOSED").len()), (1, 1));
    tell(e, &run, &g, "@Ada when do I see Rosa?", None);
    let card = section(&prompt(e, &run, "ada"), "MEMORY");
    assert!(card.contains("Tuesday") && !card.contains("Thursday"), "not before the person agrees");
    assert_eq!(e.read(|c| scheduler::runtime_status(c, &run)).unwrap().notes_waiting.iter().map(|w| (w.agent_id.as_str(), w.notes)).collect::<Vec<_>>(), [("ada", 1)]);
    let id = notes(e, &run, "ada").into_iter().find(|m| m.status == "PROPOSED").unwrap().id;
    e.change_memory(&run, &id, &Change { status: Some("KEPT".into()), ..Default::default() }).unwrap();
    assert_eq!((texts(e, &run, "ada", "KEPT"), texts(e, &run, "ada", "REPLACED")), (vec!["The meeting with Rosa moved to Thursday.".to_string()], vec!["The meeting with Rosa is on Tuesday.".to_string()]));
}

#[tokio::test]
async fn the_notebook_stays_small() {
    let (env, run, g, _stub) = pair(vec![QUIET.into()]).await;
    let e = &env.e;
    let pinned = e.write_memory(&run, "ada", &g, "pinned from the start", false).unwrap();
    e.change_memory(&run, &pinned, &Change { pinned: Some(true), ..Default::default() }).unwrap();
    for i in 0..40 {
        e.write_memory(&run, "ada", &g, &format!("note number {i} {}", "x".repeat(150)), false).unwrap();
    }
    let kept = texts(e, &run, "ada", "KEPT");
    assert!(kept.len() <= memory::CARD_ITEMS && kept.iter().map(|k| k.len()).sum::<usize>() <= memory::CARD_CHARS);
    assert!(kept[0] == "pinned from the start" && kept.last().unwrap().starts_with("note number 39"));
    assert_eq!(notes(e, &run, "ada").len(), 41, "the others are put away, not lost");
    assert!(e.write_memory(&run, "ada", &g, &"x".repeat(241), false).is_err() && e.write_memory(&run, "ada", &g, " ", false).is_err());
    assert!(e.change_memory(&run, &pinned, &Change { status: Some("OPEN".into()), ..Default::default() }).is_err());
    e.forget_memory(&run, &pinned).unwrap();
    assert_eq!(notes(e, &run, "ada").len(), 40);
    let left = notes(e, &run, "ada").pop().unwrap().id;
    e.set_view_role(None, ViewRole::Participant, false).unwrap();
    assert!(e.forget_memory(&run, &left).is_err() && e.change_memory(&run, &left, &Change { pinned: Some(true), ..Default::default() }).is_err());
    assert!(e.memories(&run, "ada").is_err() && e.write_memory(&run, "ada", &g, "x", false).is_err());
}

#[tokio::test]
async fn memories_go_with_their_room_and_into_a_fork() {
    let (env, run, g, _stub) = pair(vec![QUIET.into()]).await;
    let e = &env.e;
    let r2 = e.create_open_chat(&run, "short-lived").unwrap();
    e.write_memory(&run, "ada", &g, "stays", false).unwrap();
    e.write_memory(&run, "ada", &r2, "goes", false).unwrap();
    let fork = e.tx(|c| roomlab_core::experiments::fork_run(c, &run, "copy")).unwrap();
    assert_eq!(texts(e, &fork, "ada", "KEPT"), ["stays", "goes"]);
    e.delete_room(&run, &r2).unwrap();
    assert_eq!(texts(e, &run, "ada", "KEPT"), ["stays"]);
    e.erase_room(&run, &r2).unwrap();
    assert_eq!(count(e, "SELECT COUNT(*) FROM memories WHERE run_id=?1", &run), 1);
    // A controlled trial has to be the same every time.
    e.tx(|c| Ok(c.execute("UPDATE experiment_runs SET session_type='CONTROLLED_TRIAL' WHERE id=?1", [&run])?)).unwrap();
    tell(e, &run, &g, "@Ada remember that trials are strict.", None);
    assert_eq!(section(&prompt(e, &run, "ada"), "MEMORY"), "");
    assert_eq!(notes(e, &run, "ada").len(), 1);
}

// ───────────────────────────── Open questions ─────────────────────────────

/// X, Y and Z in an open chat.
async fn open_chat(replies: Vec<String>) -> (TestEnv, String, String, Stub) {
    let env = engine();
    let stub = start_stub(replies, 0).await;
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    let run = env.e.first_run("LOCAL_CONNECTED").unwrap();
    let g = env.e.read(|c| Ok(room::list_rooms(c, &run)?.into_iter().find(|r| r.settings.open_chat).unwrap().id)).unwrap();
    set(&env.e, &run, &g, json!({"shuffle_order": false}));
    (env, run, g, stub)
}

#[tokio::test]
async fn an_unanswered_question_is_brought_up_once() {
    let (env, run, g, stub) = open_chat(vec![say("Boats are lovely. Which harbour did you grow up near?"), QUIET.into()]).await;
    let e = &env.e;
    tell(e, &run, &g, "@Agent-X say something about boats", None);
    drain(e, &run).await;
    let q = notes(e, &run, "agent_x").pop().unwrap();
    assert_eq!((q.kind.as_str(), q.status.as_str(), q.about_id.as_deref(), q.text.as_str()), ("QUESTION", "OPEN", Some(HUMAN_ID), "Which harbour did you grow up near?"));
    // Others speak in between, then the person talks about something else.
    put(e, &run, &g, "agent_y", "Speaking of which, lunch.", None);
    tell(e, &run, &g, "@Agent-Y soup then", None);
    drain(e, &run).await;
    assert_eq!(texts(e, &run, "agent_x", "OPEN").len(), 1, "that was no answer");
    let before = stub.log.chat_calls();
    assert!(e.offer_opener(&run, now_ms() + scheduler::QUIET_MS + 1000).unwrap());
    drain(e, &run).await;
    let sent = stub.log.chats()[before].to_string();
    assert!(sent.contains("You are Agent-X") && sent.contains("Which harbour did you grow up near?") && sent.contains("was left open"), "the one who asked gets the turn");
    assert_eq!(texts(e, &run, "agent_x", "RAISED").len(), 1);
    assert!(e.offer_opener(&run, now_ms() + 2 * scheduler::QUIET_MS + 2000).unwrap());
    drain(e, &run).await;
    assert!(!stub.log.chats().last().unwrap().to_string().contains("was left open"), "once is enough");
}

#[tokio::test]
async fn an_answered_question_is_settled() {
    for (reply, settled) in [("In Porto.", true), ("@Agent-X no idea", true), ("@Agent-Y tell me a joke", true)] {
        let (env, run, g, _stub) = open_chat(vec![say("Which harbour did you grow up near?"), QUIET.into()]).await;
        tell(&env.e, &run, &g, "@Agent-X hello", None);
        drain(&env.e, &run).await;
        tell(&env.e, &run, &g, reply, None);
        assert_eq!(texts(&env.e, &run, "agent_x", "DONE").len() == 1, settled, "{reply}: directly after it");
    }
    let (env, run, g, _stub) = open_chat(vec![say("Which harbour did you grow up near?"), QUIET.into()]).await;
    let e = &env.e;
    tell(e, &run, &g, "@Agent-X hello", None);
    drain(e, &run).await;
    put(e, &run, &g, "agent_y", "Soup is good.", None);
    tell(e, &run, &g, "@Agent-Y yes, soup", None);
    assert_eq!(texts(e, &run, "agent_x", "OPEN").len(), 1);
    put(e, &run, &g, "agent_y", "And bread.", None);
    tell(e, &run, &g, "@Agent-Y ah, and the harbour: Porto", None);
    assert_eq!(texts(e, &run, "agent_x", "DONE").len(), 1);
}

#[tokio::test]
async fn a_promise_is_kept_in_mind_and_a_direct_question_comes_first() {
    let (env, run, g, _stub) = open_chat(vec![say("Tides are tricky. I'll come back to that later."), QUIET.into()]).await;
    let e = &env.e;
    tell(e, &run, &g, "@Agent-X how do tides work?", None);
    drain(e, &run).await;
    assert_eq!(texts(e, &run, "agent_x", "OPEN"), ["I'll come back to that later."]);
    for i in 0..7 {
        put(e, &run, &g, HUMAN_ID, &format!("line {i}"), None);
    }
    tell(e, &run, &g, "@Agent-X what's for lunch?", None);
    assert!(prompt(e, &run, "agent_x").saw.reminded.is_none(), "someone is waiting for an answer to something else");
    cancel_turns(e, &run);
    tell(e, &run, &g, "Lunch, anyone?", None);
    let p = prompt(e, &run, "agent_x");
    assert!(section(&p, "TRIGGER").contains("You said you would come back") && p.saw.reminded.is_some());
    set(e, &run, &g, json!({"follow_up": false}));
    assert!(prompt(e, &run, "agent_x").saw.reminded.is_none());
}

#[tokio::test]
async fn asking_again_doesnt_start_over() {
    let (env, run, g, _stub) = open_chat(vec![say("Which harbour did you grow up near?"), say("@Human I still wonder: which harbour did you grow up near, as a child?"), QUIET.into()]).await;
    let e = &env.e;
    e.tx(|c| ["agent_y", "agent_z"].iter().try_for_each(|a| room::remove_member(c, &run, &g, a))).unwrap();
    tell(e, &run, &g, "@Agent-X hello", None);
    drain(e, &run).await;
    assert!(e.offer_opener(&run, now_ms() + scheduler::QUIET_MS + 1000).unwrap());
    drain(e, &run).await;
    assert!(messages_text(e, &run, &g).iter().any(|m| m.1.contains("I still wonder")));
    assert_eq!(notes(e, &run, "agent_x").iter().map(|m| m.status.as_str()).collect::<Vec<_>>(), ["RAISED"]);
}

// ───────────────────────────── Fact check ─────────────────────────────

const CLAIM: &str = r#"{"claims":[{"question":"When did Apollo 11 land on the Moon?","said":"July 1972"}]}"#;

#[tokio::test]
async fn a_wrong_date_is_pointed_out_before_anyone_answers() {
    let (env, run, g, stub) = pair(vec![CLAIM.into(), "July 20, 1969".into(), "In 1969.".into(), say("It was 1969, I think."), QUIET.into()]).await;
    let e = &env.e;
    let q = "@Ada @Bo my notes say Apollo 11 landed in July 1972. Sum them up?";
    tell(e, &run, &g, q, None);
    drain(e, &run).await;
    assert!(!stub.log.chats()[0].to_string().contains("without seeing"), "off by default");
    stub.log.requests.lock().unwrap().clear();
    let (env, run, g, stub) = pair(vec![CLAIM.into(), "July 20, 1969".into(), "In 1969.".into(), say("It was 1969, I think.")]).await;
    let e = &env.e;
    set(e, &run, &g, json!({"fact_check": true, "copy_check": false}));
    tell(e, &run, &g, q, None);
    drain(e, &run).await;
    let sent: Vec<String> = stub.log.chats().iter().map(|c| c.to_string()).collect();
    assert_eq!(sent.len(), 5, "claims, two answers, and a turn each: the check is shared");
    assert!(sent[0].contains("July 1972") && !sent[1].contains("1972") && !sent[2].contains("1972"), "asked without seeing the claim");
    for turn in &sent[3..] {
        assert!(turn.contains("The message says: July 1972. You answered: July 20, 1969") && turn.contains("can be wrong as well"));
    }
    let m = e.read(|c| roomlab_core::comms::list_messages(c, &run, &g, None, 10)).unwrap().pop().unwrap();
    let r = e.reply_receipt(&run, &m.record.message_id).unwrap().receipt.unwrap();
    assert_eq!((r.saw.doubts.len(), r.saw.doubts[0].said.as_str()), (1, "July 1972"));
}

#[tokio::test]
async fn agreement_doubt_and_failure_stay_quiet() {
    for (replies, why) in [
        (vec![CLAIM, "July 1972", "1972"], "it says the same"),
        (vec![CLAIM, "July 1969", "Unsure"], "it isn't sure"),
        (vec![CLAIM, "1969", "1958"], "it doesn't agree with itself"),
        (vec![CLAIM, "Unsure, 1969?", "Not sure, maybe 1969"], "it only guesses"),
        (vec!["no JSON here"], "no claims"),
    ] {
        let mut all: Vec<String> = replies.into_iter().map(String::from).collect();
        all.push(say("Fine."));
        let (env, run, g, stub) = pair(all).await;
        set(&env.e, &run, &g, json!({"fact_check": true}));
        tell(&env.e, &run, &g, "@Ada my notes say Apollo 11 landed in July 1972. Sum them up?", None);
        drain(&env.e, &run).await;
        assert!(!stub.log.chats().last().unwrap().to_string().contains("Before this turn"), "{why}");
        assert!(messages_text(&env.e, &run, &g).iter().any(|m| m.1 == "Fine."), "{why}");
    }
    // The server hiccups during the check: the turn goes on without it.
    let (env, run, g, stub) = pair(vec![say("Fine.")]).await;
    set(&env.e, &run, &g, json!({"fact_check": true}));
    stub.log.fail_next.store(1, SeqCst);
    tell(&env.e, &run, &g, "@Ada my notes say Apollo 11 landed in July 1972. Sum them up?", None);
    drain(&env.e, &run).await;
    assert!(messages_text(&env.e, &run, &g).iter().any(|m| m.1 == "Fine."));
}

#[tokio::test]
async fn settings_from_before_get_the_defaults() {
    let old: RoomSettings = serde_json::from_str(r#"{"open_chat": true}"#).unwrap();
    assert_eq!((old.recall, old.memory_card, old.follow_up, old.memory_everywhere, old.memory_ask, old.fact_check), (true, true, true, false, false, false));
    let (env, run, g, _stub) = pair(vec![QUIET.into()]).await;
    let gate_audience = Audience::Room;
    let gate = env.e.read(|c| { let g2 = roomlab_core::audience::Gate::new(c, &run, &g, &gate_audience)?; Ok(memory::card(c, &run, "ada", &g, &g2, true)?.len()) }).unwrap();
    assert_eq!(gate, 0);
}
