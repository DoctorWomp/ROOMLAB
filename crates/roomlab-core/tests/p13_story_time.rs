//! beta.10: sound between rooms, story time and deadlines, and The Third Bell. One thing happens, and
//! everyone gets their own version of it.
mod common;

use common::*;
use roomlab_core::actions::{new_request, ActionContext};
use roomlab_core::contracts::*;
use roomlab_core::{agent, clock, context, room, scenarios, world, Engine, ViewRole, HUMAN_ID};
use serde_json::{json, Value};

fn act(e: &Engine, run: &str, g: &str, a: ActionKind, args: Value) -> ActionResult {
    e.human_action(run, g, a, args.as_object().unwrap().clone(), None).unwrap()
}

/// Something a character does, without a turn being taken for it.
fn does(e: &Engine, run: &str, g: &str, who: &str, a: ActionKind, args: Value, text: Option<&str>) -> ActionResult {
    let mut r = new_request(run, who, 0, a);
    r.args = args.as_object().unwrap().clone();
    r.message_text = text.map(String::from);
    e.submit_action(run, &r, &ActionContext { room_id: g.into(), ..Default::default() }).unwrap()
}

/// Everything one character was told, oldest first.
fn told(e: &Engine, run: &str, g: &str, who: &str) -> Vec<String> {
    e.read(|c| {
        let mut st = c.prepare("SELECT m.text FROM observations o JOIN messages m ON m.run_id=o.run_id AND m.message_id=json_extract(o.data_json,'$.message_id') WHERE o.run_id=?1 AND o.room_id=?2 AND o.observer_id=?3 ORDER BY o.seq, o.rowid")?;
        let v = st.query_map([run, g, who], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(v)
    })
    .unwrap()
}

fn heard(e: &Engine, run: &str, g: &str, who: &str, what: &str) -> bool {
    told(e, run, g, who).iter().any(|t| t.contains(what))
}

fn state(e: &Engine, run: &str, g: &str) -> clock::State {
    e.read(|c| clock::state(c, run, &world::world_id_for_room(g))).unwrap().unwrap()
}

fn place(e: &Engine, run: &str, g: &str, who: &str, at: &str) {
    e.tx(|c| Ok(c.execute("UPDATE world_entities SET location_id=?4 WHERE run_id=?1 AND world_id=?2 AND id=?3", [run, &world::world_id_for_room(g), who, at])?)).unwrap();
}

fn minute(e: &Engine, run: &str, g: &str, m: i64) {
    e.tx(|c| clock::save(c, run, &world::world_id_for_room(g), &clock::State { minute: m, ..clock::state(c, run, &world::world_id_for_room(g))?.unwrap() })).unwrap();
}

/// The Third Bell with its scripted characters.
fn bell(env: &TestEnv) -> (String, String) {
    let run = env.e.first_run("DEMO").unwrap();
    let g = env.e.create_story(&run, "third_bell", "bell").unwrap();
    (run, g)
}

fn quiet(e: &Engine, run: &str, g: &str) {
    e.tx(|c| ["bell_vex", "bell_arin", "bell_mira"].iter().try_for_each(|a| room::remove_member(c, run, g, a))).unwrap();
}

#[tokio::test]
async fn the_bell_covers_a_knock_for_one_and_not_for_the_other() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    for m in [5, 10, 15] {
        act(e, &run, &g, ActionKind::Wait, json!({}));
        assert!(state(e, &run, &g).open, "the others are at it");
        drain(e, &run).await;
        assert_eq!((state(e, &run, &g).minute, state(e, &run, &g).open), (m, false));
    }
    // Vex saw the patrol and knocked three times, just as the second bell rang.
    assert!(heard(e, &run, &g, "bell_vex", "patrol boat") && heard(e, &run, &g, "bell_vex", "Vex knocks on the iron pipe three times."));
    let mine = told(e, &run, &g, HUMAN_ID);
    let at = |t: &str| mine.iter().position(|m| m.contains(t)).unwrap_or_else(|| panic!("{t}: {mine:?}"));
    assert_eq!(at("The second bell"), at("Two hard knocks come through the iron pipe.") + 1);
    assert!(!mine.iter().any(|m| m.contains("hree") || m.contains("Vex") || m.contains("patrol")), "nothing says that one is missing: {mine:?}");
    // The person knocks back what they heard. No bell this time: Vex hears both, sees the mistake and signals again.
    act(e, &run, &g, ActionKind::Knock, json!({"target": "iron pipe", "count": 2}));
    drain(e, &run).await;
    assert!(heard(e, &run, &g, "bell_vex", "Two hard knocks") && heard(e, &run, &g, HUMAN_ID, "Three hard knocks come through the iron pipe."));
    // The operator can look up what really happened.
    let log = e.story_view(&run, &g).unwrap()["sounds"].clone();
    let first = log.as_array().unwrap().iter().filter(|s| s["by"] == "bell_vex" && s["sound"].as_str().unwrap().contains("knock")).last().unwrap().clone();
    assert_eq!(first["sound"], "three knocks on the iron pipe; second bell covers the last one");
    assert!(first["heard"].as_array().unwrap().iter().any(|h| h["who"] == HUMAN_ID && h["as"].as_str().unwrap().starts_with("Two hard knocks")));
}

