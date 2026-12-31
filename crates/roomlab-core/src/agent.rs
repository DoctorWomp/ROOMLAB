//! Persistent agent identity (§5). Identity is a DB record, not a process or loaded model.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auth;
use crate::contracts::*;
use crate::error::{reject, CoreError, Result};
use crate::events::{self, NewEvent};
use crate::ids::{new_id, now_utc};

pub const STORY_ACTIONS: &[ActionKind] = &[
    ActionKind::Look, ActionKind::Inspect, ActionKind::Move, ActionKind::Speak, ActionKind::Whisper,
    ActionKind::Take, ActionKind::Drop, ActionKind::Use, ActionKind::Wait, ActionKind::Ask, ActionKind::NoOp,
];
pub const CHAT_ACTIONS: &[ActionKind] = &[ActionKind::Speak, ActionKind::Ask, ActionKind::Whisper, ActionKind::NoOp, ActionKind::Wait, ActionKind::Tool];

pub struct ProfileSeed<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub icon: &'a str,
    pub role: &'a str,
    pub persona: &'a str,
    pub directive: &'a str,
    pub cognition: Cognition,
    pub route: &'a str,
    pub soma: SomaMode,
    pub demo_policy: Option<&'a str>,
    pub actions: Vec<ActionKind>,
    pub motivation: &'a str,
    pub style: &'a str,
}

pub fn profile_from_seed(s: &ProfileSeed) -> AgentProfile {
    AgentProfile {
        schema_version: SCHEMA_VERSION.into(),
        agent_id: s.id.into(),
        display_name: s.name.into(),
        icon: s.icon.into(),
        model_route: s.route.into(),
        cognition: s.cognition,
        soma_mode: s.soma,
        persona: s.persona.into(),
        directive: s.directive.into(),
        character: CharacterSpec {
            role: s.role.into(),
            motivation_core: s.motivation.into(),
            motivation_lock: "FLEXIBLE".into(),
            secondary_drives: vec![],
            role_rigidity: "SOFT".into(),
            description_detail: "SPARSE".into(),
            expressive_style: s.style.into(),
            social_axes: SocialAxes { sociability: 0.5, skepticism: 0.5, expressivity: 0.4 },
            belief_update_policy: "UPDATE_ON_EVIDENCE".into(),
            temperament_variance: 0.1,
        },
        knowledge: KnowledgeSpec {
            private_namespace: format!("agent/{}/private", s.id),
            readable_mounts: vec![format!("agent/{}/private", s.id)],
            initial_beliefs: vec![],
        },
        autonomy: AutonomySpec {
            policy: "EVENT_DRIVEN".into(),
            may_propose_new_goals: true,
            may_choose_silence: true,
            allowed_actions: s.actions.clone(),
        },
        limits: LimitsSpec { turn_output_tokens: 200, max_queued_calls: 1 },
        demo_policy: s.demo_policy.map(|d| d.to_string()),
        thinking: None,
        model_id: None,
        researcher: false,
        no_lookups: false,
    }
}

pub fn validate_profile(p: &AgentProfile) -> Result<()> {
    let bad = |m: &str| Err(CoreError::Invalid(m.to_string()));
    if p.schema_version != SCHEMA_VERSION {
        return bad("unsupported profile schema_version");
    }
    if p.agent_id.is_empty() || p.agent_id.len() > 48 || !p.agent_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return bad("agent_id must be 1–48 chars of [A-Za-z0-9_-]");
    }
    let n = p.display_name.trim().chars().count();
    if n == 0 || n > 40 {
        return bad("display name must be 1–40 characters");
    }
    if p.icon.chars().count() > 12 {
        return bad("icon must be a short emoji or glyph");
    }
    if p.persona.len() > 8000 || p.directive.len() > 4000 {
        return bad("persona/directive too long");
    }
    if !(1..=2000).contains(&p.limits.turn_output_tokens) {
        return bad("turn_output_tokens must be 1–2000");
    }
    if p.cognition.uses_model() && p.model_route == "demo" {
        return bad("model-backed cognition requires a non-demo model route");
    }
    if p.model_id.as_deref().is_some_and(|m| m.trim().is_empty() || m.len() > 200 || m.chars().any(char::is_control)) {
        return bad("the agent's own model must be a model name of at most 200 characters");
    }
    if p.researcher && !p.cognition.uses_model() {
        return bad("an agent that looks things up needs a model");
    }
    if !p.cognition.uses_model() && p.demo_policy.is_none() {
        return bad("L0 scripted agents need a demo policy");
    }
    Ok(())
}

