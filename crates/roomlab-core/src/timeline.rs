//! A room as tracks of turns, like the arrangement view of a music program: who was writing when, who
//! waited, and what set each turn off. Read only, made from what is recorded anyway.
//!
//! In the participant view it shows exactly the messages the person may read, and no turn that would
//! give away a private exchange between agents.

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::comms;
use crate::contracts::*;
use crate::error::Result;
use crate::{room, rounds};
use crate::{Engine, ViewRole, HUMAN_ID};

/// Newest turns and messages that are looked at.
pub const LIMIT: i64 = 400;
const START: usize = 200;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub icon: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: String,
    pub track: String,
    /// When it was asked for a turn. None for the person.
    pub asked_ms: Option<i64>,
    /// None: still waiting.
    pub start_ms: Option<i64>,
    /// None: still going on.
    pub end_ms: Option<i64>,
    /// SAID, QUIET (chose to say nothing, or did something that isn't shown here), FAILED, DROPPED,
    /// WAITING or WRITING
    pub state: String,
    pub message_id: Option<String>,
    pub text: Option<String>,
    pub private: bool,
    /// Written without seeing the others' answers.
    pub blind: bool,
    /// The message this turn reacts to.
    pub because: Option<String>,
    /// Why it got a turn. Operator only.
    pub reason: Option<String>,
    pub outcome: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<ThinkingMode>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Timeline {
    pub tracks: Vec<Track>,
    /// Oldest first.
    pub clips: Vec<Clip>,
    pub now_ms: i64,
    /// Older ones were left out.
    pub more: bool,
}

struct Turn {
    job: String,
    agent: String,
    status: String,
    asked: i64,
    start: Option<i64>,
    end: Option<i64>,
    outcome: Option<String>,
    reason: String,
    private_with: Option<String>,
    blind: bool,
    trigger: Option<String>,
    trigger_event: String,
    seq: i64,
    model: Option<String>,
    thinking: Option<String>,
    committed: Option<String>,
}

