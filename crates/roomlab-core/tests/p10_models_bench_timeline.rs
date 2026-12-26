//! beta.8: a model per agent, the test bench and the timeline. The model server is a stub: these tests
//! are about routing, counting and secrecy, not about how well a model answers.
mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use common::*;
use roomlab_core::bench::{self, Mark, Plan, Setting, Status};
use roomlab_core::contracts::*;
use roomlab_core::runner::DraftUpdate;
use roomlab_core::{agent, room, scheduler, Engine, ViewRole};

fn own_model(e: &Engine, run: &str, id: &str, model: Option<&str>) {
    e.tx(|c| {
        let mut p = agent::get_profile(c, run, id)?;
        p.model_id = model.map(String::from);
        agent::update_agent(c, run, &p)
    })
    .unwrap();
}

/// Ada and Bo, connected to the stub, and nobody else.
fn pair(env: &TestEnv, stub: &Stub) -> (String, String) {
    let (run, room) = sandbox(env);
    env.e.tx(|c| ["lumen", "moth", "sable"].iter().try_for_each(|a| room::remove_member(c, &run, &room, a))).unwrap();
    add_model_agent(&env.e, &run, &room, "ada", "Ada");
    add_model_agent(&env.e, &run, &room, "bo", "Bo");
    point_provider_at(&env.e, &stub.base_url, "stub-model");
    (run, room)
}

fn ask(env: &TestEnv, run: &str, room: &str, text: &str) -> MessageRecord {
    env.e.post_human(run, room, text, AudienceScope::RoomMembers, vec![], vec![]).unwrap().record
}

fn authors(env: &TestEnv, run: &str, room: &str) -> Vec<(String, Option<String>)> {
    env.e.read(|c| roomlab_core::comms::list_messages(c, run, room, None, 100)).unwrap().into_iter().filter(|m| m.record.author_kind == OriginKind::Agent).map(|m| (m.record.author_id, m.record.model_id)).collect()
}

fn warnings(env: &TestEnv, run: &str, room: &str) -> String {
    env.e.read(|c| roomlab_core::comms::list_messages(c, run, room, None, 100)).unwrap().into_iter().filter(|m| m.record.author_id == "gateway").map(|m| m.record.text).collect::<Vec<_>>().join("\n")
}

// ───────────────────────────── A model per agent ─────────────────────────────

#[tokio::test]
async fn every_agent_uses_its_own_model() {
    let stub = start_stub(vec!["Sure.".into()], 0).await;
    let env = engine();
    let (run, room) = pair(&env, &stub);
    own_model(&env.e, &run, "bo", Some("stub-model-2"));
    ask(&env, &run, &room, "@Ada @Bo hello");
    drain(&env.e, &run).await;
    let mut a = authors(&env, &run, &room);
    a.sort();
    assert_eq!(a, [("ada".into(), Some("stub-model".into())), ("bo".into(), Some("stub-model-2".into()))]);
    let mut asked: Vec<String> = stub.log.chats().iter().map(|b| b["model"].as_str().unwrap().into()).collect();
    asked.sort();
    assert_eq!(asked, ["stub-model", "stub-model-2"]);
    let listed = env.e.read(|c| agent::list_agents(c, &run)).unwrap();
    assert_eq!(listed.iter().find(|a| a.id == "bo").unwrap().model_id.as_deref(), Some("stub-model-2"));

    // It survives a restart and a new choice in Settings, and can be taken back.
    let again = Engine::open_temp(env.dir.path()).unwrap();
    assert_eq!(again.read(|c| agent::get_profile(c, &run, "bo")).unwrap().model_id.as_deref(), Some("stub-model-2"));
    own_model(&env.e, &run, "bo", None);
    ask(&env, &run, &room, "@Bo and now?");
    drain(&env.e, &run).await;
    assert_eq!(authors(&env, &run, &room).last().unwrap().1.as_deref(), Some("stub-model"));
}