pub fn create_agent(conn: &Connection, run_id: &str, p: &AgentProfile, kind: AgentKind, parent: Option<&str>, spawn_type: Option<SpawnType>) -> Result<()> {
    validate_profile(p)?;
    if auth::load_agent(conn, run_id, &p.agent_id)?.is_some() {
        return Err(CoreError::Invalid(format!("agent id '{}' already exists", p.agent_id)));
    }
    let route_ok: bool = conn
        .query_row("SELECT COUNT(*) FROM model_routes WHERE id=?1 AND enabled=1", params![p.model_route], |r| r.get::<_, i64>(0))?
        > 0;
    if !route_ok {
        return reject(ReasonCode::ModelUnavailable, format!("model route '{}' does not exist", p.model_route));
    }
    let now = now_utc();
    conn.execute(
        "INSERT INTO agents(run_id, id, display_name, icon, kind, cognition, model_route, status, parent_agent_id, spawn_type, soma_mode, demo_policy, created_at, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,'ACTIVE',?8,?9,?10,?11,?12,?12)",
        params![
            run_id, p.agent_id, p.display_name.trim(), p.icon, kind.as_str(), p.cognition.as_str(), p.model_route,
            parent, spawn_type.map(|s| s.as_str()), p.soma_mode.as_str(), p.demo_policy, now
        ],
    )?;
    conn.execute(
        "INSERT INTO agent_profiles(run_id, agent_id, version, profile_json) VALUES (?1,?2,1,?3)",
        params![run_id, p.agent_id, serde_json::to_string(p)?],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO runtime_usage(run_id, agent_id) VALUES (?1, ?2)",
        params![run_id, p.agent_id],
    )?;
    let seq = events::current_seq(conn, run_id)?;
    for b in &p.knowledge.initial_beliefs {
        conn.execute(
            "INSERT INTO beliefs(run_id, id, agent_id, claim, status, source_ref, updated_seq) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![run_id, new_id("bel"), p.agent_id, b.claim, b.status, b.source_ref, seq],
        )?;
    }
    events::append(
        conn,
        run_id,
        NewEvent::new(EventType::AgentCreated, OriginKind::System, "roomlab", AudienceScope::OperatorOnly, json!({
            "agent_id": p.agent_id, "display_name": p.display_name, "kind": kind, "cognition": p.cognition,
            "model_route": p.model_route, "parent_agent_id": parent, "spawn_type": spawn_type
        })),
    )?;
    Ok(())
}

/// An agent the person makes, put into these rooms. Without an id it gets a free one from its name, so
/// the name of a deleted agent can be used again; the new one is a different agent and knows nothing of it.
pub fn create_in_rooms(conn: &Connection, run_id: &str, p: &AgentProfile, rooms: &[String]) -> Result<String> {
    let mut p = p.clone();
    let name = p.display_name.trim().to_string();
    let same: Option<String> = list_agents(conn, run_id)?.into_iter().find(|a| a.status != AgentStatus::Archived.as_str() && a.display_name.to_lowercase() == name.to_lowercase()).map(|a| a.display_name);
    if let Some(n) = same {
        return Err(CoreError::Invalid(format!("there is already someone called {n}. Choose another name, or add {n} to the room")));
    }
    if p.agent_id.trim().is_empty() {
        let mut base = String::new();
        for c in name.to_lowercase().chars() {
            match c {
                'a'..='z' | '0'..='9' | '-' => base.push(c),
                _ if !base.is_empty() && !base.ends_with('_') => base.push('_'),
                _ => {}
            }
        }
        base.truncate(40);
        let base = Some(base.trim_matches('_')).filter(|b| !b.is_empty()).unwrap_or("agent");
        let mut id = base.to_string();
        let mut n = 2;
        while auth::load_agent(conn, run_id, &id)?.is_some() {
            id = format!("{base}_{n}");
            n += 1;
        }
        p.agent_id = id;
    }
    p.knowledge.private_namespace = format!("agent/{}/private", p.agent_id);
    p.knowledge.readable_mounts = vec![p.knowledge.private_namespace.clone()];
    create_agent(conn, run_id, &p, AgentKind::Agent, None, None)?;
    for r in rooms {
        join_room(conn, run_id, r, &p.agent_id)?;
    }
    Ok(p.agent_id)
}

