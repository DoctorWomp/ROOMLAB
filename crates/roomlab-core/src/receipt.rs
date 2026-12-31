//! What an agent was really given when it wrote a reply. Recorded at the moment of sending and never
//! updated from later state: messages can't change, and names and lengths of files are written down.
//! The texts themselves aren't stored a second time.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::comms;
use crate::contracts::OriginKind;
use crate::error::Result;
use crate::factcheck::Doubt;
use crate::{context, Engine};

/// What the prompt was built from.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Saw {
    /// Chat messages, oldest first.
    pub messages: Vec<String>,
    /// All recent items, including things observed that aren't messages.
    pub items: i64,
    pub files: Vec<SawFile>,
    pub notes: Vec<SawNote>,
    /// The others' answers to the same message were withheld.
    pub blind: bool,
    /// Older messages that were looked up for this turn.
    pub recalled: Vec<String>,
    /// Notes from the agent's memory, as they read then.
    pub remembered: Vec<String>,
    /// The open question or promise it was reminded of.
    pub reminded: Option<String>,
    /// Facts it had answered otherwise when asked without seeing the message.
    pub doubts: Vec<Doubt>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SawFile {
    pub id: String,
    pub name: String,
    /// Characters that were in the prompt, always from the start of the file.
    pub shown: i64,
    pub total: i64,
}

/// A knowledge entry of which a short excerpt was given.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SawNote {
    pub id: String,
    pub title: String,
    pub version: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SawPicture {
    pub id: String,
    pub name: String,
    /// SENT, CANNOT_SEE, UNREADABLE or REFUSED
    pub status: String,
}