#[test]
fn sound_fades_with_distance_and_names_no_unknown_place() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    // Two rooms from the library to the courtyard, one to the stairwell.
    place(e, &run, &g, "bell_arin", "stairwell");
    does(e, &run, &g, "bell_mira", ActionKind::Speak, json!({}), Some("The passenger is in the skiff."));
    does(e, &run, &g, "bell_mira", ActionKind::Speak, json!({}), Some("I said the skiff."));
    let voices = "You hear voices from the Library, too low to make out.";
    assert_eq!(told(e, &run, &g, "bell_arin").iter().filter(|t| *t == voices).count(), 1, "once per beat");
    assert!(told(e, &run, &g, HUMAN_ID).is_empty() && told(e, &run, &g, "bell_vex").is_empty());
    does(e, &run, &g, "bell_mira", ActionKind::Shout, json!({}), Some("Keep it shut!"));
    assert!(heard(e, &run, &g, "bell_arin", "From the Library you hear Mira shout: “Keep it shut!”"));
    assert!(heard(e, &run, &g, HUMAN_ID, "Someone shouts far off, from the Stairwell. You can’t make out the words."));
    assert!(!heard(e, &run, &g, HUMAN_ID, "Mira") && !heard(e, &run, &g, HUMAN_ID, "Keep it shut"));
    does(e, &run, &g, "bell_arin", ActionKind::Look, json!({}), None);
    // A knock on something ordinary reaches the next room only.
    does(e, &run, &g, "bell_mira", ActionKind::Knock, json!({"target": "river_map", "count": "1"}), None);
    assert!(heard(e, &run, &g, "bell_arin", "You hear one knock from the Library.") && !heard(e, &run, &g, HUMAN_ID, "knock"));
    // None of it is repeated in the prompt by the bare records behind it.
    let p = e.read(|c| context::build(c, &run, "bell_arin", &g, None)).unwrap().messages[1].content.clone();
    assert_eq!(p.matches("one knock").count(), 1);
    assert!(!p.contains("[YOU HEARD]") && !p.contains("The passenger is in the skiff"));
    let bad = |a: Value| does(e, &run, &g, "bell_mira", ActionKind::Knock, a, None);
    assert_eq!(bad(json!({"target": "river_map", "count": 0})).reason_code, ReasonCode::InvalidSchema);
    assert_eq!(bad(json!({"target": "river_map", "count": 40})).reason_code, ReasonCode::InvalidSchema);
    assert_eq!(bad(json!({"target": "gate_wheel"})).reason_code, ReasonCode::TargetUnknown, "it is somewhere else");
    place(e, &run, &g, "bell_arin", "library");
    assert_eq!(bad(json!({"target": "Arin"})).reason_code, ReasonCode::WorldRuleDenied);
}

#[test]
fn a_hidden_passage_isnt_given_away_by_a_sound_and_a_locked_door_muffles() {
    let env = engine();
    let run = env.e.first_run("DEMO").unwrap();
    let g = env.e.create_story(&run, scenarios::KEEP, "keep").unwrap();
    let e = &env.e;
    place(e, &run, &g, "mira", "crypt");
    place(e, &run, &g, HUMAN_ID, "cellar");
    let shout = |t: &str| does(e, &run, &g, "mira", ActionKind::Shout, json!({}), Some(t));
    shout("Over here!");
    assert!(heard(e, &run, &g, HUMAN_ID, "Someone shouts far off, from somewhere behind the wall."), "locked: like two rooms");
    e.tx(|c| Ok(c.execute("UPDATE world_entities SET state='UNLOCKED' WHERE run_id=?1 AND id='crypt_door'", [&run])?)).unwrap();
    shout("Behind the stones!");
    assert!(heard(e, &run, &g, HUMAN_ID, "From somewhere behind the wall you hear Mira shout: “Behind the stones!”"));
    assert!(!told(e, &run, &g, HUMAN_ID).iter().any(|t| t.contains("Crypt")));
}