pub fn of_room(conn: &Connection, run_id: &str, room_id: &str, viewer: Option<&str>) -> Result<Timeline> {
    let mut st = conn.prepare(
        "SELECT j.job_id, j.agent_id, j.status, j.enqueued_wall_ms, j.started_wall_ms, j.finished_wall_ms, j.outcome, j.reason, j.private_with, j.blind_since IS NOT NULL,
                j.trigger_message_id, j.trigger_event_id, j.enqueued_seq, COALESCE(p.resolved_model, p.requested_model), json_extract(p.sampling_json,'$.thinking'), p.committed_event_id
         FROM jobs j LEFT JOIN provider_requests p ON p.run_id=j.run_id AND p.rowid=(SELECT MAX(q.rowid) FROM provider_requests q WHERE q.run_id=j.run_id AND q.job_id=j.job_id)
         WHERE j.run_id=?1 AND j.room_id=?2 ORDER BY j.enqueued_seq DESC, j.rowid DESC LIMIT ?3",
    )?;
    let turns = st
        .query_map(params![run_id, room_id, LIMIT + 1], |r| {
            Ok(Turn {
                job: r.get(0)?, agent: r.get(1)?, status: r.get(2)?, asked: r.get(3)?, start: r.get(4)?, end: r.get(5)?, outcome: r.get(6)?, reason: r.get(7)?, private_with: r.get(8)?,
                blind: r.get(9)?, trigger: r.get(10)?, trigger_event: r.get(11)?, seq: r.get(12)?, model: r.get(13)?, thinking: r.get(14)?, committed: r.get(15)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let story = room::room_kind(conn, run_id, room_id)? == RoomKind::Story;
    let mut messages = comms::list_messages(conn, run_id, room_id, viewer, 2000)?;
    let more = turns.len() as i64 > LIMIT;
    let blind_now = rounds::open_since(conn, run_id, room_id)?;
    let time = |at: &Option<String>| at.as_deref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp_millis());
    let start_of = |t: &str| {
        let mut s: String = t.chars().take(START).collect();
        if t.chars().count() > START {
            s.push('…');
        }
        s
    };
    let mut parents = conn.prepare("SELECT COUNT(*) FROM events e, json_each(e.parent_event_ids_json) p WHERE e.run_id=?1 AND e.event_id=?2 AND p.value=?3")?;
    let mut clips = vec![];
    for t in turns.into_iter().take(LIMIT as usize).rev() {
        // What this turn posted: known for a model's reply. A script's messages point back at what set them off.
        let mut said = None;
        for (i, m) in messages.iter().enumerate().filter(|(_, m)| m.record.author_id == t.agent && m.record.seq > t.seq) {
            let mine = match &t.committed {
                Some(e) => m.record.source_event_id == *e,
                None => m.record.is_demo && parents.query_row(params![run_id, m.record.source_event_id, t.trigger_event], |r| r.get::<_, i64>(0))? > 0,
            };
            if mine {
                said = Some(i);
                break;
            }
        }
        let said = said.map(|i| messages.remove(i));
        // Private between others, or in a place of the story the person isn't in.
        if viewer.is_some() && said.is_none() && (story || t.private_with.as_deref().is_some_and(|w| Some(w) != viewer)) {
            continue;
        }
        let state = match (t.status.as_str(), &said) {
            ("QUEUED", _) => "WAITING",
            ("RUNNING", _) => "WRITING",
            (_, Some(_)) => "SAID",
            ("DONE", _) => "QUIET",
            ("FAILED", _) if t.outcome.as_deref().is_some_and(|o| o.starts_with("NO_ANSWER")) => "QUIET",
            ("FAILED", _) => "FAILED",
            _ => "DROPPED",
        };
        clips.push(Clip {
            id: t.job,
            track: t.agent,
            asked_ms: Some(t.asked),
            start_ms: t.start,
            end_ms: t.end,
            state: state.into(),
            message_id: said.as_ref().map(|m| m.record.message_id.clone()),
            text: said.as_ref().filter(|m| !m.held).map(|m| start_of(&m.record.text)),
            private: t.private_with.is_some() || said.as_ref().is_some_and(|m| m.private),
            blind: t.blind,
            because: t.trigger,
            reason: viewer.is_none().then_some(t.reason),
            outcome: viewer.is_none().then_some(t.outcome).flatten(),
            model: t.model,
            thinking: t.thinking.and_then(|x| parse_enum(&x).ok()),
        });
    }
    let oldest = clips.iter().filter_map(|c: &Clip| c.asked_ms).min().filter(|_| more);
    // Messages without a turn: the person's, and a script's second message in one turn.
    for m in messages.into_iter().filter(|m| matches!(m.record.author_kind, OriginKind::Human | OriginKind::Agent)) {
        let Some(at) = time(&m.at).filter(|at| oldest.is_none_or(|o| *at >= o)) else { continue };
        let held = rounds::withheld(blind_now, None, &m.record);
        clips.push(Clip {
            id: m.record.message_id.clone(),
            track: m.record.author_id.clone(),
            asked_ms: None,
            start_ms: Some(at),
            end_ms: Some(at),
            state: "SAID".into(),
            text: (!held).then(|| start_of(&m.record.text)),
            message_id: Some(m.record.message_id),
            private: m.private,
            blind: false,
            because: None,
            reason: None,
            outcome: None,
            model: m.record.model_id,
            thinking: None,
        });
    }
    if viewer.is_some() {
        // Naming a message the person can't see would say that it exists.
        let seen: std::collections::HashSet<String> = clips.iter().filter_map(|c| c.message_id.clone()).collect();
        for c in &mut clips {
            c.because = c.because.take().filter(|b| seen.contains(b));
        }
    }
    clips.sort_by_key(|c| (c.start_ms.unwrap_or(i64::MAX), c.asked_ms));
    let mut tracks: Vec<Track> = vec![];
    for id in std::iter::once(HUMAN_ID).chain(clips.iter().map(|c| c.track.as_str())) {
        if tracks.iter().any(|t| t.id == id) {
            continue;
        }
        let (name, icon) = conn.query_row("SELECT display_name, icon FROM agents WHERE run_id=?1 AND id=?2", params![run_id, id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        tracks.push(Track { id: id.into(), name, icon });
    }
    tracks[1..].sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Timeline { tracks, clips, now_ms: crate::ids::now_ms(), more })
}

impl Engine {
    pub fn timeline(&self, run_id: &str, room_id: &str) -> Result<Timeline> {
        let viewer = (self.view_role() == ViewRole::Participant).then_some(HUMAN_ID);
        self.read(|c| of_room(c, run_id, room_id, viewer))
    }
}