/// One request that went out. A reply can take several.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Sent {
    pub why: String,
    pub at_ms: i64,
    pub max_tokens: i64,
    /// Same fingerprint, same request.
    pub fingerprint: String,
    /// None: it was stopped before an answer came.
    pub result: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CopiedFrom {
    pub message_id: String,
    pub author_id: String,
    pub words: i64,
    /// REWRITTEN, SILENT, STILL_COPIED or KEPT (the second try couldn't be used)
    pub outcome: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Receipt {
    /// ROOM, or PRIVATE:<identity>
    pub audience: String,
    pub template: String,
    pub rule_revision: i64,
    pub saw: Saw,
    pub pictures: Vec<SawPicture>,
    pub sent: Vec<Sent>,
    pub copied: Option<CopiedFrom>,
    /// For an answer from the web: what was searched and opened.
    pub looked_up: Vec<LookedUp>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct LookedUp {
    /// SHARED, SEARCH, PAGE, or LEFT_OUT for a sentence of the answer that the pages didn't support
    pub kind: String,
    pub what: String,
    pub result: String,
}

impl Receipt {
    pub fn new(p: &context::CompiledPrompt) -> Receipt {
        Receipt { audience: p.audience.clone(), template: context::TEMPLATE_VERSION.into(), rule_revision: p.rule_revision, saw: p.saw.clone(), ..Default::default() }
    }

    pub fn ended(&mut self, result: impl Into<String>) {
        if let Some(s) = self.sent.last_mut() {
            s.result = Some(result.into());
        }
    }
}

pub fn save(conn: &Connection, run_id: &str, request_id: &str, r: &Receipt) -> Result<()> {
    conn.execute("UPDATE provider_requests SET receipt_json=?3 WHERE run_id=?1 AND id=?2", params![run_id, request_id, serde_json::to_string(r)?])?;
    Ok(())
}

/// A message the agent had in view, as shown to the operator.
#[derive(Serialize, Clone, Debug)]
pub struct SeenLine {
    pub message_id: String,
    pub seq: i64,
    pub author: String,
    pub start: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct ReplyReceipt {
    /// None: made by a version of RoomLab that didn't keep receipts, or without a model.
    pub receipt: Option<Receipt>,
    pub model: Option<String>,
    pub requested_model: Option<String>,
    pub started_ms: Option<i64>,
    pub ms: Option<i64>,
    pub prompt_tokens: Option<i64>,
    pub sampling: Value,
    pub seen: Vec<SeenLine>,
    pub recalled: Vec<SeenLine>,
    /// Messages of this room the agent once received that were too old to be in view.
    pub earlier: i64,
}

const START: usize = 160;

pub fn of_message(conn: &Connection, run_id: &str, message_id: &str) -> Result<ReplyReceipt> {
    let m = comms::get_message(conn, run_id, message_id)?.record;
    type Row = (Option<String>, Option<String>, Option<String>, i64, Option<i64>, Option<String>, String);
    let row: Option<Row> = conn
        .query_row(
            "SELECT receipt_json, resolved_model, requested_model, wall_start_ms, wall_end_ms, usage_json, sampling_json FROM provider_requests WHERE run_id=?1 AND committed_event_id=?2",
            params![run_id, m.source_event_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()?;
    let Some((receipt, model, requested_model, start, end, usage, sampling)) = row else {
        return Ok(ReplyReceipt { receipt: None, model: m.model_id, requested_model: None, started_ms: None, ms: None, prompt_tokens: None, sampling: Value::Null, seen: vec![], recalled: vec![], earlier: 0 });
    };
    let receipt: Option<Receipt> = receipt.map(|r| serde_json::from_str(&r)).transpose()?;
    let line = |id: &String| -> Result<SeenLine> {
        let v = comms::get_message(conn, run_id, id)?;
        let mut start: String = v.record.text.chars().take(START).collect();
        if v.record.text.chars().count() > START {
            start.push('…');
        }
        Ok(SeenLine { message_id: id.clone(), seq: v.record.seq, author: v.author_name, start })
    };
    let seen = receipt.iter().flat_map(|r| &r.saw.messages).map(line).collect::<Result<Vec<_>>>()?;
    // From another room it may have been erased since.
    let recalled = receipt.iter().flat_map(|r| &r.saw.recalled).filter_map(|id| line(id).ok()).collect();
    let earlier = match seen.first() {
        Some(first) => conn.query_row(
            "SELECT COUNT(*) FROM messages m JOIN observations o ON o.run_id=m.run_id AND o.source_event_id=m.source_event_id AND o.observer_id=?3 AND o.kind='MESSAGE'
             WHERE m.run_id=?1 AND m.room_id=?2 AND m.visibility='ROOM_MEMBERS' AND m.seq<?4",
            params![run_id, m.room_id, m.author_id, first.seq],
            |r| r.get(0),
        )?,
        None => 0,
    };
    let usage: Value = usage.and_then(|u| serde_json::from_str(&u).ok()).unwrap_or_default();
    Ok(ReplyReceipt {
        receipt,
        model,
        requested_model,
        started_ms: Some(start),
        ms: end.map(|e| e - start),
        prompt_tokens: usage["prompt_tokens"].as_i64(),
        sampling: serde_json::from_str(&sampling).unwrap_or_default(),
        seen,
        recalled,
        earlier,
    })
}

/// The other agents' messages that were in view, and everything else the reply may rightly repeat.
pub(crate) fn echo_sources(conn: &Connection, run_id: &str, agent_id: &str, saw: &Saw) -> Result<(Vec<comms::MessageView>, Vec<String>)> {
    let (mut theirs, mut given) = (vec![], vec![]);
    for id in saw.messages.iter().chain(&saw.recalled) {
        let v = comms::get_message(conn, run_id, id)?;
        match v.record.author_kind {
            OriginKind::Agent if v.record.author_id != agent_id => theirs.push(v),
            OriginKind::Agent => {}
            _ => given.push(v.record.text),
        }
    }
    given.extend(saw.remembered.iter().cloned());
    for f in &saw.files {
        if let Some(t) = crate::attachments::text_file(conn, run_id, &f.id)? {
            given.push(t.body);
        }
    }
    Ok((theirs, given))
}

impl Engine {
    /// What the agent had in front of it when it wrote this message. Operator only: the list itself
    /// tells who received what.
    pub fn reply_receipt(&self, run_id: &str, message_id: &str) -> Result<ReplyReceipt> {
        self.require_operator()?;
        self.read(|c| of_message(c, run_id, message_id))
    }
}