#[tokio::test]
async fn no_other_model_answers_in_its_place() {
    let stub = start_stub(vec!["Sure.".into()], 0).await;
    let env = engine();
    let (run, room) = pair(&env, &stub);
    own_model(&env.e, &run, "bo", Some("not-there"));
    ask(&env, &run, &room, "@Bo @Ada hello");
    drain(&env.e, &run).await;
    assert_eq!(authors(&env, &run, &room), [("ada".to_string(), Some("stub-model".to_string()))], "Ada answers all the same");
    assert!(stub.log.chats().iter().all(|b| b["model"] != "not-there"), "nothing was sent for a model that isn't there");
    let w = warnings(&env, &run, &room);
    assert!(w.contains("“not-there”") && w.contains("stub-model, stub-model-2"), "{w}");

    // The question isn't lost: with a model that exists, Bo still answers it.
    own_model(&env.e, &run, "bo", Some("stub-model-2"));
    assert_eq!(env.e.retry_lost(&run).unwrap(), 1);
    drain(&env.e, &run).await;
    assert_eq!(authors(&env, &run, &room).last().unwrap(), &("bo".to_string(), Some("stub-model-2".to_string())));

    // It was unloaded at that very moment and the server used another one.
    *stub.log.answers_as.lock().unwrap() = Some("stub-model".into());
    let before = authors(&env, &run, &room).len();
    ask(&env, &run, &room, "@Bo still you?");
    drain(&env.e, &run).await;
    assert_eq!(authors(&env, &run, &room).len(), before);
    assert!(warnings(&env, &run, &room).contains("let “stub-model” answer instead"));
}

#[tokio::test]
async fn a_broken_model_only_stops_the_agents_that_use_it() {
    let stub = start_stub(vec!["Sure.".into()], 0).await;
    let env = engine();
    let (run, room) = pair(&env, &stub);
    add_model_agent(&env.e, &run, &room, "cy", "Cy");
    for a in ["bo", "cy"] {
        own_model(&env.e, &run, a, Some("stub-model-2"));
    }
    *stub.log.broken_model.lock().unwrap() = Some("stub-model-2".into());
    for q in ["@Bo @Cy one", "@Bo @Cy two", "@Bo @Cy three"] {
        ask(&env, &run, &room, q);
    }
    for q in ["@Ada one", "@Ada two"] {
        ask(&env, &run, &room, q);
    }
    drain(&env.e, &run).await;
    assert_eq!(authors(&env, &run, &room).iter().filter(|a| a.0 == "ada").count(), 2, "Ada's model works, so she keeps her turns");
    assert_eq!(stub.log.chats().iter().filter(|b| b["model"] == "stub-model-2").count(), 2, "after two failures in a row the rest is set aside");
    *stub.log.broken_model.lock().unwrap() = None;
    assert_eq!(env.e.retry_lost(&run).unwrap(), 6);
    drain(&env.e, &run).await;
    assert_eq!(authors(&env, &run, &room).iter().filter(|a| a.0 != "ada").count(), 6);
}

#[test]
fn a_profile_without_an_own_model_reads_as_before() {
    let env = engine();
    let (run, _) = sandbox(&env);
    let raw: String = env.e.read(|c| Ok(c.query_row("SELECT profile_json FROM agent_profiles WHERE run_id=?1 AND agent_id='moth'", [&run], |r| r.get(0))?)).unwrap();
    assert!(!raw.contains("model_id"), "older versions refuse fields they don't know");
    let mut p = env.e.read(|c| agent::get_profile(c, &run, "moth")).unwrap();
    for bad in ["", "  ", "a\nb"] {
        p.model_id = Some(bad.into());
        assert!(env.e.tx(|c| agent::update_agent(c, &run, &p)).is_err(), "{bad:?}");
    }
}