/// Put an agent into a room it isn't in yet.
pub fn join_room(conn: &Connection, run_id: &str, room_id: &str, agent_id: &str) -> Result<()> {
    if auth::require_agent(conn, run_id, agent_id)?.status == AgentStatus::Archived {
        return Err(CoreError::Invalid("this agent was deleted".into()));
    }
    if crate::room::room_kind(conn, run_id, room_id)? == RoomKind::Story {
        return Err(CoreError::Invalid("a Story room has a fixed cast: an agent added to it would have no place in its world".into()));
    }
    if crate::room::room_kind(conn, run_id, room_id)? == RoomKind::Crucible && is_researcher(conn, run_id, agent_id)? {
        return Err(CoreError::Invalid("a Crucible works from what it is given, so nobody can look things up there".into()));
    }
    if crate::scenarios::casts(conn, run_id)?.contains(agent_id) {
        return Err(CoreError::Invalid("this is a character of a story and stays in it: elsewhere it would give the story away".into()));
    }
    crate::room::add_member(conn, run_id, room_id, agent_id, "member", "ROOM")
}

/// Edit preserves the stable agent_id (T13); bumps the profile version.
pub fn update_agent(conn: &Connection, run_id: &str, p: &AgentProfile) -> Result<i64> {
    validate_profile(p)?;
    let existing = auth::require_agent(conn, run_id, &p.agent_id)?;
    let route_ok: bool = conn
        .query_row("SELECT COUNT(*) FROM model_routes WHERE id=?1 AND enabled=1", params![p.model_route], |r| r.get::<_, i64>(0))?
        > 0;
    if !route_ok {
        return reject(ReasonCode::ModelUnavailable, format!("model route '{}' does not exist", p.model_route));
    }
    conn.execute(
        "UPDATE agents SET display_name=?3, icon=?4, cognition=?5, model_route=?6, soma_mode=?7, demo_policy=?8, updated_at=?9 WHERE run_id=?1 AND id=?2",
        params![run_id, p.agent_id, p.display_name.trim(), p.icon, p.cognition.as_str(), p.model_route, p.soma_mode.as_str(), p.demo_policy, now_utc()],
    )?;
    let v: i64 = conn.query_row(
        "UPDATE agent_profiles SET version = version + 1, profile_json=?3 WHERE run_id=?1 AND agent_id=?2 RETURNING version",
        params![run_id, p.agent_id, serde_json::to_string(p)?],
        |r| r.get(0),
    )?;
    events::append(
        conn,
        run_id,
        NewEvent::new(EventType::AgentUpdated, OriginKind::Human, crate::HUMAN_ID, AudienceScope::OperatorOnly, json!({
            "agent_id": p.agent_id, "version": v, "previous_name": existing.display_name, "display_name": p.display_name,
            "cognition": p.cognition, "model_route": p.model_route, "model_id": p.model_id, "soma_mode": p.soma_mode
        })),
    )?;
    Ok(v)
}

/// Looks things up instead of talking along (see `scout`).
pub fn is_researcher(conn: &Connection, run_id: &str, agent_id: &str) -> Result<bool> {
    Ok(conn.query_row("SELECT COALESCE(json_extract(profile_json,'$.researcher'),0) FROM agent_profiles WHERE run_id=?1 AND agent_id=?2", params![run_id, agent_id], |r| r.get(0)).optional()?.unwrap_or(false))
}