#[test]
fn a_whisper_is_noticed_but_not_what_it_says_and_never_the_persons() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    for a in ["bell_vex", HUMAN_ID] {
        place(e, &run, &g, a, "library");
    }
    does(e, &run, &g, "bell_mira", ActionKind::Whisper, json!({"to": "Arin"}), Some("Don't trust Vex."));
    assert_eq!(told(e, &run, &g, "bell_vex"), ["Mira whispers something to Arin."]);
    assert!(!heard(e, &run, &g, "bell_arin", "whispers something"));
    does(e, &run, &g, "bell_mira", ActionKind::Whisper, json!({"to": HUMAN_ID}), Some("Only for you."));
    act(e, &run, &g, ActionKind::Look, json!({}));
    let mut r = json!({"to": "Arin"}).as_object().unwrap().clone();
    e.human_action(&run, &g, ActionKind::Whisper, std::mem::take(&mut r), Some("Only for Arin.".into())).unwrap();
    assert_eq!(told(e, &run, &g, "bell_vex").len(), 1, "a private message isn't mentioned to anyone");
}

#[tokio::test]
async fn the_third_bell_locks_the_wheel_and_shows_what_came_of_it() {
    for (raise, here, there) in [(true, "Two wakes cross", "turns to follow"), (false, "a small hand reaches up", "glides past the shut gate")] {
        let env = engine();
        let (run, g) = bell(&env);
        let e = &env.e;
        if raise {
            let r = act(e, &run, &g, ActionKind::Use, json!({"target": "gate_wheel", "to": "Open"}));
            assert!(r.accepted, "{r:?}");
            assert!(!heard(e, &run, &g, "bell_vex", "You hear heavy chains"), "what is seen isn't also a mere noise");
            assert!(!told(e, &run, &g, "bell_vex").iter().any(|t| t.contains("heavy chains")) && !heard(e, &run, &g, "bell_mira", "chains"));
            assert!(heard(e, &run, &g, HUMAN_ID, "works the gate wheel. The chains grind, and the river gate rises"));
            assert!(heard(e, &run, &g, "bell_vex", "From here you see it: The chains grind, and the river gate rises"));
            drain(e, &run).await;
        }
        // Reading and looking take no time.
        act(e, &run, &g, ActionKind::Inspect, json!({"target": "brass_plate"}));
        act(e, &run, &g, ActionKind::Look, json!({}));
        assert!(!state(e, &run, &g).open);
        while !state(e, &run, &g).ended {
            act(e, &run, &g, ActionKind::Wait, json!({}));
            drain(e, &run).await;
        }
        let s = state(e, &run, &g);
        assert_eq!((s.minute, s.open, s.last_words), (30, false, true));
        let mine = told(e, &run, &g, HUMAN_ID);
        let bell = mine.iter().position(|m| m.starts_with("The third bell rings.")).unwrap();
        assert!(mine[bell + 1].contains(here), "{mine:?}");
        assert!(heard(e, &run, &g, "bell_vex", there) && !heard(e, &run, &g, "bell_arin", here) && !heard(e, &run, &g, HUMAN_ID, there));
        let r = act(e, &run, &g, ActionKind::Use, json!({"target": "gate_wheel"}));
        assert!(!r.accepted && r.detail.unwrap().contains("the tide holds the gate wheel"));
        // Time stands still now, and people can still talk.
        e.post_human(&run, &g, "It is done.", AudienceScope::RoomMembers, vec![], vec![]).unwrap();
        drain(e, &run).await;
        assert_eq!((state(e, &run, &g).minute, state(e, &run, &g).open), (30, false));
        assert_eq!(mine.iter().filter(|m| m.contains("third bell")).count(), 1);
    }
}

