//! Rooms, channels and the communication graph (membership) — §4.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::contracts::*;
use crate::error::{reject, CoreError, Result};
use crate::events::{self, NewEvent};
use crate::ids::{new_id, now_utc};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct RoomSettings {
    pub spawn_policy: SpawnPolicy,
    pub max_active_children: i64,
    pub max_children_per_parent: i64,
    pub child_max_turns: i64,
    pub child_ttl_seconds: i64,
    pub child_max_output_tokens: i64,
    /// Plain prose without JSON is accepted as SPEAK (lowest privilege action).
    pub plain_text_as_speak: bool,
    pub narrative_resolution: NarrativeResolution,
    /// QUEUE_FOR_PROVIDER | ASK_HUMAN | DECLINE — never an undisclosed substitution.
    pub unavailable_policy: String,
    pub org_mode: OrgMode,
    pub default_model_route: String,
    pub soma_enabled: bool,
    pub read_only: bool,
    /// BLOCK (default): public turns are built without private material.
    /// TRUSTED_DISCRETION: experiment rooms only; agents may see it and are expected to be discreet.
    pub private_info_policy: PrivateInfoPolicy,
    /// Commons only: agents also answer each other and may bring something up when it goes quiet.
    pub open_chat: bool,
    /// How long they go on with that until the person speaks again, see `scheduler::Talk`.
    pub talk_length: TalkLength,
    /// Commons only: everyone answers the person without seeing the others' answers, see `rounds`.
    pub blind_first: bool,
    /// Commons only: agents answer in a different order after each message from the person.
    pub shuffle_order: bool,
    /// Commons only: a reply that copies a long passage from another agent is written once more.
    pub copy_check: bool,
    /// Commons only, all of these: older messages are looked up when they have to do with the new one.
    pub recall: bool,
    /// Agents keep short notes of what matters, see `memory`.
    pub memory_card: bool,
    /// What was said in other rooms counts as well, if everyone here was there.
    pub memory_everywhere: bool,
    /// Notes the model picked wait for the person's yes.
    pub memory_ask: bool,
    /// Open questions and promises are brought up once more.
    pub follow_up: bool,
    /// Facts in the person's message are checked before anyone answers, see `factcheck`.
    pub fact_check: bool,
}