pub fn get_profile(conn: &Connection, run_id: &str, agent_id: &str) -> Result<AgentProfile> {
    let j: Option<String> = conn
        .query_row("SELECT profile_json FROM agent_profiles WHERE run_id=?1 AND agent_id=?2", params![run_id, agent_id], |r| r.get(0))
        .optional()?;
    match j {
        Some(j) => Ok(serde_json::from_str(&j)?),
        None => Err(CoreError::NotFound(format!("profile {agent_id}"))),
    }
}

pub fn set_status(conn: &Connection, run_id: &str, agent_id: &str, status: AgentStatus, reason: &str) -> Result<()> {
    let a = auth::require_agent(conn, run_id, agent_id)?;
    if a.status == status {
        return Ok(());
    }
    conn.execute(
        "UPDATE agents SET status=?3, updated_at=?4 WHERE run_id=?1 AND id=?2",
        params![run_id, agent_id, status.as_str(), now_utc()],
    )?;
    if status != AgentStatus::Active {
        // Dormant/archived identities hold no pending generation (T26).
        conn.execute(
            "UPDATE jobs SET status='CANCELLED', outcome='IDENTITY_NOT_ACTIVE', finished_wall_ms=?3 WHERE run_id=?1 AND agent_id=?2 AND status='QUEUED'",
            params![run_id, agent_id, crate::ids::now_ms()],
        )?;
    }
    events::append(
        conn,
        run_id,
        NewEvent::new(EventType::AgentStatusChanged, OriginKind::System, "roomlab", AudienceScope::OperatorOnly, json!({
            "agent_id": agent_id, "from": a.status, "to": status, "reason": reason
        })),
    )?;
    Ok(())
}

