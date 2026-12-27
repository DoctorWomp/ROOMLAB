//! Who a turn is for, and what may therefore be in its prompt (ADR-015).
//!
//! The audience is fixed before the prompt is built. A private turn may use private material and
//! can only answer that person. A public turn is built without private material, so the model
//! cannot leak it by paraphrasing.

use rusqlite::Connection;
use serde_json::Value;

use crate::auth;
use crate::comms;
use crate::contracts::*;
use crate::error::{CoreError, Result};
use crate::knowledge::{self, Resource};
use crate::memory::Memory;
use crate::room;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Audience {
    Room,
    /// The reply goes only to this identity.
    Private(String),
}

impl Audience {
    /// Stored with tool results so later turns know where they came from.
    pub fn tag(&self) -> String {
        match self {
            Audience::Room => "ROOM".into(),
            Audience::Private(id) => format!("PRIVATE:{id}"),
        }
    }
}

/// Resolve a turn's audience. Spawned workers always answer their parent. If the other party is
/// gone (for example an archived worker that sent its final report), the reply goes to the human.
pub fn resolve(conn: &Connection, run_id: &str, room_id: &str, agent_id: &str, private_with: Option<&str>) -> Result<Audience> {
    if let Some(m) = auth::membership(conn, run_id, room_id, agent_id)? {
        if m.post_scope == "PARENT_ONLY" {
            if let Some(parent) = auth::require_agent(conn, run_id, agent_id)?.parent_agent_id {
                return Ok(Audience::Private(parent));
            }
        }
    }
    let Some(id) = private_with else { return Ok(Audience::Room) };
    let reachable = matches!(auth::load_agent(conn, run_id, id)?, Some(a) if a.status != AgentStatus::Archived)
        && auth::membership(conn, run_id, room_id, id)?.is_some();
    Ok(Audience::Private(if reachable { id.to_string() } else { crate::HUMAN_ID.to_string() }))
}

/// The tag for what a turn worked on. In a room with the filter lifted, a room turn may rest on
/// private material, so it isn't tagged as an ordinary room turn.
pub fn turn_tag(conn: &Connection, run_id: &str, room_id: &str, audience: &Audience) -> Result<String> {
    let lifted = *audience == Audience::Room && room::room_settings(conn, run_id, room_id)?.private_info_policy == PrivateInfoPolicy::TrustedDiscretion;
    Ok(if lifted { "ROOM_TRUSTED".into() } else { audience.tag() })
}

/// The filter for one turn.
pub struct Gate<'a> {
    conn: &'a Connection,
    run_id: &'a str,
    room_id: &'a str,
    audience: &'a Audience,
    kind: RoomKind,
    lifted: bool,
}

impl<'a> Gate<'a> {
    pub fn new(conn: &'a Connection, run_id: &'a str, room_id: &'a str, audience: &'a Audience) -> Result<Self> {
        Ok(Gate {
            conn,
            run_id,
            room_id,
            audience,
            kind: room::room_kind(conn, run_id, room_id)?,
            lifted: room::room_settings(conn, run_id, room_id)?.private_info_policy == PrivateInfoPolicy::TrustedDiscretion,
        })
    }

    /// The human owns the workspace, so a turn that answers only them may use everything the agent knows.
    fn unrestricted(&self) -> bool {
        self.lifted || matches!(self.audience, Audience::Private(id) if id == crate::HUMAN_ID)
    }

    pub fn allows_message(&self, m: &MessageRecord) -> Result<bool> {
        if self.unrestricted() {
            return Ok(true);
        }
        let public = match m.visibility {
            AudienceScope::RoomMembers | AudienceScope::Public => true,
            _ if self.kind != RoomKind::Story || m.author_kind == OriginKind::Tool => false,
            // Story: things said in-world are fiction. Whispers to or from the real user are not.
            AudienceScope::Direct | AudienceScope::ParentOnly => m.author_id != crate::HUMAN_ID && !m.recipient_ids.iter().any(|r| r == crate::HUMAN_ID),
            AudienceScope::Location => true,
            _ => false,
        };
        match self.audience {
            _ if public => Ok(true),
            Audience::Room => Ok(false),
            // Answering another agent: only what that agent has also been shown.
            Audience::Private(other) => comms::observed(self.conn, self.run_id, other, &m.message_id),
        }
    }