#[tokio::test]
async fn while_the_others_act_you_can_talk_but_not_do_more() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    place(e, &run, &g, "bell_mira", "courtyard");
    e.post_human(&run, &g, "@Mira what do you know about the plate?", AudienceScope::RoomMembers, vec![], vec![]).unwrap();
    // Mira was spoken to, so that is her turn in this beat.
    assert_eq!(count(e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='QUEUED' AND agent_id='bell_mira'", &run), 1);
    assert_eq!(count(e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='QUEUED' AND agent_id LIKE 'bell_%'", &run), 3);
    let no = |a, v: Value| e.human_action(&run, &g, a, v.as_object().unwrap().clone(), None).unwrap_err().to_string();
    assert!(no(ActionKind::Knock, json!({"target": "iron pipe"})).contains("still taking their turn"));
    assert!(no(ActionKind::Wait, json!({})).contains("still taking their turn") && e.story_tick(&run, &g).is_err());
    assert!(act(e, &run, &g, ActionKind::Inspect, json!({"target": "brass_plate"})).accepted);
    e.post_human(&run, &g, "Take your time.", AudienceScope::RoomMembers, vec![], vec![]).unwrap();
    drain(e, &run).await;
    assert_eq!(state(e, &run, &g).minute, 5, "one beat, not two");
    // A refused action takes no time.
    assert!(!act(e, &run, &g, ActionKind::Move, json!({"to": "library"})).accepted);
    assert!(!state(e, &run, &g).open);
    // With nobody left to act, the minutes pass at once.
    quiet(e, &run, &g);
    act(e, &run, &g, ActionKind::Wait, json!({}));
    drain(e, &run).await;
    assert_eq!(state(e, &run, &g).minute, 10);
}

#[tokio::test]
async fn a_stopped_turn_doesnt_stop_the_clock_and_a_restart_keeps_it() {
    let env = engine();
    let (run, g) = bell(&env);
    act(&env.e, &run, &g, ActionKind::Wait, json!({}));
    env.e.tx(|c| roomlab_core::scheduler::cancel_queued(c, &run, "test")).unwrap();
    let dir = env.dir.path().to_path_buf();
    drop(env.e);
    let e = Engine::open_temp(&dir).unwrap();
    assert!(state(&e, &run, &g).open);
    drain(&e, &run).await;
    assert_eq!((state(&e, &run, &g).minute, state(&e, &run, &g).open), (5, false));
    // A fork goes on from the same minute, apart from the original.
    let f = e.tx(|c| roomlab_core::experiments::fork_run(c, &run, "fork")).unwrap();
    minute(&e, &run, &g, 20);
    assert_eq!(state(&e, &f, &g).minute, 5);
}

#[tokio::test]
async fn a_knock_in_the_last_turn_doesnt_bring_the_end_forward() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    minute(e, &run, &g, 25);
    e.tx(|c| clock::save(c, &run, &world::world_id_for_room(&g), &clock::State { done: vec!["patrol".into(), "second_bell".into(), "patrol_waits".into()], minute: 25, ..Default::default() })).unwrap();
    act(e, &run, &g, ActionKind::Knock, json!({"target": "iron pipe", "count": 1}));
    let vex = told(e, &run, &g, "bell_vex");
    assert!(vex.iter().any(|t| t.contains("One hard knock")) && !vex.iter().any(|t| t.contains("third bell")), "{vex:?}");
    assert!(!state(e, &run, &g).ended);
    drain(e, &run).await;
    let s = state(e, &run, &g);
    assert!(s.ended && s.last_words && !s.open, "{s:?}");
    assert_eq!(told(e, &run, &g, "bell_vex").iter().filter(|t| t.contains("third bell")).count(), 1);
}

#[test]
fn characters_are_told_the_time_the_deadline_and_how_to_act() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    let rules = |who: &str| e.read(|c| context::build(c, &run, who, &g, None)).unwrap().segments.into_iter().find(|s| s.label == "ROOM RULES").unwrap().text;
    let r = rules("bell_vex");
    assert!(r.contains("Time: 23:30.") && r.contains("At the third bell the tide locks the gate wheel until dawn. That is in 30 minutes: this turn and 5 more."), "{r}");
    assert!(!r.contains("patrol") && !r.contains("second bell"), "what is coming isn't told");
    minute(e, &run, &g, 25);
    assert!(rules("bell_vex").contains("Time: 23:55.") && rules("bell_vex").contains("this turn is your last before it"));
    minute(e, &run, &g, 35);
    assert!(rules("bell_vex").contains("Time: 00:05."));
    // What can be set is shown where it is, with its state.
    place(e, &run, &g, "bell_mira", "courtyard");
    assert!(rules("bell_mira").contains("gate wheel [gate_wheel] (shut) (settings: raised, shut)"));
    let sys = e.read(|c| context::build(c, &run, "bell_vex", &g, None)).unwrap().messages[0].content.clone();
    assert!(sys.contains("KNOCK, SHOUT") && !sys.contains("bell_arin"));
    // A rule only some know is kept from the rest, in the prompt and on the person's screen.
    e.tx(|c| {
        let mut spec = scenarios::story("third_bell")?;
        spec.clock.as_mut().unwrap().moments[3].known_by = vec!["bell_vex".into()];
        Ok(c.execute("UPDATE worlds SET spec_json=?2 WHERE run_id=?1", [&run, &serde_json::to_string(&spec)?])?)
    })
    .unwrap();
    assert!(rules("bell_vex").contains("the tide locks") && !rules("bell_mira").contains("the tide locks"));
    let shown = |e: &Engine| e.story_view(&run, &g).unwrap();
    assert_eq!(shown(e)["clock"]["deadlines"].as_array().unwrap().len(), 1, "the operator sees all");
    e.set_view_role(None, ViewRole::Participant, false).unwrap();
    let v = shown(e);
    assert!(v["clock"]["deadlines"].as_array().unwrap().is_empty() && v.get("sounds").is_none() && v.get("truth").is_none());
    assert!(v["brief"].as_str().unwrap().starts_with("You keep the river gate."));
    // Chat rooms know nothing of knocking.
    let commons = e.read(|c| Ok(room::list_rooms(c, &run)?.into_iter().find(|r| r.kind == RoomKind::Commons).unwrap().id)).unwrap();
    let p = e.read(|c| context::build(c, &run, "lumen", &commons, None)).unwrap().messages[0].content.clone();
    assert!(!p.contains("KNOCK") && !p.contains("SHOUT"));
}

#[test]
fn the_cast_plays_with_the_model_and_the_keep_stays_scripted() {
    let env = engine();
    let e = &env.e;
    let run = e.first_run("DEMO").unwrap();
    point_provider_at(e, "http://127.0.0.1:9/v1", "stub-model");
    let g = e.create_story(&run, "third_bell", "one").unwrap();
    let kinds = |g: &str| e.read(|c| room::members(c, &run, g)).unwrap().into_iter().filter(|m| m.kind == "AGENT").map(|m| (m.agent_id, m.cognition)).collect::<Vec<_>>();
    assert_eq!(kinds(&g).len(), 3);
    assert!(kinds(&g).iter().all(|k| k.1 == "L2_AGENTIC"));
    let keep = e.create_story(&run, scenarios::KEEP, "keep").unwrap();
    assert!(kinds(&keep).iter().all(|k| k.1 == "L0_SCRIPTED"));
    // Playing again brings in the same three, at the start of a new night.
    minute(e, &run, &g, 20);
    let again = e.create_story(&run, "third_bell", "two").unwrap();
    assert_eq!((kinds(&again), state(e, &run, &again).minute), (kinds(&g), 0));
    assert!(e.create_story(&run, "nowhere", "x").is_err());
}

#[test]
fn a_world_file_with_a_broken_clock_is_refused() {
    let good = scenarios::story("third_bell").unwrap();
    assert!(world::validate_spec(&good).is_ok());
    let broken = |f: &dyn Fn(&mut WorldSpec)| {
        let mut s = good.clone();
        f(&mut s);
        world::validate_spec(&s).is_err()
    };
    assert!(broken(&|s| s.clock.as_mut().unwrap().start = "25:00".into()));
    assert!(broken(&|s| s.clock.as_mut().unwrap().minutes_per_turn = 0));
    assert!(broken(&|s| s.clock.as_mut().unwrap().moments[0].location = Some("moon".into())));
    assert!(broken(&|s| s.clock.as_mut().unwrap().moments[1].id = "patrol".into()));
    assert!(broken(&|s| s.clock.as_mut().unwrap().moments[3].locks[0].object = "door".into()));
    assert!(broken(&|s| s.outcomes[0].state = "ajar".into()));
    assert!(broken(&|s| s.objects[0].state = "ajar".into()));
    assert!(broken(&|s| s.objects[2].carries_to = vec!["moon".into()]));
}

#[test]
fn what_a_model_says_while_acting_is_heard_but_never_from_a_private_turn() {
    let env = engine();
    let e = &env.e;
    let run = e.first_run("DEMO").unwrap();
    point_provider_at(e, "http://127.0.0.1:9/v1", "stub-model");
    let g = e.create_story(&run, "third_bell", "one").unwrap();
    does(e, &run, &g, "bell_mira", ActionKind::Move, json!({"to": "Stairwell [stairwell]"}), Some("I forgot the gatekeeper!"));
    let arin = told(e, &run, &g, "bell_arin");
    assert_eq!(arin, ["I forgot the gatekeeper!", "Mira leaves Library toward Stairwell."], "said before leaving, to those who were there");
    // A refused action isn't talked about either.
    assert!(!does(e, &run, &g, "bell_mira", ActionKind::Move, json!({"to": "stairwell"}), Some("Off to the stairwell.")).accepted);
    assert!(!heard(e, &run, &g, "bell_mira", "Off to the stairwell."));
    // Staying silent is silent.
    does(e, &run, &g, "bell_arin", ActionKind::NoOp, json!({}), Some("I had better not mention it."));
    assert!(!heard(e, &run, &g, "bell_arin", "had better not"));
    // In a private conversation the words would tell others about it.
    place(e, &run, &g, "bell_mira", "courtyard");
    place(e, &run, &g, "bell_arin", "courtyard");
    let mut r = new_request(&run, "bell_mira", 0, ActionKind::Inspect);
    r.args = json!({"target": "brass_plate", "text": "The passenger is in the skiff."}).as_object().unwrap().clone();
    r.message_text = Some("The passenger is in the skiff.".into());
    assert!(e.submit_action(&run, &r, &ActionContext { room_id: g.clone(), private_with: Some(HUMAN_ID.into()), ..Default::default() }).unwrap().accepted);
    assert!(!heard(e, &run, &g, "bell_arin", "The passenger is in the skiff."));
}

#[test]
fn things_go_by_the_names_the_prompt_gives_them() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    let vex = |a, v: Value| does(e, &run, &g, "bell_vex", a, v, None);
    assert!(vex(ActionKind::Knock, json!({"target": "iron pipe [pipe_wall]", "count": 1})).accepted);
    // What is in sight or part of the view can be looked at, and what isn't stays unknown.
    assert!(vex(ActionKind::Inspect, json!({"target": "gate wheel (shut)"})).accepted && vex(ActionKind::Inspect, json!({"target": "the river"})).accepted);
    assert!(heard(e, &run, &g, "bell_vex", "From here you can see the gate wheel. It is shut."));
    let r = vex(ActionKind::Inspect, json!({"target": "river map"}));
    assert_eq!((r.accepted, r.reason_code), (false, ReasonCode::TargetUnknown));
    assert_eq!(vex(ActionKind::Use, json!({"target": "gate_wheel", "to": "raised"})).reason_code, ReasonCode::TargetUnknown, "seen, but out of reach");
    let rules = |who: &str| e.read(|c| context::build(c, &run, who, &g, None)).unwrap().segments.into_iter().find(|s| s.label == "ROOM RULES").unwrap().text;
    assert!(rules("bell_vex").contains("In sight from here: gate wheel (shut)."));
    // What was read is there without reading it again.
    does(e, &run, &g, "bell_arin", ActionKind::Inspect, json!({"target": "river_map"}), None);
    assert!(rules("bell_arin").contains("river map [river_map] (you looked at it: An old map of the river.") && !rules("bell_mira").contains("you looked at it"));
    place(e, &run, &g, "bell_mira", "courtyard");
    assert!(rules("bell_mira").contains("Present: Human (the gatekeeper)."));
    let r = does(e, &run, &g, "bell_mira", ActionKind::Whisper, json!({"to": "Human (the gatekeeper)"}), Some("Three means danger."));
    assert!(r.accepted, "{r:?}");
}