#[tokio::test]
async fn a_worker_uses_the_model_of_the_agent_that_called_it() {
    let env = engine();
    let (run, room) = sandbox(&env);
    add_model_agent(&env.e, &run, &room, "ada", "Ada");
    own_model(&env.e, &run, "ada", Some("stub-model-2"));
    let decision = env.e.tx(|c| roomlab_core::spawn::request(c, &run, &room, &SpawnRequest {
        schema_version: SCHEMA_VERSION.into(), request_id: "req_1".into(), run_id: run.clone(), parent_agent_id: "ada".into(), spawn_type: SpawnType::TaskWorker,
        display_name: "Helper".into(), requested_model_route: "room_default_subagent".into(), objective: "count the chairs".into(), requested_visibility: SpawnVisibility::ParentOnly,
        context_handoff_refs: vec![], requested_actions: vec![ActionKind::Speak, ActionKind::ReportFinal], requested_budget: SpawnBudget { max_turns: 4, max_output_tokens_total: 800, ttl_seconds: 300 },
    }, true)).unwrap();
    let child = decision.child_agent_id.expect("a worker");
    assert_eq!(env.e.read(|c| agent::get_profile(c, &run, &child)).unwrap().model_id.as_deref(), Some("stub-model-2"));
}

#[test]
fn a_managed_server_has_one_model() {
    let cfg = ProviderConfig { provider_kind: ProviderKind::ManagedLocal, model_id: Some("a.gguf".into()), ..Default::default() };
    let target = |own| roomlab_core::providers::resolve("local/default", own, &cfg, None, Some("http://127.0.0.1:1/v1".into()));
    assert_eq!((target(None).unwrap().model_id, target(Some("a.gguf")).unwrap().model_id), ("a.gguf".into(), "a.gguf".into()));
    assert!(target(Some("b.gguf")).unwrap_err().to_string().contains("only one model"));
}

// ───────────────────────────── Test bench ─────────────────────────────

fn plan(set: &str, setting: Setting, agents: usize) -> Plan {
    Plan { set: set.into(), setting, agents, repeats: 1, other_model: None }
}

async fn carry_out(env: &TestEnv, plan: Plan) -> bench::Session {
    let s = bench::plan(&env.e.paths, plan, &env.e.settings().provider, true).unwrap();
    bench::run(&env.e.paths, s, env.e.settings().provider, None, &AtomicBool::new(false), &|_| {}).await.unwrap()
}

#[tokio::test]
async fn a_test_changes_one_setting_and_nothing_else() {
    let stub = start_stub(vec!["It's 439, or Birch.".into()], 0).await;
    let env = engine();
    let (run, room) = pair(&env, &stub);
    ask(&env, &run, &room, "a chat of mine");
    let content = |env: &TestEnv| (count(&env.e, "SELECT COUNT(*) FROM events WHERE run_id=?1", &run), env.e.read(|c| Ok(c.query_row("SELECT COUNT(*) FROM experiment_runs", [], |r| r.get::<_, i64>(0))?)).unwrap(), serde_json::to_string(&env.e.settings()).unwrap());
    let before = content(&env);
    let s = carry_out(&env, plan("PUZZLES", Setting::Thinking, 1)).await;
    assert_eq!(content(&env), before, "the person's own chats and settings are untouched");
    assert_eq!((s.status, s.trials.len(), s.total), (Status::Done, 20, 20), "{:?}", s.why);

    // Every question once per half; only the thinking switch differs between the two requests.
    let sent = stub.log.chats();
    let mut pairs: std::collections::HashMap<String, Vec<serde_json::Value>> = Default::default();
    for mut b in sent.into_iter().filter(|b| !b.to_string().contains("Say hello in one word")) {
        let off = b.as_object_mut().unwrap().remove("reasoning_effort").is_some();
        b.as_object_mut().unwrap().remove("chat_template_kwargs");
        pairs.entry(b.to_string().replace(char::is_numeric, "#")).or_default().push(off.into());
    }
    assert_eq!(pairs.len(), 10);
    assert!(pairs.values().all(|v| v.len() == 2 && v[0] != v[1]), "{:?}", pairs.values().collect::<Vec<_>>());
    // Neither half always goes first.
    let firsts: Vec<usize> = s.trials.chunks(2).map(|t| t[0].arm.unwrap()).collect();
    assert_eq!(firsts, [0, 1, 0, 1, 0, 1, 0, 1, 0, 1]);

    let a = &s.trials[0].answers[0];
    assert!(a.ms.unwrap() >= a.write_ms.unwrap() && a.model.as_deref() == Some("stub-model") && a.tokens.is_some());
    assert_eq!(a.auto, Mark::Right);
    let left: Vec<_> = std::fs::read_dir(&env.e.paths.tests).unwrap().map(|f| f.unwrap().file_name()).collect();
    assert_eq!(left.len(), 1, "only the result file stays: {left:?}");
}

