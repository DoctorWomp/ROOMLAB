//! COMMS router (§13.3). A message is delivered once to each eligible member; delivery
//! writes an observation row per recipient. Agents never read the `messages` table
//! directly — the context builder only joins messages through the reader's observations.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auth;
use crate::contracts::*;
use crate::error::{reject, CoreError, Result};
use crate::events::{self, NewEvent};
use crate::ids::new_id;
use crate::room;

pub const MAX_TEXT_CHARS: usize = 4000;

#[derive(Clone, Debug, Default)]
pub struct PostSpec {
    pub room_id: String,
    pub author_id: String,
    pub text: String,
    pub visibility: Option<AudienceScope>,
    pub recipients: Vec<String>,
    pub attachments: Vec<String>,
    pub reaction_lane: Option<ReactionLane>,
    pub confidence: Option<Confidence>,
    pub is_demo: bool,
    pub model_id: Option<String>,
    pub chain_depth: i64,
    pub parents: Vec<String>,
    /// Trusted internal origins (WORLD/SYSTEM/TOOL/NARRATOR) that are not member identities.
    pub system_origin: Option<OriginKind>,
    /// Restrict audience to these identities (Story: same-location listeners).
    pub audience_limit: Option<Vec<String>>,
    /// The operator is deliberately showing a private message's pictures to the room.
    pub sharing: bool,
}

/// A private message must reach everyone it is for, or it isn't sent.
fn check_recipients(conn: &Connection, run_id: &str, room_id: &str, author: &str, to: &[String]) -> Result<()> {
    if to.is_empty() {
        return reject(ReasonCode::TargetUnknown, "a private message needs someone to receive it");
    }
    for id in to {
        let a = auth::load_agent(conn, run_id, id)?.filter(|a| a.status != AgentStatus::Archived);
        let (Some(a), Some(m)) = (a, auth::membership(conn, run_id, room_id, id)?) else {
            return reject(ReasonCode::TargetUnknown, format!("{} isn't in this room, so the message wasn't sent", crate::agent::display_name(conn, run_id, id)));
        };
        // Its reply would go to its parent, taking this message along.
        if m.post_scope == "PARENT_ONLY" && a.parent_agent_id.as_deref() != Some(author) {
            let parent = a.parent_agent_id.map(|p| crate::agent::display_name(conn, run_id, &p)).unwrap_or_default();
            return reject(ReasonCode::AclDenied, format!("{} only answers {parent}, so it can't have a private conversation with you. Message {parent} instead.", a.display_name));
        }
    }
    Ok(())
}

