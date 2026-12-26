//! Deleting rooms, times on messages, and the person's own name and icon.
mod common;

use std::sync::atomic::Ordering::SeqCst;

use common::*;
use roomlab_core::auth::Principal;
use roomlab_core::contracts::*;
use roomlab_core::experiments::{self, ExportKind};
use roomlab_core::{agent, attachments, comms, db, knowledge, room, scheduler, spawn, trash, Engine};

const SECRET: &str = "zebra-umbrella-42";
const NOTHING: &str = r#"{"action":"NO_OP"}"#;

fn say(t: &str) -> String {
    serde_json::json!({"action": "SPEAK", "message_text": t}).to_string()
}

fn rooms(e: &Engine, run: &str) -> Vec<String> {
    e.read(|c| Ok(room::list_rooms(c, run)?.into_iter().map(|r| r.id).collect())).unwrap()
}

fn deleted(e: &Engine, run: &str) -> Vec<String> {
    e.read(|c| Ok(trash::list(c, run)?.into_iter().map(|r| r.id).collect())).unwrap()
}

fn restore(e: &Engine, run: &str, r: &str) {
    e.tx(|c| trash::restore(c, run, r)).unwrap();
}

fn members(e: &Engine, run: &str, r: &str) -> Vec<(String, String, String)> {
    e.read(|c| Ok(room::members(c, run, r)?.into_iter().map(|m| (m.agent_id, m.role, m.post_scope)).collect())).unwrap()
}

fn say_in(e: &Engine, run: &str, r: &str, text: &str) -> roomlab_core::Result<comms::MessageView> {
    e.post_human(run, r, text, AudienceScope::RoomMembers, vec![], vec![])
}

async fn model_chat(replies: Vec<String>, delay: u64) -> (TestEnv, String, String, Stub) {
    let env = engine();
    let stub = start_stub(replies, delay).await;
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    let run = env.e.first_run("LOCAL_CONNECTED").unwrap();
    let g = env.e.read(|c| Ok(room::list_rooms(c, &run)?.into_iter().find(|r| r.settings.open_chat).unwrap().id)).unwrap();
    (env, run, g, stub)
}

/// Every row of every table, as text, to look for what should be gone.
fn whole_database(e: &Engine) -> String {
    e.read(|c| {
        let tables: Vec<String> = c.prepare("SELECT name FROM sqlite_master WHERE type='table'")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let mut all = String::new();
        for t in tables {
            let mut st = c.prepare(&format!("SELECT * FROM {t}"))?;
            let n = st.column_count();
            let mut rows = st.query([])?;
            while let Some(r) = rows.next()? {
                for i in 0..n {
                    all += &format!("{t}|{:?}\n", r.get::<_, rusqlite::types::Value>(i)?);
                }
            }
        }
        Ok(all)
    })
    .unwrap()
}

#[tokio::test]
async fn a_deleted_room_can_be_brought_back_as_it_was() {
    let env = engine();
    let (run, r) = sandbox(&env);
    say_in(&env.e, &run, &r, "hello all").unwrap();
    drain(&env.e, &run).await;
    let (text, who, others) = (messages_text(&env.e, &run, &r), members(&env.e, &run, &r), rooms(&env.e, &run));
    assert!(text.len() > 1 && who.len() == 4);

    env.e.delete_room(&run, &r).unwrap();
    assert!(!rooms(&env.e, &run).contains(&r) && deleted(&env.e, &run) == [r.clone()]);
    assert!(env.e.delete_room(&run, &r).is_err(), "it is already deleted");

    restore(&env.e, &run, &r);
    assert_eq!(rooms(&env.e, &run), others, "back in its old place");
    assert_eq!((messages_text(&env.e, &run, &r), members(&env.e, &run, &r)), (text, who));
    assert!(deleted(&env.e, &run).is_empty());
    say_in(&env.e, &run, &r, "@Lumen still here?").unwrap();
    assert!(!drain(&env.e, &run).await.is_empty(), "agents answer there again");
    assert!(env.e.read(db::integrity_ok).unwrap());
}

