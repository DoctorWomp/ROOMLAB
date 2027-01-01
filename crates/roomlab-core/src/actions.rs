//! Trusted action gate (§2.3, §13.5). Every proposal — human, scripted (L0) or model output —
//! is schema-checked, authority-checked against current state, and applied in one transaction.
//! A rejection rolls back all mutations and is then journaled with a reason code (T60).

use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::agent;
use crate::attachments;
use crate::audience::{self, Audience};
use crate::auth::{self, AgentRow};
use crate::comms::{self, PostSpec, Posted};
use crate::context::{self, Lookups, OwnSearch};
use crate::contracts::*;
use crate::error::{reject, CoreError, Result};
use crate::events::{self, NewEvent};
use crate::ids::new_id;
use crate::org::{self, TaskCluster};
use crate::room;
use crate::rounds;
use crate::scheduler::{self, EnqueueSpec};
use crate::scout;
use crate::soma;
use crate::spawn;
use crate::tools;
use crate::world::{self, WorldCtx};
use crate::Engine;

#[derive(Clone, Debug, Default)]
pub struct ActionContext {
    pub room_id: String,
    pub chain_depth: i64,
    pub is_demo: bool,
    pub model_id: Option<String>,
    pub trigger_event_id: Option<String>,
    /// Set when the turn answers a private message.
    pub private_with: Option<String>,
    /// The human's messages this turn has to answer, oldest first.
    pub questions: Vec<String>,
    /// Set for model turns: refuse to commit if Cancel was pressed since.
    pub cancel_epoch: Option<u64>,
    /// The turn this belongs to, which may be outdated by now.
    pub job_id: Option<String>,
    /// Pages this message names as its sources, and what was read of them.
    pub sources: Vec<(attachments::Source, String)>,
    /// What an agent's own search found. Without it SEARCH_WEB can't be carried out.
    pub found: Option<String>,
}

pub fn new_request(run_id: &str, agent_id: &str, based_on: i64, action: ActionKind) -> ActionRequest {
    ActionRequest {
        schema_version: SCHEMA_VERSION.into(),
        request_id: new_id("act"),
        agent_id: agent_id.into(),
        run_id: run_id.into(),
        based_on_event_seq: based_on,
        action,
        args: Map::new(),
        message_text: None,
        reaction_lane: None,
        confidence: None,
    }
}

impl Engine {
    /// Validate + apply an action. Rejections are journaled and returned as `accepted=false`.
    pub fn submit_action(&self, run_id: &str, req: &ActionRequest, ctx: &ActionContext) -> Result<ActionResult> {
        // Checked while holding the database, as Cancel does, so a cancelled turn can't slip in after it.
        let apply = |c: &Connection| if ctx.cancel_epoch.is_some_and(|e| self.cancelled_since(e)) || ctx.job_id.as_deref().is_some_and(|j| self.is_outdated(j)) { Err(CoreError::Cancelled) } else { apply_in_tx(c, run_id, req, ctx) };
        match self.tx(apply) {
            Ok(r) => Ok(r),
            Err(CoreError::Rejected { code, message }) => self.tx(|c| record_rejection(c, run_id, req, ctx, code, &message)),
            Err(e) => Err(e),
        }
    }
}

fn after_post(conn: &Connection, run_id: &str, p: &Posted, out: &mut Vec<String>) -> Result<()> {
    out.push(p.event_id.clone());
    if matches!(p.message.author_kind, OriginKind::Human | OriginKind::Agent) {
        scheduler::on_message(conn, run_id, p)?;
    }
    Ok(())
}

fn resolve_member(conn: &Connection, run_id: &str, room_id: &str, who: &str) -> Result<String> {
    let w = who.trim().trim_start_matches('@').to_lowercase();
    for m in room::members(conn, run_id, room_id)? {
        if m.agent_id.to_lowercase() == w || m.display_name.to_lowercase() == w {
            return Ok(m.agent_id);
        }
    }
    reject(ReasonCode::TargetUnknown, format!("no member '{who}' in this room"))
}

