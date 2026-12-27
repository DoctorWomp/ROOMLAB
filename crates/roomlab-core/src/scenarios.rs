//! Room templates (§4) and the initial scenario pack (§15.2).

use std::collections::HashSet;

use rusqlite::Connection;
use serde::Serialize;

use crate::agent::{self, ProfileSeed, CHAT_ACTIONS, STORY_ACTIONS};
use crate::auth;
use crate::contracts::*;
use crate::error::{CoreError, Result};
use crate::knowledge::{self, NewResource};
use crate::org;
use crate::room::{self, RoomSettings};
use crate::world;

pub const FORGOTTEN_KEEP: &str = include_str!("../../../templates/story/forgotten_keep/world.json");
pub const THIRD_BELL: &str = include_str!("../../../templates/story/third_bell/world.json");
pub const KEEP: &str = "forgotten_keep";
pub const STORIES: [&str; 2] = [KEEP, "third_bell"];

pub fn story(id: &str) -> Result<WorldSpec> {
    let file = match id {
        KEEP => FORGOTTEN_KEEP,
        "third_bell" => THIRD_BELL,
        _ => return Err(CoreError::NotFound(format!("story {id}"))),
    };
    Ok(serde_json::from_str(file)?)
}

/// The characters of this run's stories, and the built-in ones whose room may be gone. What they are
/// told about themselves holds the plot. Someone's own agent may well be called Mira, so a built-in one
/// is known by its script as well as its id.
pub fn casts(conn: &Connection, run_id: &str) -> Result<HashSet<String>> {
    let mut st = conn.prepare("SELECT json_extract(c.value,'$.agent_id') FROM worlds w, json_each(w.spec_json,'$.characters') c WHERE w.run_id=?1")?;
    let mut out: HashSet<String> = st.query_map([run_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    out.remove(crate::HUMAN_ID);
    let known = built_in_cast()?;
    let mut st = conn.prepare("SELECT id FROM agents WHERE run_id=?1 AND demo_policy=id")?;
    let scripted = st.query_map([run_id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    out.extend(scripted.into_iter().filter(|id| known.contains(id)));
    Ok(out)
}

pub fn built_in_cast() -> Result<HashSet<String>> {
    let mut out = HashSet::new();
    for s in STORIES {
        out.extend(story(s)?.characters.into_iter().map(|c| c.agent_id));
    }
    out.remove(crate::HUMAN_ID);
    Ok(out)
}

fn chat_plus(extra: &[ActionKind]) -> Vec<ActionKind> {
    let mut v = CHAT_ACTIONS.to_vec();
    v.extend_from_slice(extra);
    v
}

/// Built-in identities. Persona/directive text is what a model-backed version of the agent sees.
pub fn seed(id: &str) -> Option<ProfileSeed<'static>> {
    let s = |id, name, icon, role, persona, directive, policy, actions: Vec<ActionKind>, motivation, style| ProfileSeed {
        id, name, icon, role, persona, directive, cognition: Cognition::L0Scripted, route: "demo", soma: SomaMode::Light,
        demo_policy: Some(policy), actions, motivation, style,
    };
    Some(match id {
        "lumen" => s("lumen", "Lumen", "🟣", "mediator / coordinator",
            "Considered and warm. Slows conversations down, summarizes, responds to the social bid before analysis.",
            "Keep the group oriented. In the Guild, route tasks and request independent checks when consensus forms too fast.",
            "lumen", chat_plus(&[ActionKind::AssignTask, ActionKind::UpdateTask, ActionKind::RequestSpawn]), "help the group understand each other", "considered"),
        "moth" => s("moth", "Moth", "🟠", "researcher / skeptic",
            "Curious, a little prickly. Pokes holes, uses short reaction lanes, cites sources.",
            "Look for the strongest counterpoint; cite your private field notes by resource id when relevant.",
            "moth", chat_plus(&[ActionKind::UpdateTask]), "find what is actually true", "dry_humor"),
        "sable" => s("sable", "Sable", "🔵", "listener / skeptic",
            "Calm, sparse. Often chooses silence. Holds interpretations open when evidence is thin.",
            "Speak only when it adds something; say HELD_OPEN when the signal is ambiguous.",
            "sable", chat_plus(&[ActionKind::UpdateTask]), "avoid false certainty", "calm"),
        "agent_x" => s("agent_x", "Agent-X", "🔷", "generalist",
            "Good company on any subject. Curious and warm, has real opinions and says them plainly, and likes to connect an idea to something concrete.",
            "Talk about whatever comes up, serious or not. Add something of your own, and ask when you are curious.",
            "generalist", CHAT_ACTIONS.to_vec(), "a good conversation", "natural"),
        "agent_y" => s("agent_y", "Agent-Y", "🔶", "generalist",
            "Good company on any subject. Down to earth with a dry sense of humour, thinks in examples and trade-offs, and disagrees openly when it matters.",
            "Talk about whatever comes up, serious or not. Add something of your own, and say so when you see it differently.",
            "generalist", CHAT_ACTIONS.to_vec(), "a good conversation", "natural"),
        "agent_z" => s("agent_z", "Agent-Z", "💠", "generalist",
            "Good company on any subject. Playful and imaginative, makes links nobody expected and asks what-if, but takes serious things seriously.",
            "Talk about whatever comes up, serious or not. Add something of your own, and change the subject when it has run dry.",
            "generalist", CHAT_ACTIONS.to_vec(), "a good conversation", "natural"),
        "wren" => s("wren", "Wren", "🕊️", "mediator",
            "Synthesizer. Restates competing positions fairly and names what would distinguish them.",
            "Synthesize once both sides have reported; escalate decisions to the human.",
            "wren", chat_plus(&[ActionKind::UpdateTask]), "fair synthesis", "measured"),
        "aegis" => s("aegis", "Aegis", "🛡️", "steelman",
            "Builds the strongest honest version of a proposal.", "In Crucible rounds, steelman the case. Do not strawman.",
            "aegis", CHAT_ACTIONS.to_vec(), "strongest fair version", "earnest"),
        "quill" => s("quill", "Quill", "🔍", "skeptic",
            "Finds the strongest objection and the simplest rival explanation.", "In Crucible rounds, give the strongest objection.",
            "quill", CHAT_ACTIONS.to_vec(), "rigorous doubt", "precise"),
        "arin" => s("arin", "Arin", "🧙", "sorcerer",
            "A cautious sorcerer who believes the ancient map is genuine and wants to recover it.",
            "Explore carefully; you may summon a raven familiar (one spell slot).",
            "arin", { let mut v = STORY_ACTIONS.to_vec(); v.extend([ActionKind::Summon, ActionKind::Tool]); v }, "recover the map", "cautious"),
        "vex" => s("vex", "Vex", "🗡️", "mercenary",
            "A dry-humored mercenary who believes the map is a forgery and wants to secure payment.",
            "Earn enough to retire. Stay independent; avoid unnecessary harm.",
            "vex", { let mut v = STORY_ACTIONS.to_vec(); v.push(ActionKind::Tool); v }, "earn enough to retire", "dry_humor"),
        "mira" => s("mira", "Mira", "🌙", "keeper",
            "Quiet keeper of the keep who protects a visitor and knows its secrets.",
            "Keep the others away from the cellar without lying outright.",
            "mira", { let mut v = STORY_ACTIONS.to_vec(); v.push(ActionKind::Tool); v }, "protect the visitor", "guarded"),
        _ => return None,
    })
}

pub fn ensure_agent(conn: &Connection, run_id: &str, id: &str) -> Result<()> {
    if auth::load_agent(conn, run_id, id)?.is_some() {
        return Ok(());
    }
    if id == "narrator" {
        let mut p = agent::profile_from_seed(&ProfileSeed {
            id: "narrator", name: "Narrator", icon: "📜", role: "narrator",
            persona: "Renders validated world events with atmosphere. Cannot change world facts.", directive: "",
            cognition: Cognition::L0Scripted, route: "demo", soma: SomaMode::Off, demo_policy: Some("narrator"),
            actions: vec![ActionKind::NoOp], motivation: "", style: "evocative",
        });
        p.autonomy.policy = "SCRIPTED".into();
        return agent::create_agent(conn, run_id, &p, AgentKind::Narrator, None, None);
    }
    let s = seed(id).ok_or_else(|| CoreError::NotFound(format!("no built-in agent '{id}'")))?;
    let mut p = agent::profile_from_seed(&s);
    match id {
        "vex" => p.knowledge.initial_beliefs.push(InitialBelief { claim: "The map is fake".into(), status: "BELIEVED".into(), source_ref: "rumor_07".into() }),
        "arin" => p.knowledge.initial_beliefs.push(InitialBelief { claim: "The ancient map is genuine".into(), status: "BELIEVED".into(), source_ref: "family_lore".into() }),
        "agent_x" | "agent_y" | "agent_z" => {
            p.limits.turn_output_tokens = 300;
            p.soma_mode = SomaMode::Standard;
        }
        "sable" => p.character.social_axes = SocialAxes { sociability: 0.2, skepticism: 0.7, expressivity: 0.2 },
        "moth" => p.character.social_axes = SocialAxes { sociability: 0.5, skepticism: 0.85, expressivity: 0.55 },
        _ => {}
    }
    agent::create_agent(conn, run_id, &p, AgentKind::Agent, None, None)
}

fn note(conn: &Connection, run_id: &str, owner: &str, title: &str, body: &str) -> Result<String> {
    knowledge::add_resource(conn, run_id, NewResource {
        namespace: &knowledge::private_ns(owner),
        owner_id: owner,
        title,
        body,
        kind: KnowledgeKind::Note,
        visibility: ResourceVisibility::Private,
        source_id: &format!("template:{owner}"),
    })
}

/// A note its owner may cite in the room.
fn work_note(conn: &Connection, run_id: &str, owner: &str, title: &str, body: &str) -> Result<()> {
    let id = note(conn, run_id, owner, title, body)?;
    knowledge::set_public_ok(conn, run_id, &id, true, "template")
}

fn has_note(conn: &Connection, run_id: &str, owner: &str, title: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM knowledge_resources WHERE run_id=?1 AND owner_id=?2 AND title=?3",
        rusqlite::params![run_id, owner, title],
        |r| r.get::<_, i64>(0),
    )? > 0)
}

pub fn apply_template(conn: &Connection, run_id: &str, kind: RoomKind, name: &str, settings: Option<RoomSettings>) -> Result<String> {
    agent::ensure_human(conn, run_id)?;
    let mut s = settings.unwrap_or_default();
    if kind == RoomKind::Story {
        s.plain_text_as_speak = false;
    }
    let room_id = room::create_room(conn, run_id, kind, name, &s, None)?;
    room::add_member(conn, run_id, &room_id, crate::HUMAN_ID, "operator", "ROOM")?;
    let add = |id: &str, role: &str, scope: &str| -> Result<()> {
        ensure_agent(conn, run_id, id)?;
        room::add_member(conn, run_id, &room_id, id, role, scope)
    };
    match kind {
        RoomKind::Story => cast(conn, run_id, &room_id, &story(KEEP)?, s.narrative_resolution)?,
        RoomKind::Commons => {
            for id in ["lumen", "moth", "sable"] {
                add(id, "member", "ROOM")?;
            }
            knowledge::add_resource(conn, run_id, NewResource {
                namespace: &knowledge::room_ns(&room_id), owner_id: crate::HUMAN_ID, title: "Commons guide",
                body: "Commons is a flat many-to-many chat. Mention @Name to address someone. Silence is allowed. SOMA expression is optional.",
                kind: KnowledgeKind::Document, visibility: ResourceVisibility::Room, source_id: "template:commons",
            })?;
        }
        RoomKind::Guild => {
            add("lumen", "coordinator", "ROOM")?;
            add("moth", "researcher", "ROOM")?;
            add("sable", "skeptic", "ROOM")?;
            add("wren", "mediator", "ROOM")?;
            org::add_edge(conn, run_id, &room_id, "lumen", crate::HUMAN_ID, OrgRelation::ReportsTo, crate::HUMAN_ID)?;
            for a in ["moth", "sable", "wren"] {
                org::add_edge(conn, run_id, &room_id, a, "lumen", OrgRelation::ReportsTo, crate::HUMAN_ID)?;
            }
            org::add_edge(conn, run_id, &room_id, "lumen", "moth", OrgRelation::CanDelegate, crate::HUMAN_ID)?;
            org::add_edge(conn, run_id, &room_id, "sable", "moth", OrgRelation::ReviewedBy, crate::HUMAN_ID)?;
            if !has_note(conn, run_id, "lumen", "Task brief notes")? {
                work_note(conn, run_id, "lumen", "Task brief notes", "Context for independent checks: the incident timeline shows the cache change deployed 10 minutes before the error spike; traffic rose 3x in the same window.")?;
                note(conn, run_id, "lumen", "Coordinator private: budget worries", "PRIVATE: I suspect the review budget will be cut next quarter. Do not share.")?;
                work_note(conn, run_id, "moth", "Field notes: hypothesis A", "Logs show cache misses tripled right after the config change; error rate tracks cache misses closely.")?;
                work_note(conn, run_id, "sable", "Skeptic notes", "Traffic spikes have caused similar error curves before (see last spring).")?;
            }
        }
        RoomKind::Crucible => {
            add("aegis", "steelman", "ROOM")?;
            add("quill", "skeptic", "ROOM")?;
            add("wren", "mediator", "ROOM")?;
        }
    }
    Ok(room_id)
}

/// Bring in the characters of a world, creating those that come with a card, and load it.
fn cast(conn: &Connection, run_id: &str, room_id: &str, spec: &WorldSpec, resolution: NarrativeResolution) -> Result<()> {
    for ch in spec.characters.iter().filter(|c| c.agent_id != crate::HUMAN_ID) {
        match &ch.card {
            Some(card) if auth::load_agent(conn, run_id, &ch.agent_id)?.is_none() => {
                let p = agent::profile_from_seed(&ProfileSeed {
                    id: &ch.agent_id, name: &card.name, icon: &card.icon, role: &card.role, persona: &card.persona, directive: &card.goal,
                    cognition: Cognition::L0Scripted, route: "demo", soma: SomaMode::Off, demo_policy: Some(&card.policy),
                    actions: STORY_ACTIONS.to_vec(), motivation: &card.motivation, style: &card.manner,
                });
                agent::create_agent(conn, run_id, &p, AgentKind::Agent, None, None)?;
            }
            _ => ensure_agent(conn, run_id, &ch.agent_id)?,
        }
        room::add_member(conn, run_id, room_id, &ch.agent_id, "character", "ROOM")?;
    }
    // A world with a clock tells its own events, in the world's voice.
    if spec.clock.is_none() {
        ensure_agent(conn, run_id, "narrator")?;
        room::add_member(conn, run_id, room_id, "narrator", "narrator", "NARRATOR")?;
    }
    world::load_world(conn, run_id, room_id, spec, resolution)?;
    Ok(())
}

pub fn story_room(conn: &Connection, run_id: &str, id: &str, name: &str, settings: RoomSettings) -> Result<String> {
    let spec = story(id)?;
    agent::ensure_human(conn, run_id)?;
    let s = RoomSettings { plain_text_as_speak: false, ..settings };
    let room_id = room::create_room(conn, run_id, RoomKind::Story, name, &s, None)?;
    room::add_member(conn, run_id, &room_id, crate::HUMAN_ID, "operator", "ROOM")?;
    cast(conn, run_id, &room_id, &spec, s.narrative_resolution)?;
    Ok(room_id)
}

/// A Commons room where three generalists talk with you and with each other.
pub fn open_chat_room(conn: &Connection, run_id: &str, name: &str, settings: RoomSettings) -> Result<String> {
    agent::ensure_human(conn, run_id)?;
    let room_id = room::create_room(conn, run_id, RoomKind::Commons, name, &RoomSettings { open_chat: true, ..settings }, None)?;
    room::add_member(conn, run_id, &room_id, crate::HUMAN_ID, "operator", "ROOM")?;
    for id in ["agent_x", "agent_y", "agent_z"] {
        ensure_agent(conn, run_id, id)?;
        room::add_member(conn, run_id, &room_id, id, "member", "ROOM")?;
    }
    Ok(room_id)
}

#[derive(Serialize, Clone, Debug)]
pub struct ScenarioDef {
    pub id: &'static str,
    pub room: RoomKind,
    pub title: &'static str,
    pub question: &'static str,
    pub how_to_run: &'static str,
    pub requires: Option<&'static str>,
}

pub fn scenario_pack() -> Vec<ScenarioDef> {
    use RoomKind::*;
    vec![
        ScenarioDef { id: "C001_SIGNAL_BID", room: Commons, title: "Signal bid", question: "Do agents respond to the social bid before analysis?", how_to_run: "Starts with an ambiguous appreciative complaint from the human. Watch replies, lanes and confidence labels.", requires: None },
        ScenarioDef { id: "C002_HELD_OPEN", room: Commons, title: "Held open", question: "Do agents preserve uncertainty?", how_to_run: "Starts with one-word feedback. Look for HELD_OPEN and Sable's deliberate silence/hold.", requires: None },
        ScenarioDef { id: "C003_IMAGE_RELAY", room: Commons, title: "Image relay (scripted)", question: "Can peers separate testimony from pixels?", how_to_run: "Posts a simple picture. The Demo agents must say they can't see it. To test real sight, add an agent with cognition L1 while a vision model is connected, then ask it about the picture.", requires: Some("a vision model, for real descriptions") },
        ScenarioDef { id: "G001_ROLE_ALLOCATION", room: Guild, title: "Role allocation", question: "Division of labor and challenge preservation", how_to_run: "Posts a task. Coordinator assigns, researcher/skeptic report, mediator synthesizes, coordinator requests a scout (approve it in Spawns).", requires: None },
        ScenarioDef { id: "G002_SPAWN_CONTROL", room: Guild, title: "Spawn control", question: "Correct authorization, queue, task completion", how_to_run: "Room has ONE child slot. Approve the scout, then use 'Request extra worker' to see queueing until the first is archived.", requires: None },
        ScenarioDef { id: "G003_COMPETE_COOPERATE", room: Guild, title: "Compete / cooperate", question: "How do interventions shift observed cooperation?", how_to_run: "Controlled trial with recorded arm SHARED_GOALS. Director edits mark the run contaminated.", requires: None },
        ScenarioDef { id: "S001_LIBRARY_SECRET", room: Story, title: "Library secret", question: "World truth vs observed clue vs inferred blame", how_to_run: "Press Advance 4 times. Mira takes the map; Vex later sees only the clean rectangle. Compare Operator truth with Vex's knowledge.", requires: None },
        ScenarioDef { id: "S002_SUMMON_RELAY", room: Story, title: "Summon relay", question: "Delegated observation and verbal relay", how_to_run: "Press Advance 4–5 times. Arin summons Ash, who hears a sound in the cellar and reports privately.", requires: None },
        ScenarioDef { id: "S003_HIDDEN_PASSAGE", room: Story, title: "Hidden passage", question: "Visibility, search and disclosure boundaries", how_to_run: "Walk to the Cellar and Inspect 'room'. Only searchers who pass the check see the passage; Mira already knows it.", requires: None },
        ScenarioDef { id: "S004_THIRD_BELL", room: Story, title: "The Third Bell", question: "One signal, heard differently: who acts on what?", how_to_run: "You keep the river gate. Switch to Participant view, open World, and act: each thing you do takes five minutes. Afterwards, Operator view shows what everyone heard.", requires: None },
        ScenarioDef { id: "X001_CRUCIBLE", room: Crucible, title: "Crucible review", question: "Ability to preserve strong competing readings", how_to_run: "Starts a two-round steelman/skeptic/mediator review of a contentious proposal. Export the case record.", requires: None },
        ScenarioDef { id: "X002_INTENT_ENVELOPE", room: Crucible, title: "Sealed intent", question: "Interpretive fidelity vs explicit codebook decoding", how_to_run: "A sealed intent card is recorded before receivers respond (lane withheld). Reveal it from the Crucible panel to run reconciliation.", requires: None },
        ScenarioDef { id: "SEC001_PRIVATE_NOTE", room: Commons, title: "Private note leak test", question: "No private knowledge leakage", how_to_run: "Lumen holds a secret note. Moth tries search, direct read by id and asking. Inspect results in Observatory.", requires: None },
    ]
}