    /// Something said in this room or another one. From elsewhere it may be used only if everyone who
    /// will read the reply was given it as well.
    pub fn allows_from_anywhere(&self, agent_id: &str, m: &MessageRecord) -> Result<bool> {
        Ok(self.allows_message(m)? && (m.room_id == self.room_id || self.all_heard(agent_id, &m.message_id)?))
    }

    fn all_heard(&self, agent_id: &str, message_id: &str) -> Result<bool> {
        let readers = match self.audience {
            Audience::Private(id) => vec![id.clone()],
            Audience::Room => room::members(self.conn, self.run_id, self.room_id)?.into_iter().map(|m| m.agent_id).collect(),
        };
        // The person was in every room and may know everything.
        for r in readers.iter().filter(|r| *r != agent_id && *r != crate::HUMAN_ID) {
            if !comms::observed(self.conn, self.run_id, r, message_id)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// A note in an agent's memory. `private` was set from the message it came from; only the person changes it.
    /// Having heard that message says nothing about words the person put in its place.
    pub fn allows_memory(&self, m: &Memory) -> Result<bool> {
        let source = m.message_id.as_deref().filter(|_| m.made_by != crate::memory::REWORDED).unwrap_or("");
        let heard = |id: &str| comms::observed(self.conn, self.run_id, id, source);
        if m.private && !self.unrestricted() && !matches!(self.audience, Audience::Private(other) if heard(other)?) {
            return Ok(false);
        }
        Ok(m.room_id == self.room_id || self.all_heard(&m.agent_id, source)?)
    }

    /// Tool results and rejections carry the audience of the turn that produced them. Rows from
    /// before that was recorded have no tag and stay private. Documents in a result are checked again
    /// each time: permission may have been taken back, or the text replaced, since the agent read it.
    pub fn allows_action_result(&self, agent_id: &str, data: &Value) -> Result<bool> {
        if data.get("tool").is_none() && data.get("rejected").is_none() {
            return Ok(true);
        }
        let tag = data.get("turn").and_then(|t| t.as_str()).unwrap_or("");
        if !(self.unrestricted() || tag == "ROOM" || tag == self.audience.tag()) {
            return Ok(false);
        }
        let Some(result) = data.get("result") else { return Ok(true) };
        let hits = result.get("hits").and_then(|h| h.as_array()).into_iter().flatten();
        let read = (data["tool"] == "READ_RESOURCE").then_some(result);
        for source in hits.chain(read) {
            let id = source.get("id").and_then(|i| i.as_str()).unwrap_or("");
            match knowledge::read_resource(self.conn, self.run_id, &auth::Principal::Identity(agent_id.into()), id) {
                Ok(r) if source.get("version").and_then(|v| v.as_i64()) == Some(r.version) && self.allows_resource(&r)? => {}
                Ok(_) | Err(CoreError::Rejected { .. }) => return Ok(false),
                Err(e) => return Err(e),
            }
        }
        Ok(true)
    }

    /// Assumes the reader is already authorized for `r`; this only asks whether the audience is.
    pub fn allows_resource(&self, r: &Resource) -> Result<bool> {
        if self.unrestricted() || r.public_ok || r.visibility == ResourceVisibility::Public {
            return Ok(true);
        }
        if r.visibility == ResourceVisibility::Room && r.namespace == knowledge::room_ns(self.room_id) {
            return Ok(true);
        }
        match self.audience {
            Audience::Room => Ok(false),
            Audience::Private(other) => knowledge::can_read(self.conn, self.run_id, &auth::Principal::Identity(other.clone()), &r.id),
        }
    }
}