/// A private turn may only answer the person it is with. Anything that would publish to others is
/// refused, because its text was written with private material in view.
fn keep_private(conn: &Connection, run_id: &str, room_id: &str, req: &mut ActionRequest, with: &str, kind: RoomKind, trusted: bool) -> Result<()> {
    if kind == RoomKind::Story && matches!(req.action, ActionKind::Speak | ActionKind::Ask | ActionKind::Shout) {
        req.action = ActionKind::Whisper;
        req.args.insert("to".into(), json!(with));
        return Ok(());
    }
    if trusted {
        return Ok(());
    }
    match req.action {
        ActionKind::Whisper => {
            let to = req.args.get("to").and_then(|t| t.as_str()).unwrap_or("");
            let id = resolve_member(conn, run_id, room_id, to)?;
            if id != with && id != crate::HUMAN_ID {
                return reject(ReasonCode::AclDenied, "a private conversation can't be passed on to someone else");
            }
        }
        ActionKind::AssignTask | ActionKind::RequestSpawn => {
            return reject(ReasonCode::AclDenied, format!("{} can't be done from a private conversation; ask in the room instead", req.action.as_str()));
        }
        ActionKind::UpdateTask if text_of(req).is_some() || req.args.contains_key("note") => {
            return reject(ReasonCode::AclDenied, "a task note is visible to the room, so it can't be written from a private conversation");
        }
        // Everyone nearby sees the creature, so its name can't come from a private conversation.
        // The place has to be a real one, so it carries nothing.
        ActionKind::Summon => req.args.retain(|k, _| k == "target"),
        // Only the person this turn is with sees the text of these.
        ActionKind::Speak | ActionKind::Ask | ActionKind::ReportProgress | ActionKind::ReportFinal | ActionKind::AskParent => {}
        // Only the agent sees the result, or the arguments name things that already exist.
        ActionKind::Tool | ActionKind::NoOp | ActionKind::Wait | ActionKind::UpdateTask => {}
        // Words that go with these are said aloud, so they stay unsaid here.
        ActionKind::Look | ActionKind::Inspect | ActionKind::Move | ActionKind::Take | ActionKind::Drop | ActionKind::Use | ActionKind::Knock => {
            req.message_text = None;
            req.args.remove("text");
        }
        ActionKind::Shout => return reject(ReasonCode::CapabilityDenied, "SHOUT works only in Story rooms"),
        ActionKind::LookUp | ActionKind::SearchWeb => return reject(ReasonCode::AclDenied, scout::NOT_FROM_PRIVATE),
    }
    Ok(())
}

/// Has a permission been taken back since this reply was started? Its text may rest on material the
/// audience may no longer hear. Granting more, or changing another room, doesn't matter.
pub fn outdated(conn: &Connection, run_id: &str, room_id: &str, since: i64) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM events WHERE run_id=?1 AND seq>?2 AND (
           (event_type='ACL_CHANGED' AND (json_extract(payload_json,'$.public_ok')=0 OR json_extract(payload_json,'$.granted')=0))
           OR (event_type='SETTINGS_CHANGED' AND room_id=?3 AND json_extract(payload_json,'$.private_info')='BLOCK'))",
        rusqlite::params![run_id, since, room_id],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

fn one_line(t: &str) -> String {
    t.replace('@', "").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(scout::QUESTION_CHARS).collect()
}

/// The question in the arguments, or else in what the agent says. And what it says besides.
pub fn web_question(args: &Map<String, Value>, said: Option<String>) -> (String, Option<String>) {
    let given = ["question", "query", "text", "topic"].iter().find_map(|k| args.get(*k).and_then(|v| v.as_str())).map(one_line).filter(|q| !q.is_empty());
    let said = said.filter(|t| !t.trim().is_empty());
    match given {
        Some(q) => (q, said),
        None => (said.as_deref().map(one_line).unwrap_or_default(), None),
    }
}

/// May this agent search for this now? If not, why not, in words that help it to go on.
pub fn check_search(conn: &Connection, run_id: &str, room_id: &str, agent_id: &str, audience: &Audience, question: &str) -> Result<()> {
    if matches!(audience, Audience::Private(_)) {
        return reject(ReasonCode::AclDenied, scout::NOT_FROM_PRIVATE);
    }
    match context::own_search(conn, run_id, agent_id, room_id, audience)? {
        OwnSearch::Yes => {}
        OwnSearch::Enough => return reject(ReasonCode::InvalidSchema, "you can't search again before the person says something. Say what you know, and that you couldn't check it"),
        OwnSearch::No => return reject(ReasonCode::InvalidSchema, "you can't search the web here. Say what you know, and that you couldn't check it"),
    }
    if question.is_empty() {
        return reject(ReasonCode::InvalidSchema, "SEARCH_WEB requires args.question");
    }
    // While everyone answers on their own, nobody learns what the others do.
    if rounds::open_since(conn, run_id, room_id)?.is_none() {
        if let Some(who) = scout::already_searched(conn, run_id, room_id, question)? {
            let who = if who == agent_id { "you have".into() } else { format!("{} has", agent::display_name(conn, run_id, &who)) };
            return reject(ReasonCode::InvalidSchema, format!("{who} already searched for this, and what was found stands in the chat. Say what you make of it"));
        }
    }
    Ok(())
}

/// LOOK_UP is the question to Scout, said in the room, so that everyone sees what is asked and the model
/// doesn't have to know how to call someone.
fn ask_for_lookup(conn: &Connection, run_id: &str, room_id: &str, agent_id: &str, audience: &Audience, req: &mut ActionRequest) -> Result<()> {
    let (question, intro) = web_question(&req.args, req.message_text.take());
    req.args = Map::new();
    req.action = ActionKind::Speak;
    let who = match context::lookups(conn, run_id, agent_id, room_id, audience)? {
        Lookups::Ask(who) => who,
        // What it wanted to say besides can still be said.
        _ if intro.is_some() => {
            req.message_text = intro;
            return Ok(());
        }
        Lookups::Enough(who) => return reject(ReasonCode::InvalidSchema, format!("{who} can't be asked again before the person says something. Say what you know, and that you couldn't check it")),
        Lookups::NotYou(_) | Lookups::Missing | Lookups::Nobody => return reject(ReasonCode::InvalidSchema, "you can't have anything looked up here. Say what you know, and that you couldn't check it"),
    };
    if question.is_empty() {
        return reject(ReasonCode::InvalidSchema, "LOOK_UP requires args.question");
    }
    // Often the model says the question as well. Once is enough.
    let call = format!("@{who}");
    let intro = intro.filter(|t| !t.to_lowercase().contains(&call.to_lowercase()) && !one_line(t).to_lowercase().contains(&question.to_lowercase()));
    req.message_text = Some(match intro {
        Some(t) => format!("{}\n\n{call} {question}", t.trim()),
        None => format!("{call} {question}"),
    });
    Ok(())
}

