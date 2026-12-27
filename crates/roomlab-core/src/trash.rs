//! Deleting rooms. A deleted room first goes to a list it can be brought back from. Its members are
//! set aside with it: every permission in RoomLab starts from membership, so without them no agent
//! can speak there, be woken for it, or read its shared notes. From that list it can be erased for good.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::contracts::*;
use crate::error::{CoreError, Result};
use crate::experiments::{record_intervention, session_type};
use crate::ids::{now_ms, now_utc};
use crate::{room, scheduler, spawn, Engine, HUMAN_ID};

/// Use in a WHERE clause with the run as ?1: leaves out what belongs to a deleted room.
pub(crate) const NOT_DELETED: &str = "(room_id IS NULL OR room_id NOT IN (SELECT id FROM rooms WHERE run_id=?1 AND archived=1))";
const ROOM_DELETED: &str = "ROOM_DELETED";

#[derive(Serialize, Deserialize, Default)]
struct SetAside {
    at: String,
    members: Vec<Member>,
    /// Turns of a story beat that was under way.
    #[serde(default)]
    turns: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Member {
    agent_id: String,
    role: String,
    can_post: i64,
    post_scope: String,
    joined_seq: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DeletedRoom {
    pub id: String,
    pub kind: RoomKind,
    pub name: String,
    pub deleted_at: String,
}

fn not_a_recording(conn: &Connection, run_id: &str) -> Result<()> {
    let mode: String = conn.query_row("SELECT mode FROM experiment_runs WHERE id=?1", [run_id], |r| r.get(0))?;
    if mode == "PLAYBACK" {
        return Err(CoreError::Invalid("playback runs are read-only".into()));
    }
    Ok(())
}

/// Deleted, or no longer there at all.
pub fn is_deleted(conn: &Connection, run_id: &str, room_id: &str) -> Result<bool> {
    Ok(conn.query_row("SELECT COUNT(*) FROM rooms WHERE run_id=?1 AND id=?2 AND archived=0", params![run_id, room_id], |r| r.get::<_, i64>(0))? == 0)
}

fn set_aside(conn: &Connection, run_id: &str, room_id: &str) -> Result<SetAside> {
    let json: Option<Option<String>> = conn.query_row("SELECT deleted_json FROM rooms WHERE run_id=?1 AND id=?2 AND archived=1", params![run_id, room_id], |r| r.get(0)).optional()?;
    match json {
        Some(j) => Ok(j.map(|j| serde_json::from_str(&j)).transpose()?.unwrap_or_default()),
        None => Err(CoreError::NotFound(format!("deleted room {room_id}"))),
    }
}

/// Returns the turns that are being written for this room right now, for the caller to stop.
fn delete(conn: &Connection, run_id: &str, room_id: &str) -> Result<Vec<String>> {
    not_a_recording(conn, run_id)?;
    room::room_kind(conn, run_id, room_id)?;
    spawn::close_room(conn, run_id, room_id)?;
    let turns = if crate::clock::busy(conn, run_id, room_id)? {
        let mut st = conn.prepare("SELECT job_id FROM jobs WHERE run_id=?1 AND room_id=?2 AND status IN ('QUEUED','RUNNING') ORDER BY rowid")?;
        let v = st.query_map(params![run_id, room_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        v
    } else {
        vec![]
    };
    conn.execute(
        "UPDATE jobs SET status='CANCELLED', outcome=?3, finished_wall_ms=?4 WHERE run_id=?1 AND room_id=?2 AND status='QUEUED'",
        params![run_id, room_id, ROOM_DELETED, now_ms()],
    )?;
    let members = {
        let mut st = conn.prepare("SELECT agent_id, role, can_post, post_scope, joined_seq FROM memberships WHERE run_id=?1 AND room_id=?2 ORDER BY rowid")?;
        let v = st
            .query_map(params![run_id, room_id], |r| Ok(Member { agent_id: r.get(0)?, role: r.get(1)?, can_post: r.get(2)?, post_scope: r.get(3)?, joined_seq: r.get(4)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        v
    };
    conn.execute("DELETE FROM memberships WHERE run_id=?1 AND room_id=?2", params![run_id, room_id])?;
    conn.execute("UPDATE rooms SET archived=1, deleted_json=?3 WHERE run_id=?1 AND id=?2", params![run_id, room_id, serde_json::to_string(&SetAside { at: now_utc(), members, turns })?])?;
    record_intervention(conn, run_id, HUMAN_ID, &format!("room deleted ({room_id})"), &json!(null), &json!({"can_be_restored": true}), false)?;
    let mut st = conn.prepare("SELECT job_id FROM jobs WHERE run_id=?1 AND room_id=?2 AND status='RUNNING'")?;
    let running = st.query_map(params![run_id, room_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(running)
}

pub fn list(conn: &Connection, run_id: &str) -> Result<Vec<DeletedRoom>> {
    let mut st = conn.prepare("SELECT id, kind, name, COALESCE(json_extract(deleted_json,'$.at'), created_at) FROM rooms WHERE run_id=?1 AND archived=1 ORDER BY 4 DESC, id")?;
    let rows = st.query_map([run_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(|(id, kind, name, deleted_at)| Ok(DeletedRoom { id, kind: parse_enum(&kind)?, name, deleted_at })).collect()
}

/// Bring a deleted room back with its messages and members. Turns that were waiting stay cancelled,
/// except in a story, where everyone still gets their turn of the beat. Agents deleted in the meantime stay out.
pub fn restore(conn: &Connection, run_id: &str, room_id: &str) -> Result<()> {
    not_a_recording(conn, run_id)?;
    let was = set_aside(conn, run_id, room_id)?;
    conn.execute("UPDATE rooms SET archived=0, deleted_json=NULL WHERE run_id=?1 AND id=?2", params![run_id, room_id])?;
    for m in was.members {
        let back = conn.execute(
            "INSERT OR IGNORE INTO memberships(run_id, room_id, agent_id, role, can_post, post_scope, joined_seq)
             SELECT run_id, ?2, id, ?4, ?5, ?6, ?7 FROM agents WHERE run_id=?1 AND id=?3 AND (status<>'ARCHIVED' OR parent_agent_id IS NOT NULL)",
            params![run_id, room_id, m.agent_id, m.role, m.can_post, m.post_scope, m.joined_seq],
        )?;
        if back == 0 {
            crate::world::take_out(conn, run_id, room_id, &m.agent_id)?;
        }
    }
    for t in was.turns {
        scheduler::again(conn, run_id, &t)?;
    }
    record_intervention(conn, run_id, HUMAN_ID, &format!("deleted room restored ({room_id})"), &json!(null), &json!(null), false)?;
    Ok(())
}

/// Remove everything recorded about a deleted room. Returns the picture files it used.
fn erase(conn: &Connection, run_id: &str, room_id: &str) -> Result<Vec<String>> {
    not_a_recording(conn, run_id)?;
    set_aside(conn, run_id, room_id)?;
    if session_type(conn, run_id)? == SessionType::ControlledTrial {
        return Err(CoreError::Invalid("a controlled trial keeps its whole record, so its rooms can't be deleted for good".into()));
    }
    let running: i64 = conn.query_row("SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND room_id=?2 AND status='RUNNING'", params![run_id, room_id], |r| r.get(0))?;
    if running > 0 {
        return Err(CoreError::Invalid("a reply for this room is still being stopped. Try again in a moment".into()));
    }
    let p = params![run_id, room_id];
    let files = {
        let mut st = conn.prepare("SELECT stored_name FROM attachments WHERE run_id=?1 AND room_id=?2 AND stored_name<>''")?;
        let v = st.query_map(p, |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        v
    };
    // First what only points at the room by way of something else.
    const JOBS: &str = "(SELECT job_id FROM jobs WHERE run_id=?1 AND room_id=?2)";
    const WORLDS: &str = "(SELECT world_id FROM worlds WHERE run_id=?1 AND room_id=?2)";
    const NOTES: &str = "(SELECT id FROM knowledge_resources WHERE run_id=?1 AND namespace='room/' || ?2 || '/public')";
    // A fork has the log of its turns but not the turns, so go by what the room's own events mention.
    conn.execute("DELETE FROM events WHERE run_id=?1 AND room_id IS NULL AND json_extract(payload_json,'$.job_id') IN (SELECT json_extract(payload_json,'$.job_id') FROM events WHERE run_id=?1 AND room_id=?2)", p)?;
    conn.execute(&format!("DELETE FROM provider_requests WHERE run_id=?1 AND job_id IN {JOBS}"), p)?;
    conn.execute("DELETE FROM observations WHERE run_id=?1 AND source_event_id IN (SELECT event_id FROM events WHERE run_id=?1 AND room_id=?2)", p)?;
    for t in ["locations", "world_edges", "world_entities", "inventories"] {
        conn.execute(&format!("DELETE FROM {t} WHERE run_id=?1 AND world_id IN {WORLDS}"), p)?;
    }
    conn.execute(&format!("DELETE FROM events WHERE run_id=?1 AND (json_extract(payload_json,'$.namespace')='room/' || ?2 || '/public' OR json_extract(payload_json,'$.resource_id') IN {NOTES})"), p)?;
    conn.execute(&format!("DELETE FROM knowledge_fts WHERE run_id=?1 AND resource_id IN {NOTES}"), p)?;
    conn.execute(&format!("DELETE FROM acl_entries WHERE run_id=?1 AND (namespace='room/' || ?2 || '/public' OR resource_id IN {NOTES})"), p)?;
    conn.execute("DELETE FROM knowledge_resources WHERE run_id=?1 AND namespace='room/' || ?2 || '/public'", p)?;
    // Then every table that names the room itself, including any added later.
    let tables = {
        let mut st = conn.prepare("SELECT m.name FROM sqlite_master m WHERE m.type='table' AND (SELECT COUNT(*) FROM pragma_table_info(m.name) c WHERE c.name IN ('run_id','room_id'))=2")?;
        let v = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        v
    };
    for t in tables {
        conn.execute(&format!("DELETE FROM {t} WHERE run_id=?1 AND room_id=?2"), p)?;
    }
    conn.execute("DELETE FROM rooms WHERE run_id=?1 AND id=?2", p)?;
    record_intervention(conn, run_id, HUMAN_ID, &format!("deleted room removed for good ({room_id})"), &json!(null), &json!(null), false)?;
    Ok(files)
}

impl Engine {
    pub fn delete_room(&self, run_id: &str, room_id: &str) -> Result<()> {
        let running = self.tx(|c| delete(c, run_id, room_id))?;
        self.stop_turns(running);
        Ok(())
    }

    /// Delete a room for good. Copies in forks, exports and backups are not touched.
    pub fn erase_room(&self, run_id: &str, room_id: &str) -> Result<()> {
        let files = self.tx(|c| erase(c, run_id, room_id))?;
        let mut stuck = 0;
        for f in files {
            // A fork shares its pictures with the run it came from.
            let used: i64 = self.read(|c| Ok(c.query_row("SELECT COUNT(*) FROM attachments WHERE stored_name=?1", [&f], |r| r.get(0))?))?;
            if used > 0 || f.contains(['/', '\\']) || f.contains("..") {
                continue;
            }
            match std::fs::remove_file(self.paths.attachments.join(&f)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => stuck += 1,
                _ => {}
            }
        }
        if stuck > 0 {
            return Err(CoreError::Invalid(format!("the room is gone, but {stuck} of its picture files couldn't be deleted from {}", self.paths.attachments.display())));
        }
        Ok(())
    }
}
