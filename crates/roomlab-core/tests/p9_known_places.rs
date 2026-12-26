//! P9: in a Story room you only learn of places by seeing them.
mod common;
use common::*;

use roomlab_core::contracts::*;
use roomlab_core::{room, world, Engine, ViewRole};
use serde_json::{json, Value};

fn act(e: &Engine, run: &str, room: &str, a: ActionKind, args: Value) -> ActionResult {
    e.human_action(run, room, a, serde_json::from_value(args).unwrap(), None).unwrap()
}

fn story(env: &TestEnv) -> (String, String) {
    env.e.first_run("DEMO").unwrap();
    let run = env.e.start_scenario("S003_HIDDEN_PASSAGE", false).unwrap();
    let room = env.e.read(|c| Ok(room::list_rooms(c, &run)?[0].id.clone())).unwrap();
    (run, room)
}

fn places(e: &Engine, run: &str, room: &str) -> Vec<String> {
    let v = e.story_view(run, room).unwrap();
    let mut p: Vec<String> = v["locations"].as_array().unwrap().iter().map(|l| l[0].as_str().unwrap().to_string()).collect();
    p.sort();
    p
}

#[test]
fn a_participant_only_gets_places_seen_so_far() {
    let env = engine();
    let (run, r) = story(&env);
    let e = &env.e;
    assert_eq!(places(e, &run, &r).len(), 5, "the operator sees the whole map");
    e.set_view_role(Some(&run), ViewRole::Participant, false).unwrap();
    assert_eq!(places(e, &run, &r), ["courtyard", "great_hall"]);
    let mv = |to: &str| assert!(act(e, &run, &r, ActionKind::Move, json!({"to": to})).accepted);
    mv("great_hall");
    mv("courtyard");
    assert_eq!(places(e, &run, &r), ["cellar", "courtyard", "great_hall", "library"], "what you saw stays on the map");
    mv("great_hall");
    mv("cellar");
    let all = e.story_view(&run, &r).unwrap().to_string().to_lowercase();
    assert!(!all.contains("crypt"), "nothing about the hidden place: {all}");

    // Found by searching, it is on the map, also after leaving.
    for _ in 0..40 {
        act(e, &run, &r, ActionKind::Inspect, json!({"target": "room"}));
        if places(e, &run, &r).contains(&"crypt".to_string()) {
            break;
        }
    }
    mv("great_hall");
    assert!(places(e, &run, &r).contains(&"crypt".to_string()));
    let way = e.story_view(&run, &r).unwrap()["ways"].as_array().unwrap().iter().any(|w| w["to"] == "crypt" && w["hidden"] == true);
    assert!(way, "with the way there");
}

#[test]
fn what_someone_else_knows_is_not_on_your_map() {
    let env = engine();
    let (run, r) = story(&env);
    let of = |who: &str| {
        env.e.read(|c| {
            let w = world::world_for_room(c, &run, &r)?;
            Ok(world::known_map(c, &run, &w.world_id, who)?.places.into_iter().map(|p| p.0).collect::<Vec<_>>())
        }).unwrap()
    };
    // Mira looks around, which is recorded for Mira alone.
    let look = roomlab_core::actions::new_request(&run, "mira", 0, ActionKind::Look);
    assert!(env.e.submit_action(&run, &look, &roomlab_core::actions::ActionContext { room_id: r.clone(), ..Default::default() }).unwrap().accepted);
    assert_eq!(of("human_01"), ["courtyard", "great_hall"]);
    assert_eq!(of("mira"), ["library", "great_hall"]);
}

#[test]
fn guessing_a_name_does_not_tell_whether_it_exists() {
    let env = engine();
    let (run, r) = story(&env);
    let same = |a: ActionKind, key: &str, real: &str, made_up: &str| {
        let x = act(&env.e, &run, &r, a, json!({key: real}));
        let y = act(&env.e, &run, &r, a, json!({key: made_up}));
        assert!(!x.accepted && !y.accepted);
        assert_eq!(x.reason_code, y.reason_code);
        assert_eq!(x.detail.unwrap().replace(real, "?"), y.detail.unwrap().replace(made_up, "?"));
    };
    same(ActionKind::Move, "to", "crypt", "kitchen");
    act(&env.e, &run, &r, ActionKind::Move, json!({"to": "great_hall"}));
    act(&env.e, &run, &r, ActionKind::Move, json!({"to": "cellar"}));
    same(ActionKind::Inspect, "target", "crypt door", "trap door");
    same(ActionKind::Move, "to", "crypt", "kitchen");
}

#[test]
fn a_familiar_is_only_sent_to_places_its_summoner_knows() {
    let env = engine();
    let (run, r) = story(&env);
    let summon = |to: &str| {
        let mut req = roomlab_core::actions::new_request(&run, "arin", 0, ActionKind::Summon);
        req.args.insert("name".into(), json!("Ash"));
        req.args.insert("target".into(), json!(to));
        env.e.submit_action(&run, &req, &roomlab_core::actions::ActionContext { room_id: r.clone(), ..Default::default() }).unwrap()
    };
    let (a, b) = (summon("crypt"), summon("kitchen"));
    assert_eq!((a.reason_code, a.detail.unwrap().replace("crypt", "?")), (b.reason_code, b.detail.unwrap().replace("kitchen", "?")));
    assert!(summon("cellar").accepted);
}