/// A picture or file belongs to the room it was uploaded in and to one message. Showing it to more people
/// takes a deliberate share or a new upload.
fn check_attachments(conn: &Connection, run_id: &str, spec: &PostSpec) -> Result<()> {
    for id in &spec.attachments {
        let room: Option<String> = conn.query_row("SELECT room_id FROM attachments WHERE run_id=?1 AND id=?2", params![run_id, id], |r| r.get(0)).optional()?;
        if room.as_deref() != Some(&spec.room_id) {
            return reject(ReasonCode::TargetUnknown, "that attachment wasn't added in this room; attach it again");
        }
        let used: i64 = conn.query_row("SELECT COUNT(*) FROM messages m, json_each(m.attachments_json) a WHERE m.run_id=?1 AND a.value=?2", params![run_id, id], |r| r.get(0))?;
        if used > 0 && !spec.sharing {
            return reject(ReasonCode::AclDenied, "that attachment was already sent with another message; attach it again");
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct Posted {
    pub message: MessageRecord,
    pub delivered_to: Vec<String>,
    pub event_id: String,
    pub seq: i64,
}

/// Remove control characters except newline/tab; keep all Unicode (ZWJ, VS16, RTL marks).
pub fn sanitize_text(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect::<String>()
        .trim_end()
        .to_string()
}

pub fn post(conn: &Connection, run_id: &str, spec: PostSpec) -> Result<Posted> {
    let text = sanitize_text(&spec.text);
    if text.chars().count() > MAX_TEXT_CHARS {
        return reject(ReasonCode::InvalidSchema, format!("message exceeds {MAX_TEXT_CHARS} characters"));
    }
    if text.trim().is_empty() && spec.attachments.is_empty() {
        return reject(ReasonCode::InvalidSchema, "empty message");
    }
    check_attachments(conn, run_id, &spec)?;
    let settings = room::room_settings(conn, run_id, &spec.room_id)?;
    let members = room::member_ids(conn, run_id, &spec.room_id)?;

    let (author_kind, mut visibility, mut recipients) = match spec.system_origin {
        Some(k) => (k, spec.visibility.unwrap_or(AudienceScope::RoomMembers), spec.recipients.clone()),
        None => {
            let a = auth::require_active(conn, run_id, &spec.author_id)?;
            let m = auth::require_member(conn, run_id, &spec.room_id, &spec.author_id)?;
            if settings.read_only && a.kind != AgentKind::Human {
                return reject(ReasonCode::CapabilityDenied, "room is read-only");
            }
            if !m.can_post || m.post_scope == "NONE" {
                return reject(ReasonCode::CapabilityDenied, "identity may not post in this room");
            }
            let kind = match a.kind {
                AgentKind::Human => OriginKind::Human,
                AgentKind::Narrator => OriginKind::Narrator,
                _ => OriginKind::Agent,
            };
            let mut vis = spec.visibility.unwrap_or(AudienceScope::RoomMembers);
            let mut rec = spec.recipients.clone();
            if m.post_scope == "PARENT_ONLY" {
                // Task children speak only to their parent unless granted (§12.3).
                let parent = a.parent_agent_id.clone().ok_or_else(|| CoreError::Invalid("child without parent".into()))?;
                vis = AudienceScope::ParentOnly;
                rec = vec![parent];
            }
            rec.retain(|r| r != &spec.author_id);
            if vis == AudienceScope::Direct {
                check_recipients(conn, run_id, &spec.room_id, &spec.author_id, &rec)?;
            }
            (kind, vis, rec)
        }
    };
    if visibility == AudienceScope::Public {
        visibility = AudienceScope::RoomMembers;
    }

    // Audience resolution: intent (recipient_ids) and delivery outcome differ.
    let mut audience: Vec<String> = match visibility {
        AudienceScope::RoomMembers => members.clone(),
        AudienceScope::Direct | AudienceScope::ParentOnly => {
            recipients.retain(|r| r != &spec.author_id);
            let mut v: Vec<String> = recipients.iter().filter(|r| members.contains(r)).cloned().collect();
            if members.contains(&spec.author_id) {
                v.push(spec.author_id.clone());
            }
            v
        }
        AudienceScope::Location => spec.audience_limit.clone().unwrap_or_default().into_iter().filter(|r| members.contains(r)).collect(),
        AudienceScope::ActorOnly => vec![spec.author_id.clone()].into_iter().filter(|r| members.contains(r)).collect(),
        AudienceScope::OperatorOnly => vec![],
        AudienceScope::Public => members.clone(),
    };
    if let Some(limit) = &spec.audience_limit {
        if visibility != AudienceScope::Location {
            audience.retain(|a| limit.contains(a) || a == &spec.author_id);
        }
    }
    // Archived/dormant identities do not receive new observations? Dormant ones still observe
    // (they wake with history); archived identities are excluded.
    let mut delivered = vec![];
    for id in audience {
        if delivered.contains(&id) {
            continue;
        }
        if let Some(a) = auth::load_agent(conn, run_id, &id)? {
            if a.status != AgentStatus::Archived {
                delivered.push(id);
            }
        }
    }
    if recipients.is_empty() {
        recipients = delivered.iter().filter(|d| *d != &spec.author_id).cloned().collect();
    }

    let message_id = new_id("msg");
    let mut pictures = 0;
    for id in &spec.attachments {
        pictures += crate::attachments::text_name(conn, run_id, id)?.is_none() as usize;
    }
    let modality = match (text.trim().is_empty(), pictures == 0) {
        (_, true) => Modality::Text,
        (true, false) => Modality::Image,
        (false, false) => Modality::Mixed,
    };
    let channel_id = if author_kind == OriginKind::Narrator { format!("{}:narrator", spec.room_id) } else { format!("{}:public", spec.room_id) };
    let ev = events::append(
        conn,
        run_id,
        NewEvent::new(EventType::MessageDelivered, author_kind, &spec.author_id, visibility, json!({
            "message_id": message_id, "delivered_count": delivered.len(), "is_demo": spec.is_demo, "model_id": spec.model_id
        }))
        .room(&spec.room_id)
        .parents(spec.parents.clone()),
    )?;
    let rec = MessageRecord {
        message_id: message_id.clone(),
        room_id: spec.room_id.clone(),
        channel_id,
        author_id: spec.author_id.clone(),
        author_kind,
        recipient_ids: recipients.clone(),
        visibility,
        text: text.clone(),
        attachments: spec.attachments.clone(),
        modality,
        source_event_id: ev.event_id.clone(),
        render_status: RenderStatus::Final,
        reaction_lane: spec.reaction_lane.clone(),
        confidence: spec.confidence,
        is_demo: spec.is_demo,
        model_id: spec.model_id.clone(),
        seq: ev.seq,
    };
    conn.execute(
        "INSERT INTO messages(run_id, message_id, room_id, channel_id, author_id, author_kind, recipient_ids_json, visibility, text, attachments_json, modality, source_event_id, render_status, reaction_lane_json, confidence, is_demo, model_id, chain_depth, seq)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",
        params![
            run_id, rec.message_id, rec.room_id, rec.channel_id, rec.author_id, rec.author_kind.as_str(),
            serde_json::to_string(&rec.recipient_ids)?, rec.visibility.as_str(), rec.text, serde_json::to_string(&rec.attachments)?,
            rec.modality.as_str(), rec.source_event_id, rec.render_status.as_str(),
            rec.reaction_lane.as_ref().map(serde_json::to_string).transpose()?, rec.confidence.map(|c| c.as_str()),
            rec.is_demo as i64, rec.model_id, spec.chain_depth, rec.seq
        ],
    )?;
    let sim = events::sim_time(conn, run_id)?;
    let channel = match visibility {
        AudienceScope::Direct | AudienceScope::ParentOnly => ObsChannel::Direct,
        AudienceScope::Location => ObsChannel::WorldLocal,
        _ => ObsChannel::RoomChat,
    };
    for d in &delivered {
        record_observation(conn, run_id, d, Some(&spec.room_id), &ev.event_id, channel, ObsKind::Message, json!({"message_id": message_id}), ObsStatus::Observed, "comms_router_v1", sim, None, ev.seq)?;
    }
    Ok(Posted { message: rec, delivered_to: delivered, event_id: ev.event_id, seq: ev.seq })
}

#[allow(clippy::too_many_arguments)]
pub fn record_observation(
    conn: &Connection, run_id: &str, observer: &str, room_id: Option<&str>, source_event_id: &str, channel: ObsChannel,
    kind: ObsKind, data: serde_json::Value, status: ObsStatus, provenance: &str, sim_ms: i64, expires: Option<i64>, seq: i64,
) -> Result<String> {
    let id = new_id("obs");
    conn.execute(
        "INSERT INTO observations(run_id, observation_id, observer_id, room_id, source_event_id, channel, kind, data_json, status, provenance, observed_at_sim_ms, expires_at_sim_ms, seq)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
        params![run_id, id, observer, room_id, source_event_id, channel.as_str(), kind.as_str(), serde_json::to_string(&data)?, status.as_str(), provenance, sim_ms, expires, seq],
    )?;
    Ok(id)
}

pub fn observed(conn: &Connection, run_id: &str, observer: &str, message_id: &str) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM observations WHERE run_id=?1 AND observer_id=?2 AND kind='MESSAGE' AND json_extract(data_json,'$.message_id')=?3",
        params![run_id, observer, message_id],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// Resolve `@Name` / `@id` mentions against room members, plus `@all` and `@everyone` ("*").
/// Whole words only, and the longest name wins: `@Allie` isn't `@all`, `@Agent-X2` isn't `@Agent-X`.
/// A name that stands alone in quotes is talked about, not called: write "@Scout" to ask.
pub fn parse_mentions(conn: &Connection, run_id: &str, room_id: &str, text: &str) -> Result<Vec<String>> {
    let mut names: Vec<(String, String)> = ["everyone", "all"].iter().map(|n| (n.to_string(), "*".into())).collect();
    for m in room::members(conn, run_id, room_id)? {
        names.push((m.display_name.to_lowercase(), m.agent_id.clone()));
        names.push((m.agent_id.to_lowercase(), m.agent_id));
    }
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let ends = |rest: &str| {
        let mut next = rest.chars();
        match next.next() {
            Some('-') => !next.next().is_some_and(word),
            c => !c.is_some_and(word),
        }
    };
    let quote = |c: char| matches!(c, '"' | '\'' | '`' | '“' | '”' | '„' | '‘' | '’' | '«' | '»');
    let lower = text.to_lowercase();
    let mut out: Vec<String> = vec![];
    for (i, _) in lower.match_indices('@') {
        if lower[..i].chars().next_back().is_some_and(word) {
            continue; // an e-mail address
        }
        let rest = &lower[i + 1..];
        let hits = || names.iter().filter(|(n, _)| !n.is_empty() && rest.strip_prefix(n.as_str()).is_some_and(ends));
        let longest = hits().map(|(n, _)| n.len()).max().unwrap_or(0);
        if lower[..i].chars().next_back().is_some_and(quote) && rest[longest..].chars().next().is_some_and(quote) {
            continue;
        }
        for (_, id) in hits().filter(|(n, _)| n.len() == longest) {
            if !out.contains(id) {
                out.push(id.clone());
            }
        }
    }
    Ok(out)
}

/// Names of agents that had their turn after the human's latest message to the room and said nothing.
/// Silence is allowed, but without this it looks like something is broken.
pub fn chose_silence(conn: &Connection, run_id: &str, room_id: &str) -> Result<Vec<String>> {
    let last: Option<(String, i64)> = conn
        .query_row(
            "SELECT message_id, seq FROM messages WHERE run_id=?1 AND room_id=?2 AND author_kind='HUMAN' AND visibility='ROOM_MEMBERS' ORDER BY seq DESC LIMIT 1",
            params![run_id, room_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((id, seq)) = last else { return Ok(vec![]) };
    let mut st = conn.prepare(
        "SELECT DISTINCT a.display_name FROM jobs j JOIN agents a ON a.run_id=j.run_id AND a.id=j.agent_id
         WHERE j.run_id=?1 AND j.room_id=?2 AND j.status='DONE' AND j.private_with IS NULL
           AND (j.trigger_message_id=?3 OR EXISTS (SELECT 1 FROM json_each(j.merged_json) x WHERE x.value=?3))
           AND NOT EXISTS (SELECT 1 FROM jobs k WHERE k.run_id=j.run_id AND k.room_id=j.room_id AND k.agent_id=j.agent_id AND k.status IN ('QUEUED','RUNNING'))
           AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.run_id=j.run_id AND m.room_id=j.room_id AND m.author_id=j.agent_id AND m.seq>?4)
         ORDER BY a.display_name",
    )?;
    let names = st.query_map(params![run_id, room_id, id, seq], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(names)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct MessageView {
    #[serde(flatten)]
    pub record: MessageRecord,
    pub author_name: String,
    pub author_icon: String,
    pub recipient_names: Vec<String>,
    /// Not visible to every room member.
    pub private: bool,
    pub chain_depth: i64,
    /// Written, but not shown until everyone has answered. The text is left out.
    #[serde(default)]
    pub held: bool,
    /// How a model reply was made, for comparing settings.
    pub made: Option<Made>,
    /// When it was posted, in UTC. None if an imported recording doesn't say.
    pub at: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Made {
    /// From sending the request to the last word, without time spent queued.
    pub ms: i64,
    pub thinking: ThinkingMode,
    /// As counted by the server; None if it doesn't say.
    pub thinking_tokens: Option<i64>,
}

/// Every column a MessageView is made from.
const MESSAGES: &str = "SELECT m.*, a.display_name AS author_name, a.icon AS author_icon, p.wall_end_ms - p.wall_start_ms AS made_ms, json_extract(p.sampling_json,'$.thinking') AS made_thinking, json_extract(p.usage_json,'$.reasoning_tokens') AS made_tokens, e.wall_time_utc AS at FROM messages m
     LEFT JOIN provider_requests p ON p.run_id=m.run_id AND p.committed_event_id=m.source_event_id
     LEFT JOIN events e ON e.run_id=m.run_id AND e.event_id=m.source_event_id
     LEFT JOIN agents a ON a.run_id=m.run_id AND a.id=m.author_id";

fn load_messages(conn: &Connection, run_id: &str, sql: &str, p: &[&dyn rusqlite::ToSql]) -> Result<Vec<MessageView>> {
    let mut st = conn.prepare(sql)?;
    let rows = st
        .query_map(p, |r| {
            Ok((
                r.get::<_, String>("message_id")?, r.get::<_, String>("room_id")?, r.get::<_, String>("channel_id")?,
                r.get::<_, String>("author_id")?, r.get::<_, String>("author_kind")?, r.get::<_, String>("recipient_ids_json")?,
                r.get::<_, String>("visibility")?, r.get::<_, String>("text")?, r.get::<_, String>("attachments_json")?,
                r.get::<_, String>("modality")?, r.get::<_, String>("source_event_id")?, r.get::<_, String>("render_status")?,
                r.get::<_, Option<String>>("reaction_lane_json")?, r.get::<_, Option<String>>("confidence")?,
                r.get::<_, i64>("is_demo")?, r.get::<_, Option<String>>("model_id")?, r.get::<_, i64>("seq")?,
                r.get::<_, i64>("chain_depth")?, r.get::<_, Option<String>>("author_name")?, r.get::<_, Option<String>>("author_icon")?,
                (r.get::<_, Option<i64>>("made_ms")?, r.get::<_, Option<String>>("made_thinking")?, r.get::<_, Option<i64>>("made_tokens")?),
                r.get::<_, Option<String>>("at")?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = vec![];
    for (mid, room, ch, aid, ak, rj, vis, text, aj, modality, sev, rs, lane, conf, demo, model, seq, depth, an, ai, made, at) in rows {
        let recipient_ids: Vec<String> = serde_json::from_str(&rj)?;
        let visibility: AudienceScope = parse_enum(&vis)?;
        let author_kind: OriginKind = parse_enum(&ak)?;
        let names = recipient_ids.iter().map(|r| crate::agent::display_name(conn, run_id, r)).collect();
        out.push(MessageView {
            author_name: an.unwrap_or_else(|| match author_kind {
                OriginKind::World => "World".into(),
                OriginKind::System => "System".into(),
                OriginKind::Tool => "Tool".into(),
                OriginKind::Narrator => "Narrator".into(),
                _ => aid.clone(),
            }),
            author_icon: ai.unwrap_or_default(),
            recipient_names: names,
            private: !matches!(visibility, AudienceScope::RoomMembers | AudienceScope::Public),
            chain_depth: depth,
            held: false,
            at,
            made: match made {
                (Some(ms), Some(t), thinking_tokens) => Some(Made { ms, thinking: parse_enum(&t)?, thinking_tokens }),
                _ => None,
            },
            record: MessageRecord {
                message_id: mid,
                room_id: room,
                channel_id: ch,
                author_id: aid,
                author_kind,
                recipient_ids,
                visibility,
                text,
                attachments: serde_json::from_str(&aj)?,
                modality: parse_enum(&modality)?,
                source_event_id: sev,
                render_status: parse_enum(&rs)?,
                reaction_lane: lane.map(|l| serde_json::from_str(&l)).transpose()?,
                confidence: conf.map(|c| parse_enum(&c)).transpose()?,
                is_demo: demo != 0,
                model_id: model,
                seq,
            },
        });
    }
    Ok(out)
}

/// Messages a viewer may see. `viewer = None` means operator view (everything, private flagged).
pub fn list_messages(conn: &Connection, run_id: &str, room_id: &str, viewer: Option<&str>, limit: i64) -> Result<Vec<MessageView>> {
    let limit = limit.clamp(1, 2000);
    let mut v = match viewer {
        None => load_messages(
            conn,
            run_id,
            &format!("{MESSAGES} WHERE m.run_id=?1 AND m.room_id=?2 ORDER BY m.seq DESC LIMIT ?3"),
            &[&run_id, &room_id, &limit],
        )?,
        Some(viewer) => load_messages(
            conn,
            run_id,
            &format!("{MESSAGES} WHERE m.run_id=?1 AND m.room_id=?2 AND EXISTS (
               SELECT 1 FROM observations o WHERE o.run_id=m.run_id AND o.observer_id=?3 AND o.kind='MESSAGE'
               AND json_extract(o.data_json,'$.message_id') = m.message_id)
             ORDER BY m.seq DESC LIMIT ?4"),
            &[&run_id, &room_id, &viewer, &limit],
        )?,
    };
    v.reverse();
    // Who else heard a bell or a voice through the wall tells where everybody is.
    if let Some(viewer) = viewer {
        for m in v.iter_mut().filter(|m| m.record.author_kind == OriginKind::World && m.record.recipient_ids.len() > 1) {
            let me = m.record.recipient_ids.iter().position(|r| r == viewer);
            m.recipient_names = me.and_then(|i| m.recipient_names.get(i).cloned()).into_iter().collect();
            m.record.recipient_ids = vec![viewer.to_string()];
        }
    }
    let blind = crate::rounds::open_since(conn, run_id, room_id)?;
    for m in v.iter_mut().filter(|m| crate::rounds::withheld(blind, None, &m.record)) {
        m.held = true;
        m.record.text.clear();
        m.record.attachments.clear();
        m.record.reaction_lane = None;
        m.record.confidence = None;
    }
    Ok(v)
}

pub fn get_message(conn: &Connection, run_id: &str, message_id: &str) -> Result<MessageView> {
    load_messages(
        conn,
        run_id,
        &format!("{MESSAGES} WHERE m.run_id=?1 AND m.message_id=?2"),
        &[&run_id, &message_id],
    )?
    .pop()
    .ok_or_else(|| CoreError::NotFound(format!("message {message_id}")))
}