impl Default for RoomSettings {
    fn default() -> Self {
        RoomSettings {
            spawn_policy: SpawnPolicy::ApprovalRequired,
            max_active_children: 3,
            max_children_per_parent: 2,
            child_max_turns: 8,
            child_ttl_seconds: 300,
            child_max_output_tokens: 1500,
            plain_text_as_speak: true,
            narrative_resolution: NarrativeResolution::Balanced,
            unavailable_policy: "DECLINE".into(),
            org_mode: OrgMode::Manual,
            default_model_route: "demo".into(),
            soma_enabled: true,
            read_only: false,
            private_info_policy: PrivateInfoPolicy::Block,
            open_chat: false,
            talk_length: TalkLength::Short,
            blind_first: false,
            shuffle_order: true,
            copy_check: true,
            recall: true,
            memory_card: true,
            memory_everywhere: false,
            memory_ask: false,
            follow_up: true,
            fact_check: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RoomInfo {
    pub id: String,
    pub kind: RoomKind,
    pub name: String,
    pub settings: RoomSettings,
    pub rule_revision: i64,
    pub members: Vec<MemberInfo>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct MemberInfo {
    pub agent_id: String,
    pub display_name: String,
    pub icon: String,
    pub kind: String,
    pub role: String,
    pub status: String,
    pub post_scope: String,
    pub cognition: String,
    pub model_route: String,
    pub parent_agent_id: Option<String>,
}

pub fn create_room(conn: &Connection, run_id: &str, kind: RoomKind, name: &str, settings: &RoomSettings, id: Option<String>) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(CoreError::Invalid("room name must be 1–80 characters".into()));
    }
    let id = id.unwrap_or_else(|| new_id(&kind.as_str().to_lowercase()));
    conn.execute(
        "INSERT INTO rooms(run_id, id, kind, name, settings_json, rule_revision, created_at) VALUES (?1,?2,?3,?4,?5,1,?6)",
        params![run_id, id, kind.as_str(), name, serde_json::to_string(settings)?, now_utc()],
    )?;
    for (cid, cname, ckind) in [("public", "public", "PUBLIC"), ("narrator", "narrator", "NARRATOR")] {
        conn.execute(
            "INSERT INTO channels(run_id, id, room_id, name, kind) VALUES (?1,?2,?3,?4,?5)",
            params![run_id, format!("{id}:{cid}"), id, cname, ckind],
        )?;
    }
    events::append(
        conn,
        run_id,
        NewEvent::new(EventType::RoomCreated, OriginKind::Human, crate::HUMAN_ID, AudienceScope::RoomMembers, json!({"room_id": id, "kind": kind, "name": name})).room(&id),
    )?;
    Ok(id)
}

pub fn room_kind(conn: &Connection, run_id: &str, room_id: &str) -> Result<RoomKind> {
    let k: Option<String> = conn
        .query_row("SELECT kind FROM rooms WHERE run_id=?1 AND id=?2 AND archived=0", params![run_id, room_id], |r| r.get(0))
        .optional()?;
    match k {
        Some(k) => parse_enum(&k),
        None => reject(ReasonCode::TargetUnknown, format!("unknown room {room_id}")),
    }
}

pub fn room_settings(conn: &Connection, run_id: &str, room_id: &str) -> Result<RoomSettings> {
    let s: Option<String> = conn
        .query_row("SELECT settings_json FROM rooms WHERE run_id=?1 AND id=?2 AND archived=0", params![run_id, room_id], |r| r.get(0))
        .optional()?;
    match s {
        Some(s) => Ok(serde_json::from_str(&s)?),
        None => reject(ReasonCode::TargetUnknown, format!("unknown room {room_id}")),
    }
}

pub fn set_room_settings(conn: &Connection, run_id: &str, room_id: &str, s: &RoomSettings) -> Result<()> {
    if room_settings(conn, run_id, room_id)?.private_info_policy != s.private_info_policy {
        // Replies already being written under the old rule are checked against this.
        events::append(conn, run_id, NewEvent::new(EventType::SettingsChanged, OriginKind::Human, crate::HUMAN_ID, AudienceScope::OperatorOnly, json!({"private_info": s.private_info_policy})).room(room_id))?;
    }
    conn.execute(
        "UPDATE rooms SET settings_json=?3, rule_revision = rule_revision + 1 WHERE run_id=?1 AND id=?2",
        params![run_id, room_id, serde_json::to_string(s)?],
    )?;
    Ok(())
}

/// Change only the settings that are named, so two switches flipped quickly can't undo each other.
/// Returns the settings before and after.
pub fn change_room_settings(conn: &Connection, run_id: &str, room_id: &str, changes: &serde_json::Map<String, serde_json::Value>) -> Result<(RoomSettings, RoomSettings)> {
    let before = room_settings(conn, run_id, room_id)?;
    let mut all = serde_json::to_value(&before)?;
    for (k, v) in changes {
        match all.get_mut(k) {
            Some(old) => *old = v.clone(),
            None => return Err(CoreError::Invalid(format!("unknown room setting {k}"))),
        }
    }
    let after: RoomSettings = serde_json::from_value(all)?;
    set_room_settings(conn, run_id, room_id, &after)?;
    Ok((before, after))
}

pub fn add_member(conn: &Connection, run_id: &str, room_id: &str, agent_id: &str, role: &str, post_scope: &str) -> Result<()> {
    room_kind(conn, run_id, room_id)?; // not into a deleted room
    let seq = events::current_seq(conn, run_id)?;
    conn.execute(
        "INSERT INTO memberships(run_id, room_id, agent_id, role, can_post, post_scope, joined_seq) VALUES (?1,?2,?3,?4,1,?5,?6)
         ON CONFLICT(run_id, room_id, agent_id) DO UPDATE SET role=excluded.role, post_scope=excluded.post_scope",
        params![run_id, room_id, agent_id, role, post_scope, seq],
    )?;
    events::append(
        conn,
        run_id,
        NewEvent::new(EventType::MembershipChanged, OriginKind::System, "roomlab", AudienceScope::RoomMembers, json!({"agent_id": agent_id, "role": role, "joined": true, "post_scope": post_scope})).room(room_id),
    )?;
    Ok(())
}

pub fn remove_member(conn: &Connection, run_id: &str, room_id: &str, agent_id: &str) -> Result<()> {
    let n = conn.execute(
        "DELETE FROM memberships WHERE run_id=?1 AND room_id=?2 AND agent_id=?3",
        params![run_id, room_id, agent_id],
    )?;
    if n > 0 {
        crate::world::take_out(conn, run_id, room_id, agent_id)?;
        events::append(
            conn,
            run_id,
            NewEvent::new(EventType::MembershipChanged, OriginKind::System, "roomlab", AudienceScope::RoomMembers, json!({"agent_id": agent_id, "joined": false})).room(room_id),
        )?;
    }
    Ok(())
}

pub fn member_ids(conn: &Connection, run_id: &str, room_id: &str) -> Result<Vec<String>> {
    let mut st = conn.prepare("SELECT agent_id FROM memberships WHERE run_id=?1 AND room_id=?2 ORDER BY joined_seq, agent_id")?;
    let v = st.query_map(params![run_id, room_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(v)
}

pub fn members(conn: &Connection, run_id: &str, room_id: &str) -> Result<Vec<MemberInfo>> {
    let mut st = conn.prepare(
        "SELECT a.id, a.display_name, a.icon, a.kind, m.role, a.status, m.post_scope, a.cognition, a.model_route, a.parent_agent_id
         FROM memberships m JOIN agents a ON a.run_id=m.run_id AND a.id=m.agent_id
         WHERE m.run_id=?1 AND m.room_id=?2 ORDER BY a.kind='HUMAN' DESC, a.parent_agent_id IS NOT NULL, m.joined_seq, a.display_name",
    )?;
    let v = st
        .query_map(params![run_id, room_id], |r| {
            Ok(MemberInfo {
                agent_id: r.get(0)?,
                display_name: r.get(1)?,
                icon: r.get(2)?,
                kind: r.get(3)?,
                role: r.get(4)?,
                status: r.get(5)?,
                post_scope: r.get(6)?,
                cognition: r.get(7)?,
                model_route: r.get(8)?,
                parent_agent_id: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v)
}

pub fn list_rooms(conn: &Connection, run_id: &str) -> Result<Vec<RoomInfo>> {
    // Rooms made together can share a timestamp; the order their first members joined in still tells them apart.
    let mut st = conn.prepare(
        "SELECT id, kind, name, settings_json, rule_revision FROM rooms WHERE run_id=?1 AND archived=0
         ORDER BY created_at, (SELECT MIN(joined_seq) FROM memberships m WHERE m.run_id=rooms.run_id AND m.room_id=rooms.id), id",
    )?;
    let rows = st
        .query_map(params![run_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = vec![];
    for (id, kind, name, sj, rev) in rows {
        out.push(RoomInfo {
            members: members(conn, run_id, &id)?,
            id,
            kind: parse_enum(&kind)?,
            name,
            settings: serde_json::from_str(&sj)?,
            rule_revision: rev,
        });
    }
    Ok(out)
}

pub fn get_room(conn: &Connection, run_id: &str, room_id: &str) -> Result<RoomInfo> {
    list_rooms(conn, run_id)?
        .into_iter()
        .find(|r| r.id == room_id)
        .ok_or_else(|| CoreError::NotFound(format!("room {room_id}")))
}

pub fn rooms_of_agent(conn: &Connection, run_id: &str, agent_id: &str) -> Result<Vec<String>> {
    let mut st = conn.prepare("SELECT room_id FROM memberships WHERE run_id=?1 AND agent_id=?2")?;
    let v = st.query_map(params![run_id, agent_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(v)
}