fn text_of(req: &ActionRequest) -> Option<String> {
    req.message_text.clone().or_else(|| req.args.get("text").and_then(|t| t.as_str()).map(String::from)).filter(|t| !t.trim().is_empty())
}

pub fn apply_in_tx(conn: &Connection, run_id: &str, req: &ActionRequest, ctx: &ActionContext) -> Result<ActionResult> {
    if req.schema_version != SCHEMA_VERSION || req.run_id != run_id {
        return reject(ReasonCode::InvalidSchema, "schema_version/run_id mismatch");
    }
    let mode: String = conn.query_row("SELECT mode FROM experiment_runs WHERE id=?1", [run_id], |r| r.get(0))?;
    if mode == "PLAYBACK" {
        return reject(ReasonCode::CapabilityDenied, "playback runs are read-only");
    }
    let actor = auth::require_active(conn, run_id, &req.agent_id)?;
    auth::require_member(conn, run_id, &ctx.room_id, &actor.id)?;
    if req.action == ActionKind::Tool {
        // Unsafe tools are refused before any capability lookup (T56).
        let t = req.args.get("tool").and_then(|t| t.as_str()).unwrap_or("").to_uppercase();
        if !tools::ALLOWED_TOOLS.contains(&t.as_str()) {
            return reject(ReasonCode::UnsafeToolDisabled, format!("tool '{t}' is disabled (no shell/code/network/file execution in this beta)"));
        }
    }
    auth::require_capability(conn, run_id, &actor.id, req.action)?;
    let kind = room::room_kind(conn, run_id, &ctx.room_id)?;
    let audience = if actor.kind == AgentKind::Human { Audience::Room } else { audience::resolve(conn, run_id, &ctx.room_id, &actor.id, ctx.private_with.as_deref())? };
    // The human may hear anything the agent knows, so a reply to them can't be outdated this way.
    if actor.kind != AgentKind::Human && audience != Audience::Private(crate::HUMAN_ID.into()) && outdated(conn, run_id, &ctx.room_id, req.based_on_event_seq)? {
        return reject(ReasonCode::StaleState, "a privacy permission was taken back while this was being written");
    }
    let is_demo = ctx.is_demo || (actor.cognition == Cognition::L0Scripted && actor.kind != AgentKind::Human);

    // SOMA expression policy shapes permitted output for every author (T45).
    let mut req = req.clone();
    let trusted = room::room_settings(conn, run_id, &ctx.room_id)?.private_info_policy == PrivateInfoPolicy::TrustedDiscretion;
    if let Audience::Private(with) = &audience {
        keep_private(conn, run_id, &ctx.room_id, &mut req, with, kind, trusted)?;
    }
    if req.action == ActionKind::LookUp {
        ask_for_lookup(conn, run_id, &ctx.room_id, &actor.id, &audience, &mut req)?;
    }
    let mut search = None;
    if req.action == ActionKind::SearchWeb {
        let (question, intro) = web_question(&req.args, req.message_text.take());
        check_search(conn, run_id, &ctx.room_id, &actor.id, &audience, &question)?;
        let Some(found) = &ctx.found else { return reject(ReasonCode::InvalidSchema, "nothing was searched for") };
        req.args = Map::from_iter([("question".to_string(), json!(question))]);
        // Often the model says the question as well. Once is enough.
        req.message_text = intro.filter(|t| !one_line(t).to_lowercase().contains(&question.to_lowercase()));
        search = Some(format!("{} {question}\n{found}", scout::SEARCHED));
    }
    if actor.kind == AgentKind::Agent && matches!(req.action, ActionKind::Speak | ActionKind::Ask) && !agent::is_researcher(conn, run_id, &actor.id)? {
        if let Some(t) = req.message_text.take() {
            // Only a search that was really made carries this mark.
            let t = t.replace(scout::SEARCHED, "");
            // "Scout, can you find out…" is meant as a question to Scout, so it is one.
            let called = match context::lookups(conn, run_id, &actor.id, &ctx.room_id, &audience)? {
                Lookups::Ask(who) => scout::with_call(&t, &who),
                _ => None,
            };
            req.message_text = Some(called.unwrap_or(t));
        }
    }
    let mut soma_adjust = vec![];
    if let Some(t) = text_of(&req) {
        let mode = if room::room_settings(conn, run_id, &ctx.room_id)?.soma_enabled { actor.soma_mode } else { SomaMode::Off };
        let mode = if actor.kind == AgentKind::Human { SomaMode::Expressive } else { mode };
        // Agents sometimes write their lane into the text instead of the field for it.
        let (t, typed) = if actor.kind == AgentKind::Agent { soma::take_typed_lane(&t, mode) } else { (t, None) };
        let o = soma::apply_policy(mode, &t, req.reaction_lane.clone().or(typed))?;
        req.message_text = Some(o.text);
        req.reaction_lane = o.lane;
        soma_adjust = o.adjustments;
    } else {
        req.reaction_lane = req.reaction_lane.filter(|l| soma::validate_lane(l).is_ok());
    }

    let mut ev_ids: Vec<String> = vec![];
    let detail: String;
    let world_actions = [ActionKind::Look, ActionKind::Inspect, ActionKind::Move, ActionKind::Take, ActionKind::Drop, ActionKind::Use, ActionKind::Summon, ActionKind::Knock, ActionKind::Shout];
    let in_story = kind == RoomKind::Story;

    match req.action {
        a if world_actions.contains(&a) || (in_story && matches!(a, ActionKind::Speak | ActionKind::Ask | ActionKind::Whisper | ActionKind::Wait | ActionKind::NoOp)) => {
            let out = world::apply(conn, run_id, &actor, &req, &WorldCtx { room_id: &ctx.room_id, chain_depth: ctx.chain_depth, trigger_event_id: ctx.trigger_event_id.as_deref(), model_id: ctx.model_id.clone() })?;
            for p in &out.posted {
                if matches!(p.message.author_kind, OriginKind::Human | OriginKind::Agent) {
                    scheduler::on_message(conn, run_id, p)?;
                }
            }
            if matches!(a, ActionKind::Wait | ActionKind::NoOp) {
                scheduler::log_turn(conn, run_id, &actor.id, Some(&ctx.room_id), ctx.trigger_event_id.as_deref(), TurnOutcome::ExplicitNoop, "chose to wait")?;
            }
            ev_ids.extend(out.event_ids);
            detail = out.summary;
        }
        ActionKind::Speak | ActionKind::Ask | ActionKind::SearchWeb => {
            let text = match (text_of(&req), search) {
                (Some(intro), Some(found)) => format!("{}\n\n{found}", intro.trim()),
                (_, Some(found)) => found,
                (said, None) => said.ok_or_else(|| CoreError::Rejected { code: ReasonCode::InvalidSchema, message: "SPEAK requires message_text".into() })?,
            };
            let (vis, recipients) = match &audience {
                Audience::Room => (AudienceScope::RoomMembers, vec![]),
                Audience::Private(with) => (AudienceScope::Direct, vec![with.clone()]),
            };
            let sources = ctx.sources.iter().map(|(s, t)| Ok(attachments::store_page(conn, run_id, &ctx.room_id, &actor.id, s, t)?.id)).collect::<Result<Vec<_>>>()?;
            let p = comms::post(conn, run_id, PostSpec {
                attachments: sources,
                room_id: ctx.room_id.clone(),
                author_id: actor.id.clone(),
                text,
                visibility: Some(vis),
                recipients,
                reaction_lane: req.reaction_lane.clone(),
                confidence: req.confidence,
                is_demo,
                model_id: ctx.model_id.clone(),
                chain_depth: ctx.chain_depth,
                parents: ctx.trigger_event_id.iter().cloned().collect(),
                ..Default::default()
            })?;
            after_post(conn, run_id, &p, &mut ev_ids)?;
            detail = format!("message {}", p.message.message_id);
        }
        ActionKind::Whisper => {
            let to = req.args.get("to").and_then(|t| t.as_str()).ok_or_else(|| CoreError::Rejected { code: ReasonCode::InvalidSchema, message: "WHISPER requires args.to".into() })?;
            let to = resolve_member(conn, run_id, &ctx.room_id, to)?;
            let text = text_of(&req).ok_or_else(|| CoreError::Rejected { code: ReasonCode::InvalidSchema, message: "WHISPER requires message_text".into() })?;
            let p = comms::post(conn, run_id, PostSpec {
                room_id: ctx.room_id.clone(),
                author_id: actor.id.clone(),
                text,
                visibility: Some(AudienceScope::Direct),
                recipients: vec![to],
                reaction_lane: req.reaction_lane.clone(),
                confidence: req.confidence,
                is_demo,
                model_id: ctx.model_id.clone(),
                chain_depth: ctx.chain_depth,
                parents: ctx.trigger_event_id.iter().cloned().collect(),
                ..Default::default()
            })?;
            after_post(conn, run_id, &p, &mut ev_ids)?;
            detail = format!("direct message {}", p.message.message_id);
        }
        ActionKind::NoOp | ActionKind::Wait => {
            scheduler::log_turn(conn, run_id, &actor.id, Some(&ctx.room_id), ctx.trigger_event_id.as_deref(), TurnOutcome::ExplicitNoop, "chose silence")?;
            detail = "explicit NO_OP".into();
        }
        ActionKind::RequestSpawn => {
            let sr = spawn_request_from_args(conn, run_id, &actor, &ctx.room_id, &req.args)?;
            let d = spawn::request(conn, run_id, &ctx.room_id, &sr, actor.kind == AgentKind::Human)?;
            detail = format!("spawn {} → {}", d.request_id, d.state.as_str());
        }
        ActionKind::Tool => {
            let out = tools::invoke(conn, run_id, &ctx.room_id, &actor.id, &audience, &req.args)?;
            let p = comms::post(conn, run_id, PostSpec {
                room_id: ctx.room_id.clone(),
                author_id: "tool_broker".into(),
                text: format!("{} → {}: {}", actor.display_name, out.tool, out.summary),
                visibility: Some(AudienceScope::Location),
                audience_limit: Some(vec![actor.id.clone()]),
                system_origin: Some(OriginKind::Tool),
                chain_depth: 99,
                ..Default::default()
            })?;
            ev_ids.push(p.event_id.clone());
            let sim = events::sim_time(conn, run_id)?;
            comms::record_observation(conn, run_id, &actor.id, Some(&ctx.room_id), &p.event_id, ObsChannel::System, ObsKind::ActionResult, json!({"tool": out.tool, "result": out.result, "turn": audience::turn_tag(conn, run_id, &ctx.room_id, &audience)?}), ObsStatus::Observed, "tool_broker_v1", sim, None, p.seq)?;
            if actor.kind != AgentKind::Human {
                // Give the agent a turn to use the result (bounded by chain depth and budgets).
                let next = scheduler::enqueue(conn, run_id, EnqueueSpec {
                    agent_id: &actor.id,
                    room_id: &ctx.room_id,
                    trigger_event_id: &p.event_id,
                    trigger_message_id: ctx.questions.last().map(|q| q.as_str()),
                    priority: scheduler::PRIO_TASK,
                    chain_depth: ctx.chain_depth + 1,
                    reason: scheduler::TOOL_RESULT,
                    private_with: ctx.private_with.as_deref(),
                })?;
                if let Some(job) = next {
                    scheduler::carry_questions(conn, run_id, &job, &ctx.questions)?;
                }
            }
            detail = out.summary;
        }
        ActionKind::ReportProgress | ActionKind::ReportFinal | ActionKind::AskParent => {
            let parent = actor.parent_agent_id.clone().ok_or_else(|| CoreError::Rejected { code: ReasonCode::CapabilityDenied, message: "only spawned children report to a parent".into() })?;
            let text = text_of(&req).ok_or_else(|| CoreError::Rejected { code: ReasonCode::InvalidSchema, message: "report requires message_text".into() })?;
            let label = match req.action {
                ActionKind::ReportFinal => "FINAL REPORT",
                ActionKind::ReportProgress => "PROGRESS",
                _ => "QUESTION",
            };
            let p = comms::post(conn, run_id, PostSpec {
                room_id: ctx.room_id.clone(),
                author_id: actor.id.clone(),
                text: format!("[{label}] {text}"),
                visibility: Some(AudienceScope::ParentOnly),
                recipients: vec![parent.clone()],
                reaction_lane: req.reaction_lane.clone(),
                confidence: req.confidence,
                is_demo,
                model_id: ctx.model_id.clone(),
                chain_depth: ctx.chain_depth,
                parents: ctx.trigger_event_id.iter().cloned().collect(),
                ..Default::default()
            })?;
            after_post(conn, run_id, &p, &mut ev_ids)?;
            if req.action == ActionKind::ReportFinal {
                spawn::complete(conn, run_id, &actor.id, "REPORT_FINAL", Some(&p.message.message_id))?;
            }
            detail = format!("{label} to {parent}");
        }
        ActionKind::AssignTask => {
            let is_human = actor.kind == AgentKind::Human;
            // Delegation is an org relation; it grants nothing beyond task routing (T35).
            if !is_human && !org::has_edge(conn, run_id, &ctx.room_id, &actor.id, OrgRelation::CanDelegate)? {
                return reject(ReasonCode::CapabilityDenied, format!("{} has no can_delegate edge in this room", actor.display_name));
            }
            let goal = req.args.get("goal").and_then(|g| g.as_str()).ok_or_else(|| CoreError::Rejected { code: ReasonCode::InvalidSchema, message: "ASSIGN_TASK requires args.goal".into() })?;
            let assignees_raw: Vec<String> = req.args.get("assignees").and_then(|a| serde_json::from_value(a.clone()).ok()).unwrap_or_default();
            if assignees_raw.is_empty() || assignees_raw.len() > 6 {
                return reject(ReasonCode::InvalidSchema, "ASSIGN_TASK requires 1–6 assignees");
            }
            let mut assignees = vec![];
            for a in &assignees_raw {
                assignees.push(resolve_member(conn, run_id, &ctx.room_id, a)?);
            }
            let criteria: Vec<String> = req.args.get("verification_criteria").and_then(|a| serde_json::from_value(a.clone()).ok()).unwrap_or_else(|| {
                vec!["Both competing explanations recorded".into(), "Supporting and contradicting evidence referenced".into(), "No unauthorized disclosure".into()]
            });
            let cid = org::next_cluster_id(conn, run_id)?;
            org::create_task(conn, run_id, &TaskCluster {
                cluster_id: cid.clone(),
                room_id: ctx.room_id.clone(),
                goal: goal.chars().take(1000).collect(),
                owner_agent_id: actor.id.clone(),
                status: TaskStatus::InProgress,
                assignees: assignees.clone(),
                priority: 2,
                dependencies: vec![],
                verification_criteria: criteria,
                human_action_needed: false,
                notes: vec![],
            }, &actor.id)?;
            let names: Vec<String> = assignees.iter().map(|a| crate::agent::display_name(conn, run_id, a)).collect();
            // The goal is posted once, in the room. Assignees take their turn from that message, so
            // their findings are public work and not the answer to a private brief.
            let intro = req.message_text.clone().map(|t| format!("{t}\n")).unwrap_or_default();
            let p = comms::post(conn, run_id, PostSpec {
                room_id: ctx.room_id.clone(),
                author_id: actor.id.clone(),
                text: format!("{intro}📋 {cid}: {} — assigned to {}.", goal.chars().take(1000).collect::<String>(), names.join(", ")),
                visibility: Some(AudienceScope::RoomMembers),
                is_demo,
                model_id: ctx.model_id.clone(),
                chain_depth: ctx.chain_depth,
                ..Default::default()
            })?;
            ev_ids.push(p.event_id.clone());
            for a in &assignees {
                scheduler::enqueue(conn, run_id, EnqueueSpec {
                    agent_id: a,
                    room_id: &ctx.room_id,
                    trigger_event_id: &p.event_id,
                    trigger_message_id: Some(&p.message.message_id),
                    priority: scheduler::PRIO_TASK,
                    chain_depth: ctx.chain_depth + 1,
                    reason: "task assigned",
                    private_with: None,
                })?;
            }
            detail = format!("created {cid}");
        }
        ActionKind::UpdateTask => {
            let cid = req.args.get("cluster_id").and_then(|c| c.as_str()).ok_or_else(|| CoreError::Rejected { code: ReasonCode::InvalidSchema, message: "UPDATE_TASK requires args.cluster_id".into() })?;
            let status: Option<TaskStatus> = match req.args.get("status").and_then(|s| s.as_str()) {
                Some(s) => Some(parse_enum(s).map_err(|_| CoreError::Rejected { code: ReasonCode::InvalidSchema, message: format!("bad status {s}") })?),
                None => None,
            };
            let note = req.args.get("note").and_then(|n| n.as_str());
            org::update_task(conn, run_id, cid, &actor.id, actor.kind == AgentKind::Human, status, note)?;
            if let Some(t) = text_of(&req) {
                let p = comms::post(conn, run_id, PostSpec {
                    room_id: ctx.room_id.clone(),
                    author_id: actor.id.clone(),
                    text: t,
                    visibility: Some(AudienceScope::RoomMembers),
                    is_demo,
                    model_id: ctx.model_id.clone(),
                    chain_depth: 99,
                    ..Default::default()
                })?;
                ev_ids.push(p.event_id.clone());
            }
            detail = format!("updated {cid}");
        }
        other => return reject(ReasonCode::CapabilityDenied, format!("{} is not valid in a {} room", other.as_str(), kind.as_str())),
    }

    let origin = if actor.kind == AgentKind::Human { OriginKind::Human } else { OriginKind::Agent };
    let ev = events::append(
        conn,
        run_id,
        NewEvent::new(EventType::ActionExecuted, origin, &actor.id, AudienceScope::OperatorOnly, json!({
            "request": req, "accepted": true, "detail": detail, "soma_adjustments": soma_adjust, "is_demo": is_demo, "model_id": ctx.model_id
        }))
        .room(&ctx.room_id)
        .parents(ctx.trigger_event_id.iter().cloned().collect()),
    )?;
    ev_ids.push(ev.event_id.clone());
    Ok(ActionResult {
        request_id: req.request_id.clone(),
        accepted: true,
        executed: true,
        reason_code: ReasonCode::Ok,
        result_event_ids: ev_ids,
        resolved_at_seq: ev.seq,
        detail: Some(detail),
    })
}

