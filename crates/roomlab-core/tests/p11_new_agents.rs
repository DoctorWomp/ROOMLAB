//! Agents a person makes: they are in the room they were made for, and no name is lost.
mod common;
use common::*;
use roomlab_core::agent;
use roomlab_core::contracts::*;

fn made(name: &str) -> AgentProfile {
    let mut p = agent::profile_from_seed(&roomlab_core::scenarios::seed("agent_x").unwrap());
    (p.agent_id, p.display_name) = (String::new(), name.into());
    p
}

fn ask(env: &TestEnv, run: &str, room: &str, text: &str) -> MessageRecord {
    env.e.post_human(run, room, text, AudienceScope::RoomMembers, vec![], vec![]).unwrap().record
}

#[test]
fn a_new_agent_is_in_the_room_and_hears_the_next_message() {
    let env = engine();
    let (run, _) = sandbox(&env);
    let room = env.e.create_open_chat(&run, "mine").unwrap();
    let id = env.e.tx(|c| agent::create_in_rooms(c, &run, &made("Agent-S"), &[room.clone()])).unwrap();
    assert_eq!(id, "agent-s");
    assert!(env.e.read(|c| roomlab_core::room::member_ids(c, &run, &room)).unwrap().contains(&id));
    let p = env.e.read(|c| agent::get_profile(c, &run, &id)).unwrap();
    assert_eq!((p.knowledge.private_namespace.as_str(), p.knowledge.readable_mounts.len()), ("agent/agent-s/private", 1));
    ask(&env, &run, &room, "@Agent-S are you here?");
    assert_eq!(count(&env.e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND agent_id='agent-s' AND status='QUEUED'", &run), 1);
}

#[test]
fn a_deleted_agents_name_is_free_again_but_a_living_ones_is_not() {
    let env = engine();
    let (run, room) = sandbox(&env);
    let make = |name: &str| env.e.tx(|c| agent::create_in_rooms(c, &run, &made(name), &[room.clone()]));
    assert_eq!(make("Nova").unwrap(), "nova");
    assert!(make(" nova ").unwrap_err().to_string().contains("already someone called Nova"));
    env.e.tx(|c| agent::delete_agent(c, &run, "nova")).unwrap();
    assert_eq!(make("Nova").unwrap(), "nova_2", "a different agent");
    assert!(env.e.tx(|c| agent::join_room(c, &run, &room, "nova")).is_err(), "the deleted one stays away");
    assert_eq!(make("アリス").unwrap(), "agent");
    assert_eq!(make("Zoë & Max!").unwrap(), "zo_max");
    let long = make(&"x".repeat(40)).unwrap();
    assert_eq!(long.len(), 40);
}

#[test]
fn an_agent_in_no_room_can_be_added_and_a_story_keeps_its_cast() {
    let env = engine();
    let (run, room) = sandbox(&env);
    let story = env.e.create_room_from_template(&run, RoomKind::Story, "keep").unwrap();
    let id = env.e.tx(|c| agent::create_in_rooms(c, &run, &made("Agent-K"), &[])).unwrap();
    env.e.tx(|c| agent::join_room(c, &run, &room, &id)).unwrap();
    assert!(env.e.read(|c| roomlab_core::room::member_ids(c, &run, &room)).unwrap().contains(&id));
    assert!(env.e.tx(|c| agent::join_room(c, &run, &story, &id)).unwrap_err().to_string().contains("fixed cast"));
    // All or nothing: a room that can't take it leaves no agent behind.
    assert!(env.e.tx(|c| agent::create_in_rooms(c, &run, &made("Ghost"), &[story.clone()])).is_err());
    assert!(!env.e.read(|c| agent::list_agents(c, &run)).unwrap().iter().any(|a| a.display_name == "Ghost"));
}