#[tokio::test]
async fn blind_answers_and_memory_are_measured_from_what_agents_really_had() {
    let stub = start_stub(vec!["The Birch room, 4417, Biscuit.".into()], 0).await;
    let env = engine();
    pair(&env, &stub);
    let s = carry_out(&env, plan("PUZZLES", Setting::BlindFirst, 3)).await;
    for t in &s.trials {
        assert_eq!(t.answers.len(), 3);
        let mut saw: Vec<i64> = t.answers.iter().map(|a| a.saw_others).collect();
        saw.sort();
        assert_eq!(saw, if t.arm == Some(0) { [0, 0, 0] } else { [0, 1, 2] }, "{} {:?}", t.case, t.arm);
        assert!(t.answers.iter().all(|a| a.text.as_deref().is_some_and(|x| x.contains("Biscuit"))), "blind answers are read after the round ends");
    }
    let s = carry_out(&env, plan("MEMORY", Setting::None, 1)).await;
    let view: Vec<(String, bool)> = s.trials.iter().map(|t| (t.case.clone(), t.answers[0].had_it_in_view.unwrap())).collect();
    assert_eq!(view.len(), 9);
    for (case, had) in view {
        assert!(had, "{case}: in its last 30 items, or looked up");
    }
    let looked = carry_out(&env, plan("MEMORY", Setting::Recall, 1)).await;
    for t in looked.trials.iter().filter(|t| t.arm == Some(1)) {
        assert_eq!(t.answers[0].had_it_in_view, Some(!t.case.ends_with("-45")), "{}: without looking up, an agent sees its last 30 items", t.case);
    }
    assert!(s.revealed && s.trials.iter().all(|t| t.answers[0].auto == Mark::Right));
}