/// "Delete" archives the identity and removes memberships; history stays auditable.
pub fn delete_agent(conn: &Connection, run_id: &str, agent_id: &str) -> Result<()> {
    if agent_id == crate::HUMAN_ID {
        return Err(CoreError::Invalid("the human operator identity cannot be deleted".into()));
    }
    set_status(conn, run_id, agent_id, AgentStatus::Archived, "deleted by operator")?;
    for room in crate::room::rooms_of_agent(conn, run_id, agent_id)? {
        crate::room::remove_member(conn, run_id, &room, agent_id)?;
    }
    Ok(())
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AgentSummary {
    pub id: String,
    pub display_name: String,
    pub icon: String,
    pub kind: String,
    pub cognition: String,
    pub model_route: String,
    pub status: String,
    pub soma_mode: String,
    pub parent_agent_id: Option<String>,
    pub spawn_type: Option<String>,
    pub role: String,
    pub queued_jobs: i64,
    pub running_jobs: i64,
    pub calls: i64,
    pub output_tokens: i64,
    pub demo_turns: i64,
    /// The agent's own model, if it doesn't use the one from Settings.
    pub model_id: Option<String>,
    /// A character of a story. It can't be added to other rooms.
    pub in_story: bool,
}

pub fn list_agents(conn: &Connection, run_id: &str) -> Result<Vec<AgentSummary>> {
    let mut st = conn.prepare(
        "SELECT a.id, a.display_name, a.icon, a.kind, a.cognition, a.model_route, a.status, a.soma_mode, a.parent_agent_id, a.spawn_type,
           COALESCE(json_extract(p.profile_json,'$.character.role'),''),
           (SELECT COUNT(*) FROM jobs j WHERE j.run_id=a.run_id AND j.agent_id=a.id AND j.status='QUEUED'),
           (SELECT COUNT(*) FROM jobs j WHERE j.run_id=a.run_id AND j.agent_id=a.id AND j.status='RUNNING'),
           COALESCE(u.calls,0), COALESCE(u.output_tokens,0), COALESCE(u.demo_turns,0), json_extract(p.profile_json,'$.model_id')
         FROM agents a LEFT JOIN agent_profiles p ON p.run_id=a.run_id AND p.agent_id=a.id
         LEFT JOIN runtime_usage u ON u.run_id=a.run_id AND u.agent_id=a.id
         WHERE a.run_id=?1 ORDER BY a.kind='HUMAN' DESC, a.created_at, a.id",
    )?;
    let mut v = st
        .query_map(params![run_id], |r| {
            Ok(AgentSummary {
                id: r.get(0)?,
                display_name: r.get(1)?,
                icon: r.get(2)?,
                kind: r.get(3)?,
                cognition: r.get(4)?,
                model_route: r.get(5)?,
                status: r.get(6)?,
                soma_mode: r.get(7)?,
                parent_agent_id: r.get(8)?,
                spawn_type: r.get(9)?,
                role: r.get(10)?,
                queued_jobs: r.get(11)?,
                running_jobs: r.get(12)?,
                calls: r.get(13)?,
                output_tokens: r.get(14)?,
                demo_turns: r.get(15)?,
                model_id: r.get(16)?,
                in_story: false,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let cast = crate::scenarios::casts(conn, run_id)?;
    v.iter_mut().for_each(|a| a.in_story = cast.contains(&a.id));
    Ok(v)
}

/// The person's name, which agents call them by, and icon, in every sandbox. Recordings and controlled
/// trials stay as they are.
pub fn set_human(conn: &Connection, name: &str, icon: &str) -> Result<()> {
    let name = name.trim();
    let n = name.chars().count();
    if n == 0 || n > 40 || name.chars().any(|c| c.is_control() || matches!(c, '@' | '[' | ']' | '<' | '>')) {
        return Err(CoreError::Invalid("your name must be 1–40 characters, without @, [ ] or < >".into()));
    }
    if matches!(name.to_lowercase().as_str(), "everyone" | "all") {
        return Err(CoreError::Invalid("that name means everyone in the room".into()));
    }
    let icon = icon.trim();
    if icon.is_empty() || icon.chars().count() > 12 || icon.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CoreError::Invalid("your icon must be one emoji or character".into()));
    }
    let live = "run_id IN (SELECT id FROM experiment_runs WHERE mode<>'PLAYBACK' AND session_type<>'CONTROLLED_TRIAL')";
    let taken: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM agents WHERE {live} AND id<>?1 AND lower(display_name)=lower(?2)"), params![crate::HUMAN_ID, name], |r| r.get(0))?;
    if taken > 0 {
        return Err(CoreError::Invalid(format!("an agent is already called {name}")));
    }
    conn.execute(&format!("UPDATE agents SET display_name=?2, icon=?3 WHERE {live} AND id=?1"), params![crate::HUMAN_ID, name, icon])?;
    conn.execute(
        &format!("UPDATE agent_profiles SET profile_json=json_set(profile_json,'$.display_name',?2,'$.icon',?3) WHERE {live} AND agent_id=?1"),
        params![crate::HUMAN_ID, name, icon],
    )?;
    Ok(())
}

pub fn ensure_human(conn: &Connection, run_id: &str) -> Result<()> {
    if auth::load_agent(conn, run_id, crate::HUMAN_ID)?.is_some() {
        return Ok(());
    }
    // The name and icon used last, so a new sandbox knows them too.
    let (name, icon): (String, String) = conn
        .query_row(
            "SELECT a.display_name, a.icon FROM agents a JOIN experiment_runs r ON r.id=a.run_id WHERE a.id=?1 AND r.mode<>'PLAYBACK' AND r.session_type<>'CONTROLLED_TRIAL' ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1",
            [crate::HUMAN_ID],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or_else(|| ("Human".into(), "🧑".into()));
    let p = profile_from_seed(&ProfileSeed {
        id: crate::HUMAN_ID,
        name: &name,
        icon: &icon,
        role: "operator",
        persona: "The human operator.",
        directive: "",
        cognition: Cognition::L0Scripted,
        route: "demo",
        soma: SomaMode::Light,
        demo_policy: Some("human"),
        actions: {
            let mut v = STORY_ACTIONS.to_vec();
            v.extend([ActionKind::Tool, ActionKind::AssignTask, ActionKind::UpdateTask]);
            v
        },
        motivation: "",
        style: "",
    });
    create_agent(conn, run_id, &p, AgentKind::Human, None, None)
}

pub fn display_name(conn: &Connection, run_id: &str, agent_id: &str) -> String {
    conn.query_row("SELECT display_name FROM agents WHERE run_id=?1 AND id=?2", params![run_id, agent_id], |r| r.get(0))
        .unwrap_or_else(|_| agent_id.to_string())
}