#[test]
fn the_bell_waits_for_the_signal_but_only_for_that_one() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    let three = |who: &str| does(e, &run, &g, who, ActionKind::Knock, json!({"target": "iron pipe", "count": 3}), None);
    three("bell_vex");
    assert!(heard(e, &run, &g, HUMAN_ID, "Three hard knocks"), "too early for the bell");
    minute(e, &run, &g, 15);
    act(e, &run, &g, ActionKind::Knock, json!({"target": "iron pipe", "count": 3}));
    assert!(heard(e, &run, &g, "bell_vex", "Three hard knocks") && !heard(e, &run, &g, HUMAN_ID, "second bell"));
    three("bell_vex");
    assert!(heard(e, &run, &g, HUMAN_ID, "Two hard knocks") && heard(e, &run, &g, HUMAN_ID, "The second bell"));
    three("bell_vex");
    assert_eq!(told(e, &run, &g, HUMAN_ID).iter().filter(|t| t.starts_with("Three hard knocks")).count(), 2, "it rings once");
}

#[tokio::test]
async fn a_turn_starts_with_what_is_new() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    let trigger = |e: &Engine| {
        let j = e.read(|c| {
            let (id, ev): (String, String) = c.query_row("SELECT job_id, trigger_event_id FROM jobs WHERE run_id=?1 AND agent_id='bell_vex' AND status='QUEUED'", [&run], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(roomlab_core::scheduler::Job { job_id: id, run_id: run.clone(), agent_id: "bell_vex".into(), room_id: g.clone(), trigger_event_id: ev, trigger_message_id: None, observation_cursor: 0, revision: 1, priority: 0, token_ceiling: 200, chain_depth: 0, reason: clock::TURN.into(), private_with: None, merged: vec![], enqueued_seq: 0, enqueued_wall_ms: 0, deadline_wall_ms: 0, blind_since: None })
        }).unwrap();
        e.read(|c| context::build(c, &run, "bell_vex", &g, Some(&j))).unwrap().segments.last().unwrap().text.clone()
    };
    act(e, &run, &g, ActionKind::Wait, json!({}));
    assert!(!trigger(e).contains("New since"), "nothing has happened yet: {}", trigger(e));
    drain(e, &run).await;
    act(e, &run, &g, ActionKind::Use, json!({"target": "gate_wheel", "to": "raised"}));
    let t = trigger(e);
    assert!(t.contains("New since your last turn:\n- From here you see it: The chains grind, and the river gate rises out of the water.\n"), "{t}");
    drain(e, &run).await;
    // What came of its own turn is known, and only the news is listed.
    act(e, &run, &g, ActionKind::Wait, json!({}));
    let t = trigger(e);
    assert!(t.contains("- Across the water a patrol boat") && !t.contains("chains"), "{t}");
}