#[tokio::test]
async fn nothing_reaches_or_leaves_a_deleted_room() {
    let env = engine();
    let (run, r) = sandbox(&env);
    env.e.tx(|c| knowledge::add_resource(c, &run, knowledge::NewResource {
        namespace: &knowledge::room_ns(&r), owner_id: "human_01", title: "Plan", body: SECRET, kind: KnowledgeKind::Document, visibility: ResourceVisibility::Room, source_id: "test",
    })).unwrap();
    let reads = || env.e.read(|c| Ok(knowledge::visible_resources(c, &run, &Principal::Identity("moth".into()), 50)?.iter().any(|x| x.body == SECRET))).unwrap();
    say_in(&env.e, &run, &r, &format!("hello all, {SECRET}")).unwrap();
    assert!(reads());
    assert!(count(&env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='QUEUED'", &run) > 0);
    let before = messages_text(&env.e, &run, &r).len();

    env.e.delete_room(&run, &r).unwrap();
    assert!(!reads(), "its shared notes go with it");
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='QUEUED'", &run), 0);
    assert!(say_in(&env.e, &run, &r, "anyone?").is_err());
    assert!(env.e.tx(|c| room::add_member(c, &run, &r, "wren", "member", "ROOM")).is_err());
    // Even a turn that gets into the queue some other way isn't taken.
    env.e.read(|c| Ok(c.execute("UPDATE jobs SET status='QUEUED' WHERE run_id=?1", [&run])?)).unwrap();
    assert!(drain(&env.e, &run).await.is_empty());
    assert_eq!(messages_text(&env.e, &run, &r).len(), before);
    for kind in [ExportKind::Operator, ExportKind::Public] {
        let out = env.e.read(|c| experiments::export_run(c, &run, kind, &[])).unwrap();
        assert!(!out.contains(SECRET) && !out.contains(&format!("\"room_id\": \"{r}\"")), "exports leave it out");
        assert!(out.contains("open-chat"), "but not the other rooms");
        env.e.tx(|c| experiments::import_run(c, &out)).unwrap();
    }
    let past = env.e.lookup_archive(&run, "human_01", "zebra").unwrap().to_string();
    assert!(!past.contains(SECRET), "{past}");
}

#[tokio::test]
async fn what_the_model_was_asked_there_is_not_exported() {
    let (env, run, g, _stub) = model_chat(vec![say("hello")], 0).await;
    say_in(&env.e, &run, &g, "@Agent-X hi").unwrap();
    env.e.process_next(&run, &mut |_| {}).await.unwrap();
    let asked = || {
        let out = env.e.read(|c| experiments::export_run(c, &run, ExportKind::Operator, &[])).unwrap();
        serde_json::from_str::<serde_json::Value>(&out).unwrap()["provider_requests"].as_array().unwrap().len()
    };
    assert_eq!(asked(), 1);
    env.e.delete_room(&run, &g).unwrap();
    assert_eq!(asked(), 0);
}

#[tokio::test]
async fn a_reply_being_written_is_stopped_and_never_posted() {
    let (env, run, g, stub) = model_chat(vec![say("too late")], 0).await;
    stub.log.hold_from.store(1, SeqCst);
    say_in(&env.e, &run, &g, "@Agent-X hello").unwrap();
    let mut sink = |_| {};
    let turn = env.e.process_next(&run, &mut sink);
    let del = async {
        while stub.log.chat_calls() == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        env.e.delete_room(&run, &g).unwrap();
        assert!(env.e.erase_room(&run, &g).is_err(), "not while its reply is being stopped");
    };
    // The server never finishes: only being stopped ends the turn.
    let (report, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async { tokio::join!(turn, del) }).await.expect("the reply was stopped");
    assert_ne!(report.unwrap().unwrap().outcome, "GENERATED");
    assert!(!messages_text(&env.e, &run, &g).iter().any(|m| m.0 == "agent_x"));
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status IN ('RUNNING','QUEUED')", &run), 0);
    env.e.erase_room(&run, &g).unwrap();
}

#[tokio::test]
async fn a_room_deleted_between_two_steps_of_a_turn_is_not_an_error() {
    let (env, run, g, _stub) = model_chat(vec![say("hm")], 0).await;
    say_in(&env.e, &run, &g, "@Agent-X hello").unwrap();
    // As if deleted after the turn was claimed, but before anything could stop it.
    env.e.read(|c| Ok(c.execute_batch("CREATE TRIGGER t AFTER UPDATE OF status ON jobs WHEN NEW.status='RUNNING' BEGIN UPDATE rooms SET archived=1 WHERE id=NEW.room_id; END;")?)).unwrap();
    let report = env.e.process_next(&run, &mut |_| {}).await.expect("no error for the person").unwrap();
    assert_eq!((report.outcome.as_str(), report.detail.as_str()), ("CANCELLED", "ROOM_DELETED"));
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='RUNNING'", &run), 0);
}

#[tokio::test]
async fn quiet_and_blind_rooms_stay_quiet_once_deleted() {
    let (env, run, g, _stub) = model_chat(vec![say("one"), NOTHING.into()], 0).await;
    env.e.tx(|c| room::change_room_settings(c, &run, &g, serde_json::json!({"blind_first": true}).as_object().unwrap())).unwrap();
    say_in(&env.e, &run, &g, "what do you all think?").unwrap();
    env.e.process_next(&run, &mut |_| {}).await.unwrap().unwrap();
    env.e.delete_room(&run, &g).unwrap();
    // The end of a blind round lets agents react, which needs the room.
    assert!(drain(&env.e, &run).await.is_empty());
    let opener = |ms: i64| env.e.tx(|c| scheduler::offer_opener(c, &run, roomlab_core::ids::now_ms() + ms)).unwrap();
    assert!(opener(120_000).is_none());
    restore(&env.e, &run, &g);
    assert!(env.e.read(|c| comms::list_messages(c, &run, &g, None, 50)).unwrap().iter().all(|m| !m.held), "answers given before are shown");
    assert!(opener(120_000).is_some(), "the same moment does start something in a room that is there");
}

#[tokio::test]
async fn workers_and_requests_in_a_deleted_room_end() {
    let env = engine();
    let (run, _) = sandbox(&env);
    let g = env.e.create_room_from_template(&run, RoomKind::Guild, "guild").unwrap();
    env.e.tx(|c| room::change_room_settings(c, &run, &g, serde_json::json!({"max_active_children": 1, "max_children_per_parent": 5}).as_object().unwrap())).unwrap();
    let ask = |n: &str, by_operator: bool| {
        env.e.tx(|c| spawn::request(c, &run, &g, &SpawnRequest {
            schema_version: SCHEMA_VERSION.into(), request_id: format!("req_{n}"), run_id: run.clone(), parent_agent_id: "lumen".into(), spawn_type: SpawnType::TaskWorker,
            display_name: n.into(), requested_model_route: "room_default_subagent".into(), objective: "count".into(), requested_visibility: SpawnVisibility::ParentOnly,
            context_handoff_refs: vec![], requested_actions: vec![ActionKind::Speak, ActionKind::ReportFinal], requested_budget: SpawnBudget { max_turns: 4, max_output_tokens_total: 800, ttl_seconds: 300 },
        }, by_operator)).unwrap().state
    };
    assert_eq!((ask("One", true), ask("Two", true), ask("Three", false)), (SpawnState::Active, SpawnState::Queued, SpawnState::AwaitApproval));
    env.e.delete_room(&run, &g).unwrap();
    let states: Vec<String> = env.e.read(|c| Ok(spawn::list(c, &run)?.into_iter().map(|s| s.state).collect())).unwrap();
    assert!(states.len() == 3 && states.iter().all(|s| s == "REJECTED" || s == "ARCHIVED"), "{states:?}");
    assert_eq!(states.iter().filter(|s| *s == "ARCHIVED").count(), 1, "the waiting one didn't take the freed place");
}

#[tokio::test]
async fn agents_deleted_in_the_meantime_stay_out() {
    let env = engine();
    let (run, r) = sandbox(&env);
    env.e.delete_room(&run, &r).unwrap();
    env.e.tx(|c| agent::delete_agent(c, &run, "moth")).unwrap();
    restore(&env.e, &run, &r);
    let who: Vec<String> = members(&env.e, &run, &r).into_iter().map(|m| m.0).collect();
    assert!(who.contains(&"lumen".to_string()) && !who.contains(&"moth".to_string()), "{who:?}");
}

#[tokio::test]
async fn deleted_for_good_leaves_no_trace_of_that_room_and_all_of_the_others() {
    let (env, run, g, _stub) = model_chat(vec![say(&format!("I heard {SECRET}")), NOTHING.into()], 0).await;
    let other = rooms(&env.e, &run).into_iter().find(|x| *x != g).unwrap();
    say_in(&env.e, &run, &other, "keep-me-please").unwrap();
    let story = env.e.create_room_from_template(&run, RoomKind::Story, "a story").unwrap();
    env.e.tx(|c| knowledge::add_resource(c, &run, knowledge::NewResource {
        namespace: &knowledge::room_ns(&g), owner_id: "human_01", title: "Plan", body: SECRET, kind: KnowledgeKind::Document, visibility: ResourceVisibility::Room, source_id: "test",
    })).unwrap();
    let pic = env.e.tx(|c| attachments::store(c, &env.e.paths.attachments, &run, &g, "human_01", "a.png", &attachments::sample_picture()?)).unwrap();
    let txt = env.e.tx(|c| attachments::store(c, &env.e.paths.attachments, &run, &g, "human_01", "a.txt", SECRET.as_bytes())).unwrap();
    env.e.post_human(&run, &g, &format!("@Agent-X {SECRET}"), AudienceScope::RoomMembers, vec![], vec![pic.id.clone(), txt.id]).unwrap();
    drain(&env.e, &run).await;
    env.e.tx(|c| knowledge::grant(c, &run, Some(&knowledge::room_ns(&g)), None, "moth", "READ", "human_01")).unwrap();
    let files = || std::fs::read_dir(&env.e.paths.attachments).unwrap().count();
    let kept = messages_text(&env.e, &run, &other);
    assert!(files() == 1 && messages_text(&env.e, &run, &g).len() >= 2);

    assert!(env.e.erase_room(&run, &g).is_err(), "only a room that was deleted first");
    let fork = env.e.tx(|c| experiments::fork_run(c, &run, "copy")).unwrap();
    env.e.delete_room(&run, &g).unwrap();
    env.e.erase_room(&run, &g).unwrap();
    assert_eq!(files(), 1, "the fork still shows the picture");
    env.e.delete_room(&fork, &g).unwrap();
    env.e.erase_room(&fork, &g).unwrap();
    assert_eq!(files(), 0);

    for t in ["events WHERE json_extract(payload_json,'$.job_id')", "provider_requests WHERE job_id"] {
        for r in [&run, &fork] {
            assert_eq!(count(&env.e, &format!("SELECT COUNT(*) FROM {t} NOT IN (SELECT job_id FROM jobs) AND run_id=?1"), r), 0, "about turns in that room: {t}");
        }
    }
    let left = whole_database(&env.e);
    assert!(!left.contains(SECRET), "{}", left.lines().filter(|l| l.contains(SECRET)).collect::<Vec<_>>().join("\n"));
    let names: Vec<&str> = left.lines().filter(|l| l.contains(&g)).collect();
    assert!(names.iter().all(|l| l.starts_with("events|") || l.starts_with("interventions|")) && names.len() <= 8, "only the notes that it was deleted: {names:#?}");
    assert_eq!(messages_text(&env.e, &run, &other), kept);
    assert!(env.e.story_view(&run, &story).is_ok());
    env.e.delete_room(&run, &story).unwrap();
    env.e.erase_room(&run, &story).unwrap();
    for t in ["worlds", "locations", "world_edges", "world_entities", "inventories", "blind_rounds"] {
        assert_eq!(count(&env.e, &format!("SELECT COUNT(*) FROM {t} WHERE run_id=?1"), &run), 0, "{t}");
    }
    assert!(env.e.read(db::integrity_ok).unwrap());
    assert!(env.e.tx(|c| trash::restore(c, &run, &g)).is_err());
    // Not readable in the file either, once everything is written to it.
    env.e.save_to_main_file().unwrap();
    let raw = std::fs::read(&env.e.paths.db_file).unwrap();
    assert!(!raw.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()));
}

#[tokio::test]
async fn trials_and_recordings_keep_their_record() {
    let env = engine();
    let (run, r) = sandbox(&env);
    say_in(&env.e, &run, &r, "hi").unwrap();
    let out = env.e.read(|c| experiments::export_run(c, &run, ExportKind::Operator, &[])).unwrap();
    let recording = env.e.tx(|c| experiments::import_run(c, &out)).unwrap();
    assert!(env.e.delete_room(&recording, &r).is_err());

    let trial = env.e.new_run("trial", None, SessionType::ControlledTrial, 1).unwrap();
    let t = env.e.create_room_from_template(&trial, RoomKind::Commons, "c").unwrap();
    env.e.delete_room(&trial, &t).unwrap();
    assert_eq!(count(&env.e, "SELECT contaminated FROM experiment_runs WHERE id=?1", &trial), 1, "it shows that someone interfered");
    assert!(env.e.erase_room(&trial, &t).is_err());
    restore(&env.e, &trial, &t);
}

#[tokio::test]
async fn messages_say_when_they_were_posted() {
    let env = engine();
    let (run, r) = sandbox(&env);
    let start = roomlab_core::ids::now_utc();
    say_in(&env.e, &run, &r, "hello all").unwrap();
    drain(&env.e, &run).await;
    let end = roomlab_core::ids::now_utc();
    let all = env.e.read(|c| comms::list_messages(c, &run, &r, None, 50)).unwrap();
    let at: Vec<String> = all.iter().map(|m| m.at.clone().expect("a time")).collect();
    assert!(at.len() > 1 && at.windows(2).all(|w| w[0] <= w[1]) && start <= at[0] && *at.last().unwrap() <= end, "{at:?}");
    // The person's own view and a single message have it too.
    assert!(env.e.read(|c| comms::list_messages(c, &run, &r, Some("human_01"), 50)).unwrap().iter().all(|m| m.at.is_some()));
    assert_eq!(env.e.read(|c| comms::get_message(c, &run, &all[0].record.message_id)).unwrap().at.as_ref(), Some(&at[0]));
}

#[tokio::test]
async fn your_name_and_icon_change_everywhere_but_in_trials() {
    let env = engine();
    let (run, r) = sandbox(&env);
    say_in(&env.e, &run, &r, "hi").unwrap();
    let trial = env.e.new_run("trial", None, SessionType::ControlledTrial, 1).unwrap();
    env.e.create_room_from_template(&trial, RoomKind::Commons, "c").unwrap();
    let set = |n: &str, i: &str| env.e.tx(|c| agent::set_human(c, n, i));
    for bad in ["", "  ", "two words", "a-much-too-long-icon"] {
        assert!(set("Womp", bad).is_err(), "{bad:?} was accepted");
    }
    set("Womp", "👨‍👩‍👧‍👦").unwrap();
    let look = |run: &str| {
        let p = env.e.read(|c| agent::get_profile(c, run, "human_01")).unwrap();
        let s = env.e.read(|c| Ok(agent::list_agents(c, run)?.into_iter().find(|a| a.id == "human_01").unwrap())).unwrap();
        assert_eq!((&p.display_name, &p.icon), (&s.display_name, &s.icon), "the side panel and the list agree");
        (s.display_name, s.icon)
    };
    let womp = ("Womp".to_string(), "👨‍👩‍👧‍👦".to_string());
    assert_eq!(look(&run), womp);
    let first = env.e.read(|c| comms::list_messages(c, &run, &r, None, 50)).unwrap().remove(0);
    assert_eq!((first.author_name, first.author_icon), womp.clone(), "also on what you already said");
    assert_eq!(look(&trial).0, "Human");
    let next = env.e.new_sandbox("next").unwrap();
    assert_eq!(look(&next), womp, "a new sandbox knows both");
}
