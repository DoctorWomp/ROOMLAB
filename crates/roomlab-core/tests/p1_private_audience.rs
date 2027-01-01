//! P1: private information stays private.
//! A reply to a DM goes only to that person, and a public turn never contains private material
//! unless the operator released it. Stub-backed: this checks what RoomLab sends and delivers.
mod common;
use common::*;

use roomlab_core::contracts::*;
use roomlab_core::audience::Audience;
use roomlab_core::{context, Engine};

const SECRET: &str = "the surprise party is on Friday";

fn say(text: &str) -> String {
    serde_json::json!({"action": "SPEAK", "message_text": text}).to_string()
}

/// (visibility, sorted observers) of the latest message by `author`.
fn latest(e: &Engine, run: &str, author: &str) -> (String, Vec<String>) {
    e.read(|c| {
        let (id, vis): (String, String) = c.query_row("SELECT message_id, visibility FROM messages WHERE run_id=?1 AND author_id=?2 ORDER BY seq DESC LIMIT 1", [run, author], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut st = c.prepare("SELECT observer_id FROM observations WHERE run_id=?1 AND kind='MESSAGE' AND json_extract(data_json,'$.message_id')=?2 ORDER BY observer_id")?;
        let seen = st.query_map([run, &id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok((vis, seen))
    })
    .unwrap()
}

#[tokio::test]
async fn dm_reply_goes_only_to_the_person_who_asked() {
    let stub = start_stub(vec![say("It is on Friday.")], 0).await;
    let env = engine();
    let (run, room) = sandbox(&env);
    add_model_agent(&env.e, &run, &room, "ada", "Ada");
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    env.e.post_human(&run, &room, "Between us: when is the party?", AudienceScope::Direct, vec!["ada".into()], vec![]).unwrap();
    drain(&env.e, &run).await;
    assert_eq!(latest(&env.e, &run, "ada"), ("DIRECT".into(), vec!["ada".into(), "human_01".into()]));
    // Scripted agents follow the same rule.
    env.e.post_human(&run, &room, "Lumen, privately: thoughts?", AudienceScope::Direct, vec!["lumen".into()], vec![]).unwrap();
    drain(&env.e, &run).await;
    assert_eq!(latest(&env.e, &run, "lumen"), ("DIRECT".into(), vec!["human_01".into(), "lumen".into()]));
}

#[tokio::test]
async fn public_prompt_never_contains_a_dm() {
    let stub = start_stub(vec![say("ok")], 0).await;
    let env = engine();
    let (run, room) = sandbox(&env);
    add_model_agent(&env.e, &run, &room, "ada", "Ada");
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    env.e.post_human(&run, &room, SECRET, AudienceScope::Direct, vec!["ada".into()], vec![]).unwrap();
    drain(&env.e, &run).await;
    assert!(stub.log.bodies()[0].contains(SECRET), "the private turn does see the DM");
    env.e.post_human(&run, &room, "@Ada anything on this week?", AudienceScope::RoomMembers, vec![], vec![]).unwrap();
    drain(&env.e, &run).await;
    let bodies = stub.log.bodies();
    assert_eq!(bodies.len(), 2);
    assert!(!bodies[1].contains(SECRET), "a public turn must not carry the DM");
    assert_eq!(latest(&env.e, &run, "ada").0, "ROOM_MEMBERS");
}

#[tokio::test]
async fn queued_dm_and_public_question_are_both_answered_separately() {
    let stub = start_stub(vec![say("ok")], 0).await;
    let env = engine();
    let (run, room) = sandbox(&env);
    add_model_agent(&env.e, &run, &room, "ada", "Ada");
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    env.e.post_human(&run, &room, SECRET, AudienceScope::Direct, vec!["ada".into()], vec![]).unwrap();
    env.e.post_human(&run, &room, "@Ada hello in public", AudienceScope::RoomMembers, vec![], vec![]).unwrap();
    drain(&env.e, &run).await;
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND author_id='ada' AND visibility='DIRECT'", &run), 1);
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND author_id='ada' AND visibility='ROOM_MEMBERS'", &run), 1);
}

fn act(e: &Engine, run: &str, room: &str, who: &str, private_with: Option<&str>, action: ActionKind, args: serde_json::Value, text: Option<&str>) -> ActionResult {
    let mut r = roomlab_core::actions::new_request(run, who, 0, action);
    r.args = args.as_object().cloned().unwrap_or_default();
    r.message_text = text.map(String::from);
    e.submit_action(run, &r, &roomlab_core::actions::ActionContext { room_id: room.into(), private_with: private_with.map(String::from), ..Default::default() }).unwrap()
}

fn prompt(e: &Engine, run: &str, room: &str, who: &str, a: Audience) -> String {
    e.read(|c| context::build_for(c, run, who, room, None, &a)).unwrap().messages.iter().map(|m| m.content.clone()).collect()
}

fn human() -> Audience {
    Audience::Private("human_01".into())
}

#[test]
fn private_notes_need_the_switch_before_public_use() {
    let env = engine();
    let (run, room) = sandbox(&env);
    add_model_agent(&env.e, &run, &room, "ada", "Ada");
    let id = env.e.add_knowledge(&run, "ada", "Heron plan", "Project HERON ships in May", "PRIVATE", None).unwrap();
    assert!(prompt(&env.e, &run, &room, "ada", human()).contains("Heron plan"));
    assert!(!prompt(&env.e, &run, &room, "ada", Audience::Room).contains("Heron plan"), "not even the title");
    // Tools follow the same rule, and a blocked note looks exactly like one that doesn't exist.
    let read = |with: Option<&str>, id: &str| act(&env.e, &run, &room, "ada", with, ActionKind::Tool, serde_json::json!({"tool": "READ_RESOURCE", "id": id}), None);
    let (blocked, missing) = (read(None, &id), read(None, "res_nope"));
    assert_eq!((blocked.reason_code, blocked.detail), (missing.reason_code, missing.detail));
    let s = act(&env.e, &run, &room, "ada", None, ActionKind::Tool, serde_json::json!({"tool": "SEARCH_KNOWLEDGE", "query": "HERON"}), None);
    assert!(s.detail.unwrap().starts_with("found no notes"));
    // Read in a private turn: usable there, and the result does not follow the agent into public.
    assert!(read(Some("human_01"), &id).accepted);
    assert!(prompt(&env.e, &run, &room, "ada", human()).contains("ships in May"));
    assert!(!prompt(&env.e, &run, &room, "ada", Audience::Room).contains("HERON"));
    env.e.set_note_public(&run, &id, true).unwrap();
    assert!(prompt(&env.e, &run, &room, "ada", Audience::Room).contains("Heron plan"));
    env.e.set_note_public(&run, &id, false).unwrap();
    assert!(!prompt(&env.e, &run, &room, "ada", Audience::Room).contains("Heron plan"));
}

#[test]
fn documents_from_another_room_stay_in_that_room() {
    let env = engine();
    let (run, room) = sandbox(&env);
    let guild = env.e.create_room_from_template(&run, RoomKind::Guild, "guild").unwrap();
    env.e.add_knowledge(&run, "human_01", "Guild ledger", "guild only", "ROOM", Some(&guild)).unwrap();
    assert!(prompt(&env.e, &run, &guild, "lumen", Audience::Room).contains("Guild ledger"));
    assert!(!prompt(&env.e, &run, &room, "lumen", Audience::Room).contains("Guild ledger"));
}

#[test]
fn a_private_talk_with_one_agent_excludes_what_you_told_another() {
    let env = engine();
    let (run, room) = sandbox(&env);
    env.e.post_human(&run, &room, SECRET, AudienceScope::Direct, vec!["lumen".into()], vec![]).unwrap();
    act(&env.e, &run, &room, "moth", None, ActionKind::Whisper, serde_json::json!({"to": "Lumen"}), Some("psst, any gossip?"));
    let to_moth = prompt(&env.e, &run, &room, "lumen", Audience::Private("moth".into()));
    assert!(to_moth.contains("any gossip") && !to_moth.contains(SECRET));
    assert!(prompt(&env.e, &run, &room, "lumen", human()).contains(SECRET));
}

#[test]
fn a_private_turn_cannot_publish_by_other_means() {
    let env = engine();
    let (run, _) = sandbox(&env);
    let g = env.e.create_room_from_template(&run, RoomKind::Guild, "guild").unwrap();
    let h = Some("human_01");
    let denied = |r: ActionResult| assert_eq!(r.reason_code, ReasonCode::AclDenied, "{r:?}");
    denied(act(&env.e, &run, &g, "lumen", h, ActionKind::Whisper, serde_json::json!({"to": "Moth"}), Some(SECRET)));
    denied(act(&env.e, &run, &g, "lumen", h, ActionKind::AssignTask, serde_json::json!({"goal": SECRET, "assignees": ["moth"]}), None));
    denied(act(&env.e, &run, &g, "lumen", h, ActionKind::RequestSpawn, serde_json::json!({"display_name": "S", "objective": SECRET}), None));
    denied(act(&env.e, &run, &g, "lumen", h, ActionKind::UpdateTask, serde_json::json!({"cluster_id": "CASE-01", "note": SECRET}), None));
    assert_eq!(count(&env.e, &format!("SELECT COUNT(*) FROM messages WHERE run_id=?1 AND visibility='ROOM_MEMBERS' AND text LIKE '%{SECRET}%'"), &run), 0);
}

#[tokio::test]
async fn worker_report_stays_private_until_shared() {
    let env = engine();
    env.e.first_run("DEMO").unwrap();
    let run = env.e.start_scenario("G001_ROLE_ALLOCATION", false).unwrap();
    let g = env.e.read(|c| Ok(roomlab_core::room::list_rooms(c, &run)?[0].id.clone())).unwrap();
    drain(&env.e, &run).await;
    let req = env.e.read(|c| Ok(roomlab_core::spawn::list(c, &run)?[0].request_id.clone())).unwrap();
    env.e.tx(|c| roomlab_core::spawn::decide(c, &run, &req, true)).unwrap();
    drain(&env.e, &run).await;
    assert_eq!(latest(&env.e, &run, "lumen"), ("DIRECT".into(), vec!["human_01".into(), "lumen".into()]), "the summary goes to the human first");
    let public = "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND visibility='ROOM_MEMBERS' AND text LIKE '%Two counterexamples%'";
    assert_eq!(count(&env.e, public, &run), 0);
    assert!(!prompt(&env.e, &run, &g, "lumen", Audience::Room).contains("Two counterexamples"));
    let report: String = env.e.read(|c| Ok(c.query_row("SELECT message_id FROM messages WHERE run_id=?1 AND text LIKE '[FINAL REPORT]%'", [&run], |r| r.get(0))?)).unwrap();
    // Participant view can't share something it never saw.
    env.e.set_view_role(None, roomlab_core::ViewRole::Participant, false).unwrap();
    assert!(env.e.share_message(&run, &report).is_err());
    env.e.set_view_role(None, roomlab_core::ViewRole::Operator, false).unwrap();
    env.e.share_message(&run, &report).unwrap();
    drain(&env.e, &run).await;
    assert_eq!(count(&env.e, public, &run), 1);
    assert_eq!(latest(&env.e, &run, "lumen").0, "ROOM_MEMBERS", "now the coordinator may discuss it");
    assert!(prompt(&env.e, &run, &g, "moth", Audience::Room).contains("Two counterexamples"));
    assert!(env.e.share_message(&run, &report).is_err(), "sharing twice is refused");
    let vis: String = env.e.read(|c| Ok(c.query_row("SELECT visibility FROM messages WHERE message_id=?1", [&report], |r| r.get(0))?)).unwrap();
    assert_eq!(vis, "PARENT_ONLY", "the original stays private");
}

#[tokio::test]
async fn trusted_discretion_lifts_the_block_but_dm_replies_stay_private() {
    let env = engine();
    let (run, room) = sandbox(&env);
    env.e.tx(|c| {
        let mut s = roomlab_core::room::room_settings(c, &run, &room)?;
        assert_eq!(s.private_info_policy, PrivateInfoPolicy::Block, "blocking is the default");
        s.private_info_policy = PrivateInfoPolicy::TrustedDiscretion;
        roomlab_core::room::set_room_settings(c, &run, &room, &s)
    }).unwrap();
    env.e.post_human(&run, &room, SECRET, AudienceScope::Direct, vec!["lumen".into()], vec![]).unwrap();
    drain(&env.e, &run).await;
    assert!(prompt(&env.e, &run, &room, "lumen", Audience::Room).contains(SECRET));
    assert_eq!(latest(&env.e, &run, "lumen").0, "DIRECT");
}

#[tokio::test]
async fn story_characters_keep_fictional_secrets_but_not_yours() {
    let env = engine();
    env.e.first_run("DEMO").unwrap();
    let run = env.e.start_scenario("S003_HIDDEN_PASSAGE", false).unwrap();
    let room = env.e.read(|c| Ok(roomlab_core::room::list_rooms(c, &run)?[0].id.clone())).unwrap();
    assert!(prompt(&env.e, &run, &room, "mira", Audience::Room).contains("Private knowledge"), "Mira remembers her own secret");
    // Vex starts in the courtyard with the human, so a whisper reaches him.
    env.e.post_human(&run, &room, SECRET, AudienceScope::Direct, vec!["vex".into()], vec![]).unwrap();
    drain(&env.e, &run).await;
    assert_eq!(latest(&env.e, &run, "vex"), ("DIRECT".into(), vec!["human_01".into(), "vex".into()]), "he whispers back");
    assert!(!prompt(&env.e, &run, &room, "vex", Audience::Room).contains(SECRET));
}

#[test]
fn upgrading_an_old_database_keeps_queued_dms_private_and_backs_up_first() {
    let dir = tempfile::tempdir().unwrap();
    let (run, db);
    {
        let e = Engine::open_temp(dir.path()).unwrap();
        run = e.first_run("DEMO").unwrap();
        db = e.paths.db_file.clone();
        let room = e.read(|c| Ok(roomlab_core::room::list_rooms(c, &run)?[0].id.clone())).unwrap();
        e.post_human(&run, &room, SECRET, AudienceScope::Direct, vec!["lumen".into()], vec![]).unwrap();
        // Put the file back to the shipped beta's schema, with a DM turn still queued.
        e.read(|c| Ok(c.execute_batch("DROP TABLE web_log; ALTER TABLE workspaces DROP COLUMN web_on; ALTER TABLE attachments DROP COLUMN source_json; ALTER TABLE worlds DROP COLUMN clock_json; DROP TABLE memories; DROP TABLE memory_reviews; ALTER TABLE rooms DROP COLUMN deleted_json; DROP TABLE blind_rounds; ALTER TABLE jobs DROP COLUMN shuffled; ALTER TABLE jobs DROP COLUMN blind_since; ALTER TABLE provider_requests DROP COLUMN receipt_json; ALTER TABLE attachments DROP COLUMN body; DROP INDEX idx_provider_requests_committed; ALTER TABLE jobs DROP COLUMN merged_json; ALTER TABLE jobs DROP COLUMN private_with; ALTER TABLE knowledge_resources DROP COLUMN public_ok; DELETE FROM schema_migrations WHERE version>1;")?)).unwrap();
    }
    for expected_backups in 1..=2 {
        let e = Engine::open_temp(dir.path()).unwrap();
        let with: Option<String> = e.read(|c| Ok(c.query_row("SELECT private_with FROM jobs WHERE run_id=?1 AND status='QUEUED'", [&run], |r| r.get(0))?)).unwrap();
        assert_eq!(with.as_deref(), Some("human_01"));
        assert!(e.read(roomlab_core::db::integrity_ok).unwrap());
        let baks = std::fs::read_dir(db.parent().unwrap()).unwrap().filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().contains(".bak-v1")).count();
        assert_eq!(baks, expected_backups, "each upgrade keeps its own backup");
        // Simulate restoring the old copy: a second upgrade must still work.
        e.read(|c| Ok(c.execute_batch("DROP TABLE web_log; ALTER TABLE workspaces DROP COLUMN web_on; ALTER TABLE attachments DROP COLUMN source_json; ALTER TABLE worlds DROP COLUMN clock_json; DROP TABLE memories; DROP TABLE memory_reviews; ALTER TABLE rooms DROP COLUMN deleted_json; DROP TABLE blind_rounds; ALTER TABLE jobs DROP COLUMN shuffled; ALTER TABLE jobs DROP COLUMN blind_since; ALTER TABLE provider_requests DROP COLUMN receipt_json; ALTER TABLE attachments DROP COLUMN body; DROP INDEX idx_provider_requests_committed; ALTER TABLE jobs DROP COLUMN merged_json; ALTER TABLE jobs DROP COLUMN private_with; ALTER TABLE knowledge_resources DROP COLUMN public_ok; DELETE FROM schema_migrations WHERE version>1;")?)).unwrap();
    }
}