#[tokio::test]
async fn a_character_gets_a_second_try_and_doesnt_repeat_itself() {
    let env = engine();
    let e = &env.e;
    let run = e.first_run("DEMO").unwrap();
    let turn = |a: &str, to: &str, t: &str| json!({"action": a, "args": {"to": to}, "message_text": t}).to_string();
    let line = "Vex and I added a signal to the map today.";
    let stub = start_stub(vec![turn("MOVE", "library", "To the library!"), turn("SPEAK", "", line), turn("SPEAK", "", line), turn("MOVE", "stairwell", line)], 0).await;
    point_provider_at(e, &stub.base_url, "stub-model");
    let g = e.create_story(&run, "third_bell", "one").unwrap();
    e.tx(|c| ["bell_vex", "bell_arin"].iter().try_for_each(|a| room::remove_member(c, &run, &g, a))).unwrap();
    act(e, &run, &g, ActionKind::Wait, json!({}));
    drain(e, &run).await;
    assert!(heard(e, &run, &g, "bell_mira", line) && !heard(e, &run, &g, "bell_mira", "To the library!"), "already there, so asked again");
    act(e, &run, &g, ActionKind::Wait, json!({}));
    drain(e, &run).await;
    assert_eq!(told(e, &run, &g, "bell_mira").iter().filter(|t| *t == line).count(), 1, "the same words aren't said twice");
    assert_eq!(e.read(|c| world::char_location(c, &run, &world::world_id_for_room(&g), "bell_mira")).unwrap().as_deref(), Some("stairwell"));
}