#[tokio::test]
async fn the_setting_stays_secret_until_the_answers_are_judged() {
    let stub = start_stub(vec!["Rowan guessed it.".into()], 0).await;
    let env = engine();
    pair(&env, &stub);
    let p = &env.e.paths;
    let s = carry_out(&env, Plan { other_model: Some("stub-model-2".into()), ..plan("EVIDENCE", Setting::Model, 1) }).await;
    assert!(!s.revealed);
    let asked: Vec<String> = stub.log.chats().iter().map(|b| b["model"].as_str().unwrap().into()).collect();
    assert_eq!((asked.len(), asked.windows(2).filter(|w| w[0] != w[1]).count()), (34, 1), "16 + a warm-up for each model, switched once");

    let v = bench::view(s.clone());
    assert_eq!((v.to_judge, v.summary.len(), v.verdict.is_none()), (32, 0, true));
    let trials = serde_json::to_value(&v.session.trials).unwrap().to_string();
    assert!(!trials.contains("stub-model") && v.session.trials.iter().all(|t| t.arm.is_none() && t.answers.iter().all(|a| a.ms.is_none() && a.write_ms.is_none() && a.tokens.is_none())), "{trials}");
    assert!(bench::report(&s).is_err());
    let firsts = v.cases.iter().filter(|c| {
        let n = v.session.trials.iter().find(|t| t.case == c.id).unwrap().n;
        s.trials.iter().find(|t| t.n == n).unwrap().arm == Some(0)
    });
    assert!((1..16).contains(&firsts.count()), "the order gives nothing away");

    // The first model gets every answer right, the second none.
    for t in &s.trials {
        let m = if t.arm == Some(0) { Mark::Right } else { Mark::Wrong };
        bench::judge(p, &s.id, None, t.n, "agent_x", Some(m)).unwrap();
    }
    assert!(bench::judge(p, &s.id, None, 0, "agent_x", Some(Mark::Check)).is_err());
    assert!(bench::judge(p, &s.id, None, 999, "agent_x", Some(Mark::Right)).is_err());
    let shown = bench::view(bench::reveal(p, &s.id, None).unwrap());
    let d = shown.verdict.unwrap();
    assert_eq!((d.first_better, d.second_better, d.same, shown.to_judge), (16, 0, 0, 0));
    assert!(d.chance < 0.001);
    assert_eq!((shown.summary[0].name.as_str(), shown.summary[0].right, shown.summary[1].name.as_str(), shown.summary[1].wrong), ("stub-model", 16, "stub-model-2", 16));
    assert!(bench::judge(p, &s.id, None, 0, "agent_x", Some(Mark::Wrong)).is_err(), "too late: the settings are known");
    let text = bench::report(&shown.session).unwrap();
    assert!(text.contains("Rowan guessed it.") && text.contains("judged by a person") && text.contains("stub-model-2"));

    assert_eq!(bench::list(p, None).unwrap().len(), 1);
    assert!(bench::load(p, "../settings", None).is_err() && bench::delete(p, "test_../../x", None).is_err());
    bench::delete(p, &s.id, None).unwrap();
    assert!(bench::list(p, None).unwrap().is_empty());
}

#[tokio::test]
async fn a_test_can_be_stopped_and_a_dead_server_ends_it() {
    let stub = start_stub(vec!["439".into()], 0).await;
    let env = engine();
    pair(&env, &stub);
    let p = &env.e.paths;
    let provider = env.e.settings().provider;
    let stop = AtomicBool::new(false);
    let seen = AtomicUsize::new(0);
    let s = bench::plan(p, plan("PUZZLES", Setting::None, 1), &provider, true).unwrap();
    let id = s.id.clone();
    assert_eq!(bench::load(p, &id, Some(&id)).unwrap().status, Status::Running);
    assert!(bench::delete(p, &id, Some(&id)).is_err());
    assert_eq!(bench::load(p, &id, None).unwrap().status, Status::Interrupted, "it says running, but nothing is");
    let s = bench::run(p, s, provider.clone(), None, &stop, &|n| {
        seen.store(n, Ordering::SeqCst);
        if n == 3 {
            stop.store(true, Ordering::SeqCst);
        }
    }).await.unwrap();
    assert_eq!((s.status, s.trials.len(), seen.load(Ordering::SeqCst)), (Status::Stopped, 3, 3), "what was done is kept");

    // One error is tried again. A server that stays broken ends the test, and its silence isn't counted.
    let s = bench::plan(p, plan("PUZZLES", Setting::None, 1), &provider, true).unwrap();
    let failing = stub.log.fail_next.clone();
    let s = bench::run(p, s, provider.clone(), None, &AtomicBool::new(false), &|n| failing.store(match n { 2 => 1, 5 => 1000, _ => 0 }, Ordering::SeqCst)).await.unwrap();
    assert_eq!((s.status, s.trials.len()), (Status::Failed, 5));
    assert!(s.trials.iter().all(|t| t.answers[0].text.is_some()) && s.why.unwrap().contains("Model reloaded"));

    // Refused before anything is sent.
    let refused = |plan, change: &dyn Fn(&mut ProviderConfig)| {
        let mut c = provider.clone();
        change(&mut c);
        bench::plan(p, plan, &c, true).unwrap_err().to_string()
    };
    assert!(refused(plan("PUZZLES", Setting::None, 1), &|c| { c.base_url = "https://api.example.com/v1".into(); c.remote_acknowledged = true }).contains("on this computer"));
    assert!(refused(plan("PUZZLES", Setting::None, 1), &|c| c.provider_kind = ProviderKind::CloudOptIn).contains("on this computer"));
    assert!(refused(plan("PUZZLES", Setting::None, 1), &|c| c.provider_kind = ProviderKind::Demo).contains("no model"));
    assert!(refused(plan("PUZZLES", Setting::BlindFirst, 1), &|_| {}).contains("at least 2"));
    assert!(refused(plan("PUZZLES", Setting::Model, 1), &|_| {}).contains("second model"));
    assert!(refused(plan("PUZZLES", Setting::None, 4), &|_| {}).contains("1 to 3"));
}