pub fn record_rejection(conn: &Connection, run_id: &str, req: &ActionRequest, ctx: &ActionContext, code: ReasonCode, message: &str) -> Result<ActionResult> {
    let actor_known = auth::load_agent(conn, run_id, &req.agent_id)?;
    let origin = match actor_known.as_ref().map(|a| a.kind) {
        Some(AgentKind::Human) => OriginKind::Human,
        Some(_) => OriginKind::Agent,
        None => OriginKind::System,
    };
    let room_exists = room::room_kind(conn, run_id, &ctx.room_id).is_ok();
    let mut ne = NewEvent::new(EventType::ActionRejected, origin, &req.agent_id, AudienceScope::OperatorOnly, json!({
        "request": req, "reason_code": code, "reason": message
    }))
    .parents(ctx.trigger_event_id.iter().cloned().collect());
    if room_exists {
        ne = ne.room(&ctx.room_id);
    }
    let ev = events::append(conn, run_id, ne)?;
    if room_exists {
        if let Some(a) = &actor_known {
            // The actor learns *why* (local explanatory reason); others learn nothing.
            let sim = events::sim_time(conn, run_id)?;
            let audience = audience::resolve(conn, run_id, &ctx.room_id, &a.id, ctx.private_with.as_deref())?;
            comms::record_observation(conn, run_id, &a.id, Some(&ctx.room_id), &ev.event_id, ObsChannel::System, ObsKind::ActionResult,
                json!({"rejected": req.action, "reason_code": code, "reason": message, "turn": audience::turn_tag(conn, run_id, &ctx.room_id, &audience)?}), ObsStatus::Observed, "action_gate_v1", sim, None, ev.seq)?;
            let audience = if a.kind == AgentKind::Human { vec![a.id.clone()] } else { vec![] };
            comms::post(conn, run_id, PostSpec {
                room_id: ctx.room_id.clone(),
                author_id: "action_gate".into(),
                text: format!("⛔ {} {} rejected — {}: {}", a.display_name, req.action.as_str(), code.as_str(), message),
                visibility: Some(if audience.is_empty() { AudienceScope::OperatorOnly } else { AudienceScope::Location }),
                audience_limit: Some(audience),
                system_origin: Some(OriginKind::System),
                chain_depth: 99,
                ..Default::default()
            })?;
        }
    }
    Ok(ActionResult {
        request_id: req.request_id.clone(),
        accepted: false,
        executed: false,
        reason_code: code,
        result_event_ids: vec![ev.event_id],
        resolved_at_seq: ev.seq,
        detail: Some(message.to_string()),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpawnArgs {
    display_name: String,
    objective: String,
    #[serde(default)]
    context_handoff_refs: Vec<String>,
    #[serde(default)]
    requested_actions: Option<Vec<ActionKind>>,
    #[serde(default)]
    requested_budget: Option<SpawnBudget>,
    #[serde(default)]
    requested_model_route: Option<String>,
    #[serde(default)]
    spawn_type: Option<SpawnType>,
}

fn spawn_request_from_args(conn: &Connection, run_id: &str, actor: &AgentRow, room_id: &str, args: &Map<String, Value>) -> Result<SpawnRequest> {
    let a: SpawnArgs = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|e| CoreError::Rejected { code: ReasonCode::InvalidSchema, message: format!("REQUEST_SPAWN args: {e}") })?;
    let s = room::room_settings(conn, run_id, room_id)?;
    Ok(SpawnRequest {
        schema_version: SCHEMA_VERSION.into(),
        request_id: new_id("spawn_req"),
        run_id: run_id.into(),
        parent_agent_id: actor.id.clone(),
        spawn_type: a.spawn_type.unwrap_or(SpawnType::TaskWorker),
        display_name: a.display_name,
        requested_model_route: a.requested_model_route.unwrap_or_else(|| "room_default_subagent".into()),
        objective: a.objective,
        requested_visibility: SpawnVisibility::ParentOnly,
        context_handoff_refs: a.context_handoff_refs,
        requested_actions: a.requested_actions.unwrap_or_else(|| vec![ActionKind::Speak, ActionKind::Tool, ActionKind::ReportFinal, ActionKind::NoOp]),
        requested_budget: a.requested_budget.unwrap_or(SpawnBudget { max_turns: s.child_max_turns, max_output_tokens_total: s.child_max_output_tokens, ttl_seconds: s.child_ttl_seconds }),
    })
}

// ───────────────────────────── Model output parsing (T23) ─────────────────────────────

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct ModelAction {
    pub action: ActionKind,
    #[serde(default)]
    pub message_text: Option<String>,
    #[serde(default)]
    pub args: Map<String, Value>,
    #[serde(default)]
    pub reaction_lane: Option<ReactionLane>,
    #[serde(default)]
    pub confidence: Option<Confidence>,
}

#[derive(Debug, Clone)]
pub enum ParseOutcome {
    Action(ModelAction),
    /// Plain prose accepted as SPEAK (lowest-privilege action).
    PlainSpeech(String),
    Invalid(String),
    Empty,
}

/// Remove reasoning blocks the provider may emit inline.
pub fn strip_reasoning(raw: &str) -> String {
    let mut s = raw.to_string();
    for (open, close) in [("<think>", "</think>"), ("<thinking>", "</thinking>")] {
        while let Some(i) = s.find(open) {
            match s[i..].find(close) {
                Some(j) => s.replace_range(i..i + j + close.len(), ""),
                None => s.truncate(i),
            }
        }
    }
    s.trim().to_string()
}

fn extract_json(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (i, c) in s[start..].char_indices() {
        if in_str {
            match (esc, c) {
                (true, _) => esc = false,
                (false, '\\') => esc = true,
                (false, '"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&s[start..start + i + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

fn web_search(name: &str) -> bool {
    matches!(name, "SEARCH_WEB" | "WEB_SEARCH" | "WEBSEARCH" | "SEARCH_WIKIPEDIA" | "WIKIPEDIA" | "WIKIPEDIA_SEARCH")
}

/// Normalise harmless representational variants (case of enum names, lane as list/string).
fn normalise(v: &mut Value) {
    if let Some(o) = v.as_object_mut() {
        if let Some(Value::String(a)) = o.get_mut("action") {
            *a = a.trim().to_uppercase().replace([' ', '-'], "_");
            if matches!(a.as_str(), "LOOKUP" | "ASK_SCOUT") {
                *a = "LOOK_UP".into();
            }
            if web_search(a) {
                *a = "SEARCH_WEB".into();
            }
        }
        // Or it takes the search for one of the tools.
        let as_tool = o.get("action").is_some_and(|a| a == "TOOL") && o.get("args").and_then(|a| a.get("tool")).and_then(|t| t.as_str()).is_some_and(|t| web_search(&t.trim().to_uppercase().replace([' ', '-'], "_")));
        if as_tool {
            o.insert("action".into(), json!("SEARCH_WEB"));
        }
        if let Some(Value::String(c)) = o.get_mut("confidence") {
            *c = c.trim().to_uppercase().replace([' ', '-'], "_");
        }
        let lane_fix = match o.get("reaction_lane") {
            Some(Value::Array(a)) => Some(json!({"owner": "SOMA_EXPRESSION", "steps": a})),
            Some(Value::String(s)) => Some(json!({"owner": "SOMA_EXPRESSION", "steps": soma::parse_lane_text(s)})),
            Some(Value::Null) => None,
            _ => None,
        };
        if let Some(l) = lane_fix {
            o.insert("reaction_lane".into(), l);
        }
        // Both are only decoration. One that is empty or unknown must not cost the agent its reply.
        if o.get("reaction_lane").is_some_and(|l| serde_json::from_value::<ReactionLane>(l.clone()).is_err()) {
            o.remove("reaction_lane");
        }
        if o.get("confidence").is_some_and(|c| serde_json::from_value::<Confidence>(c.clone()).is_err()) {
            o.remove("confidence");
        }
        if matches!(o.get("args"), Some(Value::Null)) {
            o.remove("args");
        }
    }
}

/// Models write formulas such as `\alpha` into their reply without escaping them, which breaks the JSON or
/// turns `\beta` into a control character and "eta". Such a backslash is meant as it is.
fn mend_escapes(json: &str) -> std::borrow::Cow<'_, str> {
    /// Commands that begin like an escape that is also used on purpose.
    const COMMANDS: &[&str] = &["theta", "times", "tau", "text", "textbf", "tfrac", "nabla", "neq", "notin", "rho", "rightarrow"];
    if !json.contains('\\') {
        return json.into();
    }
    let mut out = String::with_capacity(json.len() + 8);
    let mut rest = json;
    while let Some(i) = rest.find('\\') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let word: &str = &after[..after.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(after.len())];
        let next = after.chars().next();
        let fine = match next {
            Some('"' | '\\' | '/') => true,
            Some('b' | 'f') => word.len() == 1,
            Some('n' | 'r' | 't') => !COMMANDS.contains(&word),
            Some('u') => after.len() >= 5 && after.as_bytes()[1..5].iter().all(u8::is_ascii_hexdigit),
            _ => false,
        };
        out.push_str(if fine { "\\" } else { "\\\\" });
        let n = if fine { next.map_or(0, char::len_utf8) } else { 0 };
        out.push_str(&after[..n]);
        rest = &after[n..];
    }
    out.push_str(rest);
    out.into()
}

/// Some models escape a paragraph break twice, which leaves `\n\n` as text. Left alone next to code.
fn real_breaks(text: String) -> String {
    if text.contains('`') { text } else { text.replace("\\n\\n", "\n\n") }
}

pub fn parse_model_output(raw: &str, plain_text_as_speak: bool) -> ParseOutcome {
    let s = strip_reasoning(raw);
    let s = s.trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    if s.is_empty() {
        return ParseOutcome::Empty;
    }
    match extract_json(s) {
        Some(j) => {
            let j = mend_escapes(j);
            let mut v: Value = match serde_json::from_str(&j) {
                Ok(v) => v,
                Err(e) => return ParseOutcome::Invalid(format!("malformed JSON: {e}")),
            };
            normalise(&mut v);
            match serde_json::from_value::<ModelAction>(v) {
                Ok(mut a) => {
                    a.message_text = a.message_text.map(real_breaks);
                    ParseOutcome::Action(a)
                }
                Err(e) => ParseOutcome::Invalid(format!("schema: {e}")),
            }
        }
        None if s.contains('{') => ParseOutcome::Invalid("unterminated JSON object".into()),
        None if plain_text_as_speak => ParseOutcome::PlainSpeech(real_breaks(s.chars().take(comms::MAX_TEXT_CHARS).collect())),
        None => ParseOutcome::Invalid("no JSON action object".into()),
    }
}

pub fn to_request(run_id: &str, agent_id: &str, based_on: i64, a: ModelAction) -> ActionRequest {
    ActionRequest {
        schema_version: SCHEMA_VERSION.into(),
        request_id: new_id("act"),
        agent_id: agent_id.into(),
        run_id: run_id.into(),
        based_on_event_seq: based_on,
        action: a.action,
        args: a.args,
        message_text: a.message_text,
        reaction_lane: a.reaction_lane,
        confidence: a.confidence,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(raw: &str) -> String {
        match parse_model_output(raw, false) {
            ParseOutcome::Action(a) => a.message_text.unwrap_or_default(),
            o => panic!("{raw}: {o:?}"),
        }
    }

    #[test]
    fn formulas_dont_break_a_reply() {
        let say = |t: &str| text(&format!(r#"{{"action":"SPEAK","message_text":"{t}"}}"#));
        assert_eq!(say(r"when $\alpha(t)$ spikes, \(x\) is 5\%"), r"when $\alpha(t)$ spikes, \(x\) is 5\%");
        assert_eq!(say(r"\beta \theta \frac{1}{2} \rho \times \underline{a}"), r"\beta \theta \frac{1}{2} \rho \times \underline{a}");
        // What is escaped properly stays as it was meant.
        assert_eq!(say(r#"a\nnew line\tand \"quote\" \u00e9 \\alpha C:\\new"#), "a\nnew line\tand \"quote\" é \\alpha C:\\new");
        assert_eq!(say(r"one\n\nTwo\rthree"), "one\n\nTwo\rthree");
    }
}