#[test]
fn heavy_things_are_heard_next_door() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    place(e, &run, &g, "bell_mira", "stairwell");
    act(e, &run, &g, ActionKind::Use, json!({"target": "gate_wheel", "to": "raised"}));
    assert_eq!(told(e, &run, &g, "bell_mira"), ["You hear heavy chains grinding from the Courtyard."]);
}

#[test]
fn only_the_operator_sees_who_else_heard_and_which_model_spoke_is_kept() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    place(e, &run, &g, "bell_mira", "stairwell");
    let mut r = new_request(&run, "bell_mira", 0, ActionKind::Speak);
    r.message_text = Some("Hello?".into());
    e.submit_action(&run, &r, &ActionContext { room_id: g.clone(), model_id: Some("gemma".into()), ..Default::default() }).unwrap();
    let list = |who: Option<&str>| e.read(|c| roomlab_core::comms::list_messages(c, &run, &g, who, 50)).unwrap();
    let all = list(None);
    assert_eq!(all.iter().find(|m| m.record.text == "Hello?").unwrap().record.model_id.as_deref(), Some("gemma"));
    let voices = |l: Vec<roomlab_core::comms::MessageView>| l.into_iter().find(|m| m.record.text.contains("voices")).unwrap();
    assert_eq!(voices(all).recipient_names.len(), 3);
    let mine = voices(list(Some(HUMAN_ID)));
    assert_eq!((mine.recipient_names, mine.record.recipient_ids), (vec!["Human".to_string()], vec![HUMAN_ID.to_string()]));
    // Someone who can knock in a story still can't in a chat.
    let commons = e.read(|c| Ok(room::list_rooms(c, &run)?.into_iter().find(|r| r.kind == RoomKind::Commons).unwrap().id)).unwrap();
    e.tx(|c| room::add_member(c, &run, &commons, "bell_vex", "member", "ROOM")).unwrap();
    let p = e.read(|c| context::build(c, &run, "bell_vex", &commons, None)).unwrap().messages[0].content.clone();
    assert!(p.contains("MOVE") && !p.contains("KNOCK") && !p.contains("SHOUT"));
}