// ───────────────────────────── Timeline ─────────────────────────────

#[tokio::test]
async fn the_timeline_shows_who_wrote_what_and_why() {
    let stub = start_stub(vec!["Hello there.".into()], 2).await;
    let env = engine();
    let (run, room) = pair(&env, &stub);
    let q = ask(&env, &run, &room, "@Ada hi");
    let waiting = env.e.timeline(&run, &room).unwrap();
    assert_eq!(waiting.clips.iter().map(|c| c.state.as_str()).collect::<Vec<_>>(), ["SAID", "WAITING"]);
    drain(&env.e, &run).await;
    let t = env.e.timeline(&run, &room).unwrap();
    assert_eq!(t.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["human_01", "ada"]);
    let [me, ada] = &t.clips[..] else { panic!("{:?}", t.clips) };
    assert_eq!((me.message_id.as_deref(), me.asked_ms, me.track.as_str()), (Some(q.message_id.as_str()), None, "human_01"));
    assert_eq!((ada.state.as_str(), ada.text.as_deref(), ada.because.as_deref()), ("SAID", Some("Hello there."), Some(q.message_id.as_str())));
    assert_eq!((ada.model.as_deref(), ada.thinking), (Some("stub-model"), Some(ThinkingMode::On)));
    assert!(ada.asked_ms.unwrap() <= ada.start_ms.unwrap() && ada.start_ms.unwrap() < ada.end_ms.unwrap());
    assert!(!t.more);
}

