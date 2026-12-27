//! Blind first answers: after the person speaks to a Commons room, everyone offered a turn answers
//! without seeing what the others said. The answers become visible together, and only then may the
//! agents react to each other. Messages are stored as soon as they are written, so nothing is lost if
//! the app stops; until the round ends they are only withheld from the other agents and the chat view.

use rusqlite::{params, Connection, OptionalExtension};

use crate::comms::{self, Posted};
use crate::contracts::*;
use crate::error::Result;
use crate::events;
use crate::scheduler;

/// The message that began the round under way in this room. Agents' messages after it are withheld.
pub fn open_since(conn: &Connection, run_id: &str, room_id: &str) -> Result<Option<i64>> {
    Ok(conn.query_row("SELECT began_seq FROM blind_rounds WHERE run_id=?1 AND room_id=?2 AND ended_seq IS NULL", params![run_id, room_id], |r| r.get(0)).optional()?)
}

/// Would `reader` see an answer that is still withheld? People's own messages never are.
pub fn withheld(since: Option<i64>, reader: Option<&str>, m: &MessageRecord) -> bool {
    since.is_some_and(|s| m.seq > s) && m.author_kind == OriginKind::Agent && m.visibility == AudienceScope::RoomMembers && Some(m.author_id.as_str()) != reader
}

/// Use in a WHERE clause on `messages`: an answer that is still withheld.
pub(crate) const WITHHELD: &str = "(author_kind='AGENT' AND visibility='ROOM_MEMBERS' AND EXISTS (SELECT 1 FROM blind_rounds b WHERE b.run_id=messages.run_id AND b.room_id=messages.room_id AND b.ended_seq IS NULL AND messages.seq>b.began_seq))";

/// Make these turns answer blind. A round needs at least two; what the person adds while one is under
/// way joins it.
pub fn begin(conn: &Connection, run_id: &str, room_id: &str, seq: i64, jobs: &[String]) -> Result<()> {
    let since = match open_since(conn, run_id, room_id)? {
        Some(s) => s,
        None if jobs.len() < 2 => return Ok(()),
        None => {
            conn.execute("INSERT INTO blind_rounds(run_id, room_id, began_seq) VALUES (?1,?2,?3)", params![run_id, room_id, seq])?;
            seq
        }
    };
    for j in jobs {
        conn.execute("UPDATE jobs SET blind_since=COALESCE(blind_since,?3) WHERE run_id=?1 AND job_id=?2", params![run_id, j, since])?;
    }
    Ok(())
}

/// A blind turn that failed is taken again. It stays blind only if nobody's answer has been shown yet.
pub fn resume(conn: &Connection, run_id: &str, room_id: &str, job_id: &str) -> Result<()> {
    let since: Option<i64> = conn.query_row("SELECT blind_since FROM jobs WHERE run_id=?1 AND job_id=?2", params![run_id, job_id], |r| r.get(0))?;
    let Some(since) = since else { return Ok(()) };
    let answered: i64 = conn.query_row(
        "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND room_id=?2 AND seq>?3 AND author_kind='AGENT' AND visibility='ROOM_MEMBERS'",
        params![run_id, room_id, since],
        |r| r.get(0),
    )?;
    let open = open_since(conn, run_id, room_id)?;
    if answered > 0 && open != Some(since) {
        conn.execute("UPDATE jobs SET blind_since=NULL WHERE run_id=?1 AND job_id=?2", params![run_id, job_id])?;
    } else if open.is_none() {
        conn.execute("UPDATE blind_rounds SET ended_seq=NULL WHERE run_id=?1 AND room_id=?2 AND began_seq=?3", params![run_id, room_id, since])?;
    }
    Ok(())
}

/// End every round nobody is still answering in, and let the agents react to what is now visible.
pub fn settle(conn: &Connection, run_id: &str) -> Result<()> {
    let ended = {
        let mut st = conn.prepare(
            "SELECT room_id, began_seq FROM blind_rounds b WHERE run_id=?1 AND ended_seq IS NULL
             AND NOT EXISTS (SELECT 1 FROM jobs j WHERE j.run_id=b.run_id AND j.room_id=b.room_id AND j.blind_since=b.began_seq AND j.status IN ('QUEUED','RUNNING'))",
        )?;
        let v = st.query_map([run_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        v
    };
    for (room_id, since) in ended {
        conn.execute("UPDATE blind_rounds SET ended_seq=?4 WHERE run_id=?1 AND room_id=?2 AND began_seq=?3", params![run_id, room_id, since, events::current_seq(conn, run_id)?])?;
        // Stopped by the person, or by a model that doesn't answer: nobody carries on by themselves.
        let last: Option<String> = conn
            .query_row("SELECT status FROM jobs WHERE run_id=?1 AND room_id=?2 AND blind_since=?3 ORDER BY finished_wall_ms DESC, rowid DESC LIMIT 1", params![run_id, room_id, since], |r| r.get(0))
            .optional()?;
        if last.as_deref() == Some("DONE") {
            react(conn, run_id, &room_id, since)?;
        }
    }
    Ok(())
}

/// What each answer would have set off when it was written: a turn for whoever it names, and for the
/// last one also the next turn of an open conversation.
fn react(conn: &Connection, run_id: &str, room_id: &str, since: i64) -> Result<()> {
    let ids = {
        let mut st = conn.prepare("SELECT message_id FROM messages WHERE run_id=?1 AND room_id=?2 AND seq>?3 AND author_kind='AGENT' AND visibility='ROOM_MEMBERS' ORDER BY seq")?;
        let v = st.query_map(params![run_id, room_id, since], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        v
    };
    for (i, id) in ids.iter().enumerate() {
        let message = comms::get_message(conn, run_id, id)?.record;
        if i + 1 < ids.len() && comms::parse_mentions(conn, run_id, room_id, &message.text)?.is_empty() {
            continue;
        }
        let delivered_to = {
            let mut st = conn.prepare("SELECT observer_id FROM observations WHERE run_id=?1 AND source_event_id=?2 AND kind='MESSAGE' ORDER BY rowid")?;
            let v = st.query_map(params![run_id, message.source_event_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            v
        };
        let posted = Posted { event_id: message.source_event_id.clone(), seq: message.seq, delivered_to, message };
        scheduler::on_message(conn, run_id, &posted)?;
    }
    Ok(())
}