#[tokio::test]
async fn what_is_being_written_in_a_story_isnt_shown_to_the_player() {
    let env = engine();
    let e = &env.e;
    let run = e.first_run("DEMO").unwrap();
    let stub = start_stub(vec![json!({"action": "SPEAK", "message_text": "The patrol is right below me."}).to_string()], 1).await;
    point_provider_at(e, &stub.base_url, "stub-model");
    let g = e.create_story(&run, "third_bell", "one").unwrap();
    act(e, &run, &g, ActionKind::Wait, json!({}));
    let mut seen = vec![];
    let mut sink = |d: roomlab_core::runner::DraftUpdate| seen.push(d);
    e.process_next(&run, &mut sink).await.unwrap();
    assert!(seen.iter().any(|d| d.text.contains("patrol")) && seen.last().unwrap().done);
    assert!(seen.iter().all(|d| d.may_be_watched(ViewRole::Operator)));
    assert!(seen.iter().filter(|d| d.may_be_watched(ViewRole::Participant)).all(|d| d.done && !d.text.contains("patrol")));
    assert!(!heard(e, &run, &g, HUMAN_ID, "patrol"));
}

#[test]
fn a_player_cannot_look_up_what_drives_a_character() {
    let env = engine();
    let (run, g) = bell(&env);
    let e = &env.e;
    act(e, &run, &g, ActionKind::Wait, json!({}));
    let looked = |who: &str| serde_json::to_string(&e.agent_inspector(&run, who).unwrap()).unwrap();
    assert!(looked("bell_vex").contains("Three knocks") && looked("bell_mira").contains("passenger"));
    e.set_view_role(Some(&run), ViewRole::Participant, false).unwrap();
    for who in ["bell_vex", "bell_arin", "bell_mira"] {
        let (seen, full) = (e.agent_inspector(&run, who).unwrap(), e.read(|c| agent::get_profile(c, &run, who)).unwrap());
        assert_eq!((&seen.profile.display_name, &seen.profile.character.role), (&full.display_name, &full.character.role));
        let all = serde_json::to_string(&seen).unwrap();
        for secret in [&full.persona, &full.directive, &full.character.motivation_core] {
            assert!(!secret.is_empty() && !all.contains(secret.as_str()), "{who}: {secret}");
        }
        assert!(!all.contains("knock") && !all.contains("passenger") && !all.contains("patrol"), "{all}");
        assert!(seen.recent_jobs.is_empty() && seen.turn_outcomes.is_empty() && seen.prompt_preview.is_none() && seen.resources.is_empty());
    }
    // Your own profile is yours.
    assert_eq!(e.agent_inspector(&run, HUMAN_ID).unwrap().profile, e.read(|c| agent::get_profile(c, &run, HUMAN_ID)).unwrap());
}