#[tokio::test]
async fn the_timeline_gives_away_nothing_private() {
    let stub = start_stub(vec![r#"{"action":"WHISPER","args":{"to":"bo"},"message_text":"the code is 7731"}"#.into(), "Thanks, noted.".into()], 0).await;
    let env = engine();
    let (run, room) = pair(&env, &stub);
    ask(&env, &run, &room, "@Ada tell Bo in private");
    drain(&env.e, &run).await;
    let private: i64 = count(&env.e, "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND visibility='DIRECT'", &run);
    assert!(private >= 1, "the whisper was sent");
    env.e.set_view_role(None, ViewRole::Participant, false).unwrap();
    let seen = serde_json::to_string(&env.e.timeline(&run, &room).unwrap()).unwrap();
    assert!(!seen.contains("7731") && !seen.contains("noted") && !seen.contains("\"bo\""), "{seen}");
    let visible: Vec<String> = env.e.read(|c| roomlab_core::comms::list_messages(c, &run, &room, Some("human_01"), 100)).unwrap().into_iter().map(|m| m.record.message_id).collect();
    for c in env.e.timeline(&run, &room).unwrap().clips {
        assert!(c.message_id.iter().chain(&c.because).all(|m| visible.contains(m)) && c.reason.is_none() && c.outcome.is_none());
        assert_eq!(c.state, if c.track == "ada" { "QUIET" } else { "SAID" });
    }
    env.e.set_view_role(None, ViewRole::Operator, false).unwrap();
    let all = serde_json::to_string(&env.e.timeline(&run, &room).unwrap()).unwrap();
    assert!(all.contains("7731") && all.contains("\"bo\""));
}

#[tokio::test]
async fn a_cause_the_person_cant_see_isnt_named() {
    let stub = start_stub(vec!["Hello there.".into()], 0).await;
    let env = engine();
    let (run, room) = pair(&env, &stub);
    let q = ask(&env, &run, &room, "@Ada hi");
    drain(&env.e, &run).await;
    env.e.tx(|c| Ok(c.execute("DELETE FROM observations WHERE run_id=?1 AND observer_id='human_01' AND json_extract(data_json,'$.message_id')=?2", [&run, &q.message_id])?)).unwrap();
    env.e.set_view_role(None, ViewRole::Participant, false).unwrap();
    let t = env.e.timeline(&run, &room).unwrap();
    assert_eq!(t.clips.iter().map(|c| (c.track.as_str(), c.state.as_str(), c.because.as_deref())).collect::<Vec<_>>(), [("ada", "SAID", None)]);
}

#[tokio::test]
async fn blind_answers_stay_closed_on_the_timeline_too() {
    let stub = start_stub(vec!["Mine is heron.".into()], 0).await;
    let env = engine();
    let (run, room) = pair(&env, &stub);
    env.e.tx(|c| room::change_room_settings(c, &run, &room, serde_json::json!({"blind_first": true}).as_object().unwrap())).unwrap();
    ask(&env, &run, &room, "@Ada @Bo pick a bird");
    let mut sink = |_: DraftUpdate| {};
    env.e.process_next(&run, &mut sink).await.unwrap().unwrap();
    let half = env.e.timeline(&run, &room).unwrap();
    assert!(!serde_json::to_string(&half).unwrap().contains("heron"));
    assert_eq!(half.clips.iter().filter(|c| c.blind).map(|c| c.state.as_str()).collect::<Vec<_>>(), ["SAID", "WAITING"]);
    assert!(half.clips.iter().filter(|c| c.blind).all(|c| c.text.is_none()), "closed, not empty");
    drain(&env.e, &run).await;
    assert_eq!(env.e.timeline(&run, &room).unwrap().clips.iter().filter(|c| c.blind && c.text.as_deref() == Some("Mine is heron.")).count(), 2);
}

#[tokio::test]
async fn a_quiet_turn_doesnt_get_the_next_ones_words() {
    let stub = start_stub(vec![r#"{"action":"WAIT"}"#.into(), r#"{"action":"WAIT"}"#.into(), "Now I have something.".into()], 0).await;
    let env = engine();
    let (run, room) = pair(&env, &stub);
    for q in ["@Ada anything?", "@Ada and now?"] {
        ask(&env, &run, &room, q);
        drain(&env.e, &run).await;
    }
    let t = env.e.timeline(&run, &room).unwrap();
    let ada: Vec<_> = t.clips.iter().filter(|c| c.track == "ada").map(|c| (c.state.as_str(), c.text.as_deref())).collect();
    assert_eq!(ada, [("QUIET", None), ("SAID", Some("Now I have something."))]);
}

#[test]
fn scripted_turns_have_a_place_on_the_timeline() {
    let env = engine();
    let (run, room) = sandbox(&env);
    ask(&env, &run, &room, "@Moth what do you think of this plan?");
    while let Some(j) = env.e.tx(|c| scheduler::claim_next(c, &run)).unwrap() {
        env.e.execute_demo_job(&run, &j).unwrap();
    }
    let t = env.e.timeline(&run, &room).unwrap();
    let shown: Vec<&str> = t.clips.iter().filter_map(|c| c.message_id.as_deref()).collect();
    let unique: std::collections::HashSet<_> = shown.iter().collect();
    assert_eq!(shown.len(), unique.len(), "no message twice");
    assert!(t.clips.iter().any(|c| c.track == "moth" && c.state == "SAID" && c.asked_ms.is_some()));
}
