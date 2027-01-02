//! Event-driven turn scheduler (§8.3–8.4). Identity residency ≠ queued job ≠ active generation.
//! - Cheap eligibility rules (mention / direct / human prompt / task) — no LLM call to decide.
//! - One RUNNING job per agent. A message the human addressed to an agent always gets its own turn;
//!   other offers of the same kind are merged, and the merged turn is shown every message.
//! - Several agents may use the model at once, except where turn order matters (see `claim`).
//! - After each message from the human, agents in a Commons room answer in a new order (`shuffle`).
//! - With blind first answers on, they answer without seeing each other (`rounds`).
//! - In an open chat room agents also answer each other, one at a time and only so often (`listeners`).
//! - Priority with fairness aging; chain-depth cap stops agent↔agent ping-pong (T17).
//! - Run budgets are checked before work is queued and charged after (T25).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auth;
use crate::comms::{self, Posted};
use crate::contracts::*;
use crate::error::Result;
use crate::events::{self, NewEvent};
use crate::ids::{new_id, now_ms, sha256_hex};
use crate::room;
use crate::rounds;
use crate::webaccess;

pub const PRIO_HUMAN_DIRECT: i64 = 0;
pub const PRIO_TASK: i64 = 1;
pub const PRIO_GROUP: i64 = 2;
pub const PRIO_AMBIENT: i64 = 3;
/// Open chat: how long agents go on among themselves until the human says something again.
pub struct Talk {
    /// Replies they may add after everyone who was asked has had a turn, and each time someone brought something up.
    pub follow_ups: i64,
    /// How often they may bring something up unasked.
    pub openers: i64,
    /// How long it must be quiet before that.
    pub quiet_ms: i64,
}

impl Talk {
    pub fn of(length: TalkLength) -> Talk {
        match length {
            TalkLength::Short => Talk { follow_ups: OPEN_FOLLOW_UPS, openers: MAX_OPENERS, quiet_ms: QUIET_MS },
            TalkLength::Long => Talk { follow_ups: 5, openers: 8, quiet_ms: 45 * 1000 },
            TalkLength::UntilPaused => Talk { follow_ups: 5, openers: i64::MAX, quiet_ms: 45 * 1000 },
        }
    }
}

/// The short talk, which is the default.
pub const OPEN_FOLLOW_UPS: i64 = 3;
pub const MAX_OPENERS: i64 = 2;
pub const QUIET_MS: i64 = 90 * 1000;
/// After this many turns in a row that brought nothing up, the chat has run dry.
pub const DRY: i64 = 3;
/// After how long without anyone the chat counts as over.
pub const CHAT_OVER_MS: i64 = 10 * 60 * 1000;
/// Why an agent gets a turn when nobody has said anything for a while.
pub const QUIET_ROOM: &str = "the chat went quiet";
/// Why an agent gets a turn after the human spoke to the room.
pub const GROUP_TURN: &str = "group turn offered (human message)";
/// How the outcome of a turn begins when no model answered.
pub const MODEL_UNAVAILABLE: &str = "MODEL_UNAVAILABLE";
/// Why an agent gets a turn after another agent spoke in an open chat.
pub const CONVERSATION: &str = "conversation";
/// Why an agent gets a turn after using a tool.
pub const TOOL_RESULT: &str = "tool result";
pub const DIRECT: &str = "direct message";
/// Default job deadline: queued work older than this becomes STALE rather than running late.
pub const JOB_DEADLINE_MS: i64 = 10 * 60 * 1000;
/// Questions from the human wait much longer: a late answer beats a silently dropped question.
pub const QUESTION_DEADLINE_MS: i64 = 24 * 60 * 60 * 1000;
/// Separate turns one agent can owe the human in one room. Beyond this they share the last turn.
pub const MAX_QUESTIONS: i64 = 8;

/// Which queued turns a worker may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Any,
    /// Demo agents, which need no model.
    Scripted,
    Model,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Job {
    pub job_id: String,
    pub run_id: String,
    pub agent_id: String,
    pub room_id: String,
    pub trigger_event_id: String,
    pub trigger_message_id: Option<String>,
    pub observation_cursor: i64,
    pub revision: i64,
    pub priority: i64,
    pub token_ceiling: i64,
    pub chain_depth: i64,
    pub reason: String,
    /// Set when this turn answers a private message: the reply goes only to this identity.
    #[serde(default)]
    pub private_with: Option<String>,
    /// Earlier messages merged into this turn, oldest first.
    #[serde(default)]
    pub merged: Vec<String>,
    pub enqueued_seq: i64,
    pub enqueued_wall_ms: i64,
    pub deadline_wall_ms: i64,
    /// Answers without seeing what other agents said after this event.
    #[serde(default)]
    pub blind_since: Option<i64>,
}

pub fn log_turn(conn: &Connection, run_id: &str, agent_id: &str, room_id: Option<&str>, trigger: Option<&str>, outcome: TurnOutcome, detail: &str) -> Result<()> {
    let seq = events::current_seq(conn, run_id)?;
    conn.execute(
        "INSERT INTO turn_log(run_id, id, agent_id, room_id, trigger_event_id, outcome, detail, seq) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![run_id, new_id("turn"), agent_id, room_id, trigger, outcome.as_str(), detail, seq],
    )?;
    Ok(())
}

#[derive(Clone, Debug)]
pub struct RunBudgetState {
    pub budget_tokens: i64,
    pub used_tokens: i64,
    pub budget_turns: i64,
    pub used_turns: i64,
    pub max_chain_depth: i64,
    pub paused: bool,
}

impl RunBudgetState {
    pub fn tokens_left(&self) -> i64 {
        (self.budget_tokens - self.used_tokens).max(0)
    }
    pub fn turns_left(&self) -> i64 {
        (self.budget_turns - self.used_turns).max(0)
    }
}

pub fn budget_state(conn: &Connection, run_id: &str) -> Result<RunBudgetState> {
    Ok(conn.query_row(
        "SELECT budget_output_tokens, used_output_tokens, budget_turns, used_turns, max_chain_depth, paused FROM experiment_runs WHERE id=?1",
        params![run_id],
        |r| {
            Ok(RunBudgetState {
                budget_tokens: r.get(0)?,
                used_tokens: r.get(1)?,
                budget_turns: r.get(2)?,
                used_turns: r.get(3)?,
                max_chain_depth: r.get(4)?,
                paused: r.get::<_, i64>(5)? != 0,
            })
        },
    )?)
}

/// Post-call accounting. Usage is recorded as measured; remaining budget saturates at zero.
pub fn charge(conn: &Connection, run_id: &str, agent_id: &str, prompt_tokens: i64, output_tokens: i64, is_demo: bool) -> Result<()> {
    let out = output_tokens.max(0);
    conn.execute(
        "UPDATE experiment_runs SET used_turns = used_turns + 1, used_output_tokens = used_output_tokens + ?2 WHERE id=?1",
        params![run_id, out],
    )?;
    conn.execute("INSERT OR IGNORE INTO runtime_usage(run_id, agent_id) VALUES (?1,?2)", params![run_id, agent_id])?;
    if is_demo {
        conn.execute("UPDATE runtime_usage SET demo_turns = demo_turns + 1 WHERE run_id=?1 AND agent_id=?2", params![run_id, agent_id])?;
    } else {
        conn.execute(
            "UPDATE runtime_usage SET calls = calls + 1, prompt_tokens = prompt_tokens + ?3, output_tokens = output_tokens + ?4 WHERE run_id=?1 AND agent_id=?2",
            params![run_id, agent_id, prompt_tokens.max(0), out],
        )?;
    }
    // Child budget accounting (spawn instances).
    conn.execute(
        "UPDATE spawn_instances SET turns_used = turns_used + 1, tokens_used = tokens_used + ?3 WHERE run_id=?1 AND child_agent_id=?2",
        params![run_id, agent_id, out],
    )?;
    Ok(())
}

/// Requests RoomLab makes on the side for an agent. They cost tokens but aren't turns.
pub fn charge_aside(conn: &Connection, run_id: &str, agent_id: &str, calls: i64, prompt_tokens: i64, output_tokens: i64) -> Result<()> {
    conn.execute("UPDATE experiment_runs SET used_output_tokens = used_output_tokens + ?2 WHERE id=?1", params![run_id, output_tokens.max(0)])?;
    conn.execute("INSERT OR IGNORE INTO runtime_usage(run_id, agent_id) VALUES (?1,?2)", params![run_id, agent_id])?;
    conn.execute(
        "UPDATE runtime_usage SET calls = calls + ?3, prompt_tokens = prompt_tokens + ?4, output_tokens = output_tokens + ?5 WHERE run_id=?1 AND agent_id=?2",
        params![run_id, agent_id, calls, prompt_tokens.max(0), output_tokens.max(0)],
    )?;
    Ok(())
}

pub struct EnqueueSpec<'a> {
    pub agent_id: &'a str,
    pub room_id: &'a str,
    pub trigger_event_id: &'a str,
    pub trigger_message_id: Option<&'a str>,
    pub priority: i64,
    pub chain_depth: i64,
    pub reason: &'a str,
    pub private_with: Option<&'a str>,
}

pub fn enqueue(conn: &Connection, run_id: &str, s: EnqueueSpec) -> Result<Option<String>> {
    let Some(agent) = auth::load_agent(conn, run_id, s.agent_id)? else { return Ok(None) };
    let room = Some(s.room_id);
    let trig = Some(s.trigger_event_id);
    if agent.kind == AgentKind::Human {
        return Ok(None);
    }
    if agent.status != AgentStatus::Active {
        log_turn(conn, run_id, s.agent_id, room, trig, TurnOutcome::SuppressedByPolicy, &format!("identity {}", agent.status.as_str()))?;
        return Ok(None);
    }
    let b = budget_state(conn, run_id)?;
    if s.chain_depth > b.max_chain_depth {
        log_turn(conn, run_id, s.agent_id, room, trig, TurnOutcome::SuppressedByPolicy, &format!("autonomous chain depth {} > cap {}", s.chain_depth, b.max_chain_depth))?;
        return Ok(None);
    }
    if b.turns_left() == 0 || (agent.cognition.uses_model() && b.tokens_left() == 0) {
        log_turn(conn, run_id, s.agent_id, room, trig, TurnOutcome::SuppressedByPolicy, "BUDGET_EXHAUSTED")?;
        return Ok(None);
    }
    // Child turn/TTL caps.
    let child: Option<(i64, i64, i64, i64, String)> = conn
        .query_row(
            "SELECT turns_used, max_turns, tokens_used, max_tokens, state FROM spawn_instances WHERE run_id=?1 AND child_agent_id=?2",
            params![run_id, s.agent_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    if let Some((tu, mt, toku, mtok, state)) = &child {
        if state != "ACTIVE" || tu >= mt || toku >= mtok {
            log_turn(conn, run_id, s.agent_id, room, trig, TurnOutcome::SuppressedByPolicy, "child budget/turn cap or not active")?;
            return Ok(None);
        }
    }
    // Merge offers of the same kind, for the same room and audience. Casual offers (group turns and
    // agents mentioning each other) count as one kind. A question from the human isn't merged until the agent owes MAX_QUESTIONS,
    // and then only with another question: nothing else may take over a turn that owes the human an answer.
    let question = s.priority == PRIO_HUMAN_DIRECT && s.trigger_message_id.is_some();
    let owed: i64 = if question {
        conn.query_row(
            "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND agent_id=?2 AND status='QUEUED' AND room_id=?3 AND private_with IS ?4 AND priority=?5",
            params![run_id, s.agent_id, s.room_id, s.private_with, PRIO_HUMAN_DIRECT],
            |r| r.get(0),
        )?
    } else {
        0
    };
    let existing: Option<(String, i64, Option<String>, String)> = if question && owed < MAX_QUESTIONS {
        None
    } else {
        conn.query_row(
            "SELECT job_id, priority, trigger_message_id, merged_json FROM jobs WHERE run_id=?1 AND agent_id=?2 AND status='QUEUED' AND room_id=?3 AND private_with IS ?4
               AND (reason=?5 OR (priority>=?6 AND ?7>=?6)) AND (priority=?8)=?9 ORDER BY enqueued_seq DESC LIMIT 1",
            params![run_id, s.agent_id, s.room_id, s.private_with, s.reason, PRIO_GROUP, s.priority, PRIO_HUMAN_DIRECT, s.priority == PRIO_HUMAN_DIRECT],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
    };
    let seq = events::current_seq(conn, run_id)?;
    if let Some((jid, prio, earlier, merged)) = existing {
        let mut merged: Vec<String> = serde_json::from_str(&merged)?;
        merged.extend(earlier.filter(|m| Some(m.as_str()) != s.trigger_message_id));
        conn.execute(
            "UPDATE jobs SET trigger_event_id=?3, trigger_message_id=?4, observation_cursor=?5, priority=?6, chain_depth=?7, merged_json=?8, reason=?9 WHERE run_id=?1 AND job_id=?2",
            params![run_id, jid, s.trigger_event_id, s.trigger_message_id, seq, prio.min(s.priority), s.chain_depth, serde_json::to_string(&merged)?, s.reason],
        )?;
        log_turn(conn, run_id, s.agent_id, room, trig, TurnOutcome::Coalesced, &format!("merged into {jid}"))?;
        return Ok(Some(jid));
    }
    let token_ceiling = crate::agent::get_profile(conn, run_id, s.agent_id)
        .map(|p| p.limits.turn_output_tokens)
        .unwrap_or(200)
        .min(b.tokens_left().max(1));
    let revision: i64 = conn
        .query_row("SELECT rule_revision FROM rooms WHERE run_id=?1 AND id=?2", params![run_id, s.room_id], |r| r.get(0))
        .optional()?
        .unwrap_or(1);
    let job_id = new_id("job");
    let now = now_ms();
    // A public turn that comes up during a blind round, such as one that uses a tool's result, is part of it.
    let blind = if s.private_with.is_none() && agent.parent_agent_id.is_none() { rounds::open_since(conn, run_id, s.room_id)? } else { None };
    conn.execute(
        "INSERT INTO jobs(run_id, job_id, agent_id, room_id, trigger_event_id, trigger_message_id, observation_cursor, revision, priority, token_ceiling, status, chain_depth, reason, enqueued_seq, enqueued_wall_ms, deadline_wall_ms, private_with, blind_since)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'QUEUED',?11,?12,?13,?14,?15,?16,?17)",
        params![run_id, job_id, s.agent_id, s.room_id, s.trigger_event_id, s.trigger_message_id, seq, revision, s.priority, token_ceiling, s.chain_depth, s.reason, seq, now, now + if question { QUESTION_DEADLINE_MS } else { JOB_DEADLINE_MS }, s.private_with, blind],
    )?;
    events::append(
        conn,
        run_id,
        NewEvent::new(EventType::JobQueued, OriginKind::System, "scheduler", AudienceScope::OperatorOnly, json!({
            "job_id": job_id, "agent_id": s.agent_id, "priority": s.priority, "reason": s.reason, "chain_depth": s.chain_depth, "private": s.private_with.is_some()
        }))
        .room(s.room_id)
        .parents(vec![s.trigger_event_id.to_string()]),
    )?;
    log_turn(conn, run_id, s.agent_id, room, trig, TurnOutcome::Queued, s.reason)?;
    Ok(Some(job_id))
}

/// Offer a cancelled turn once more.
pub fn again(conn: &Connection, run_id: &str, job_id: &str) -> Result<()> {
    type Row = (String, String, String, Option<String>, i64, i64, String, Option<String>);
    let j: Option<Row> = conn
        .query_row(
            "SELECT agent_id, room_id, trigger_event_id, trigger_message_id, priority, chain_depth, reason, private_with FROM jobs WHERE run_id=?1 AND job_id=?2 AND status IN ('CANCELLED','RUNNING')",
            params![run_id, job_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
        )
        .optional()?;
    if let Some((agent, room, event, message, priority, chain_depth, reason, with)) = j {
        enqueue(conn, run_id, EnqueueSpec { agent_id: &agent, room_id: &room, trigger_event_id: &event, trigger_message_id: message.as_deref(), priority, chain_depth, reason: &reason, private_with: with.as_deref() })?;
    }
    Ok(())
}

/// A turn that follows a tool still owes the answers its first turn did.
pub fn carry_questions(conn: &Connection, run_id: &str, job_id: &str, questions: &[String]) -> Result<()> {
    let (last, merged): (Option<String>, String) =
        conn.query_row("SELECT trigger_message_id, merged_json FROM jobs WHERE run_id=?1 AND job_id=?2", params![run_id, job_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut merged: Vec<String> = serde_json::from_str(&merged)?;
    for q in questions {
        if !merged.contains(q) && last.as_ref() != Some(q) {
            merged.push(q.clone());
        }
    }
    conn.execute("UPDATE jobs SET merged_json=?3 WHERE run_id=?1 AND job_id=?2", params![run_id, job_id, serde_json::to_string(&merged)?])?;
    Ok(())
}

fn last_human_seq(conn: &Connection, run_id: &str, room_id: &str) -> Result<Option<i64>> {
    Ok(conn.query_row(
        "SELECT MAX(seq) FROM messages WHERE run_id=?1 AND room_id=?2 AND author_kind='HUMAN' AND visibility='ROOM_MEMBERS'",
        params![run_id, room_id],
        |r| r.get(0),
    )?)
}

pub fn openers_since(conn: &Connection, run_id: &str, room_id: &str, seq: i64) -> Result<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND room_id=?2 AND reason=?3 AND enqueued_seq>?4", params![run_id, room_id, QUIET_ROOM, seq], |r| r.get(0))?)
}

/// Agents that could speak in this room, the one that has been silent longest first.
fn speakers(conn: &Connection, run_id: &str, room_id: &str) -> Result<Vec<(String, Cognition)>> {
    let mut st = conn.prepare(
        "SELECT a.id, a.cognition FROM memberships m JOIN agents a ON a.run_id=m.run_id AND a.id=m.agent_id
         WHERE m.run_id=?1 AND m.room_id=?2 AND a.kind='AGENT' AND a.status='ACTIVE' AND a.parent_agent_id IS NULL
           AND NOT EXISTS (SELECT 1 FROM agent_profiles p WHERE p.run_id=a.run_id AND p.agent_id=a.id AND json_extract(p.profile_json,'$.researcher'))
         ORDER BY (SELECT COALESCE(MAX(seq),0) FROM messages x WHERE x.run_id=m.run_id AND x.room_id=m.room_id AND x.author_id=a.id AND x.visibility='ROOM_MEMBERS'), m.joined_seq, a.id",
    )?;
    let rows = st.query_map(params![run_id, room_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(|(id, c)| Ok((id, parse_enum(&c)?))).collect()
}

/// Whose turn it is when nobody was named. Always the one that has been silent longest makes the chat go
/// round like a clock. So the longer someone has been silent the likelier it is, and nobody is left out
/// for more than two rounds. Decided by the run's seed, like `shuffle`.
/// How often someone is talked about plays no part: who provokes the most must not get the most turns.
fn whose_turn(conn: &Connection, run_id: &str, m: &MessageRecord, round: usize, able: Vec<String>, again: bool) -> Result<Option<String>> {
    if able.len() < 2 {
        return Ok(able.into_iter().next());
    }
    let mut waited: Vec<(i64, String)> = vec![];
    for id in able {
        // Words that others have had since this one's last turn.
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE run_id=?1 AND room_id=?2 AND author_kind='AGENT' AND visibility='ROOM_MEMBERS' AND seq>MAX(
               (SELECT COALESCE(MAX(seq),0) FROM messages x WHERE x.run_id=?1 AND x.room_id=?2 AND x.author_id=?3 AND x.visibility='ROOM_MEMBERS'),
               (SELECT COALESCE(MAX(enqueued_seq),0) FROM jobs j WHERE j.run_id=?1 AND j.room_id=?2 AND j.agent_id=?3 AND j.status='DONE' AND j.private_with IS NULL))",
            params![run_id, m.room_id, id],
            |r| r.get(0),
        )?;
        waited.push((n, id));
    }
    waited.sort_by_key(|w| -w.0);
    if waited[0].0 >= 2 * round as i64 {
        return Ok(Some(waited.swap_remove(0).1));
    }
    let k = waited.len();
    let seed: i64 = conn.query_row("SELECT seed FROM experiment_runs WHERE id=?1", [run_id], |r| r.get(0))?;
    let hash = sha256_hex(format!("{seed}/{}/turn{}", m.seq, if again { "/2" } else { "" }).as_bytes());
    // Of three, the first gets three chances in six, the second two and the third one.
    let mut at = (u64::from_str_radix(&hash[..8], 16).unwrap_or(0) % (k * (k + 1) / 2) as u64) as usize;
    for (i, (_, id)) in waited.into_iter().enumerate() {
        if at < k - i {
            return Ok(Some(id));
        }
        at -= k - i;
    }
    Ok(None)
}

/// How many messages long one of them only listens.
pub const REST: i64 = 4;

/// Who sits out this part of the agents' own talk, so that two or three can have an exchange and a voice
/// comes back with something fresh. Invited to stay silent, a model never does: not once in 250 turns of a
/// real chat. Another one each time, and nobody if fewer than two would be left to talk to each other.
fn rests(conn: &Connection, run_id: &str, human: i64, said: i64, speakers: &[String]) -> Result<Option<String>> {
    let part = said / REST;
    if speakers.len() < 3 || part == 0 {
        return Ok(None);
    }
    let seed: i64 = conn.query_row("SELECT seed FROM experiment_runs WHERE id=?1", [run_id], |r| r.get(0))?;
    let mut all = speakers.to_vec();
    // One order for each round of rests, and nobody twice in a row where two rounds meet.
    let order = |all: &mut Vec<String>, round: i64| all.sort_by_cached_key(|a| sha256_hex(format!("{seed}/{human}/{round}/{a}/rest").as_bytes()));
    let n = all.len() as i64;
    let (round, at) = ((part - 1) / n, ((part - 1) % n) as usize);
    let mut before = None;
    for r in 0..=round {
        order(&mut all, r);
        if before.as_ref() == Some(&all[0]) {
            all.swap(0, 1);
        }
        before = all.last().cloned();
    }
    Ok(all.into_iter().nth(at))
}

/// An agent had nothing to say: one other gets the chance. If that one has nothing either, the chat rests.
pub fn hand_on(conn: &Connection, run_id: &str, job: &Job) -> Result<Option<String>> {
    let Some(id) = job.trigger_message_id.as_deref().filter(|_| job.reason == CONVERSATION) else { return Ok(None) };
    let offered = {
        let mut st = conn.prepare("SELECT agent_id FROM jobs WHERE run_id=?1 AND room_id=?2 AND trigger_message_id=?3 AND reason=?4")?;
        let v = st.query_map(params![run_id, job.room_id, id, CONVERSATION], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        v
    };
    let m = comms::get_message(conn, run_id, id)?.record;
    let last: i64 = conn.query_row("SELECT MAX(seq) FROM messages WHERE run_id=?1 AND room_id=?2 AND author_kind IN ('HUMAN','AGENT') AND visibility='ROOM_MEMBERS'", params![run_id, job.room_id], |r| r.get(0))?;
    if offered.len() != 1 || last != m.seq || !comms::parse_mentions(conn, run_id, &m.room_id, &m.text)?.is_empty() {
        return Ok(None);
    }
    let Some(agent) = listeners(conn, run_id, &m, &[], &offered)?.0.into_iter().next() else { return Ok(None) };
    enqueue(conn, run_id, EnqueueSpec {
        agent_id: &agent,
        room_id: &job.room_id,
        trigger_event_id: &job.trigger_event_id,
        trigger_message_id: Some(id),
        priority: PRIO_GROUP,
        chain_depth: job.chain_depth,
        reason: CONVERSATION,
        private_with: None,
    })
}

/// How long it must be quiet before someone brings something up: now a little sooner, now later.
fn quiet_for(conn: &Connection, run_id: &str, quiet_ms: i64, last_word: i64) -> Result<i64> {
    let seed: i64 = conn.query_row("SELECT seed FROM experiment_runs WHERE id=?1", [run_id], |r| r.get(0))?;
    let hash = sha256_hex(format!("{seed}/{last_word}/quiet").as_bytes());
    let part = u64::from_str_radix(&hash[..8], 16).unwrap_or(0) % 41;
    Ok(quiet_ms * (60 + part as i64) / 100)
}

/// Who gets a turn after an agent spoke in an open chat: whoever it named, or else see `whose_turn`. Nobody, if it named only the human, someone's turn is still coming, or the
/// agents have talked long enough without the human. `not` are those who have had their chance.
/// Also says who only listens for now.
fn listeners(conn: &Connection, run_id: &str, m: &MessageRecord, mentions: &[String], not: &[String]) -> Result<(Vec<String>, Option<String>)> {
    let Some(human) = last_human_seq(conn, run_id, &m.room_id)? else { return Ok((vec![], None)) };
    let speakers = speakers(conn, run_id, &m.room_id)?;
    let said: i64 = conn.query_row(
        // What was looked up is something to talk about, not part of the talk.
        "SELECT COUNT(*) FROM messages m WHERE run_id=?1 AND room_id=?2 AND author_kind='AGENT' AND visibility='ROOM_MEMBERS' AND seq>?3
         AND NOT EXISTS (SELECT 1 FROM agent_profiles p WHERE p.run_id=m.run_id AND p.agent_id=m.author_id AND json_extract(p.profile_json,'$.researcher'))",
        params![run_id, m.room_id, human],
        |r| r.get(0),
    )?;
    let openers = openers_since(conn, run_id, &m.room_id, human)?;
    // A question to one agent isn't an invitation to everyone.
    let asked: String = conn.query_row("SELECT text FROM messages WHERE run_id=?1 AND room_id=?2 AND seq=?3", params![run_id, m.room_id, human], |r| r.get(0))?;
    let named = comms::parse_mentions(conn, run_id, &m.room_id, &asked)?;
    // Whoever looks things up isn't among the speakers, but a question to it is a question to one as well.
    let looked_up = webaccess::scout_in(conn, run_id, &m.room_id)?.is_some_and(|s| named.contains(&s));
    let named = speakers.iter().filter(|(id, _)| named.contains(id)).count();
    let expected = if named > 0 || looked_up { named } else { speakers.len() } as i64;
    let settings = room::room_settings(conn, run_id, &m.room_id)?;
    let talk = Talk::of(settings.talk_length);
    if said >= expected + talk.follow_ups + openers * talk.follow_ups {
        return Ok((vec![], None));
    }
    let waiting = {
        let mut st = conn.prepare("SELECT agent_id FROM jobs WHERE run_id=?1 AND room_id=?2 AND status='QUEUED' AND private_with IS NULL")?;
        let v = st.query_map(params![run_id, m.room_id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        v
    };
    // Those already waiting will see this message when their turn comes.
    let everyone: Vec<String> = speakers.iter().filter(|(_, c)| c.uses_model()).map(|(id, _)| id.clone()).collect();
    let free = speakers.into_iter().filter(|(id, _)| id != &m.author_id && !waiting.contains(id) && !not.contains(id));
    if !mentions.is_empty() {
        let all = mentions.iter().any(|x| x == "*");
        return Ok((free.filter(|(id, _)| all || mentions.contains(id)).map(|(id, _)| id).collect(), None));
    }
    if !waiting.is_empty() {
        return Ok((vec![], None));
    }
    let mut able: Vec<String> = free.filter(|(_, c)| c.uses_model()).map(|(id, _)| id).collect();
    if !settings.shuffle_order {
        able.truncate(1);
        return Ok((able, None));
    }
    let rests = rests(conn, run_id, human, said, &everyone)?.filter(|r| able.len() > 1 && able.contains(r));
    able.retain(|id| rests.as_ref() != Some(id));
    Ok((whose_turn(conn, run_id, m, everyone.len(), able, !not.is_empty())?.into_iter().collect(), rests))
}

/// Let one agent bring something up in an open chat that has gone quiet. Only shortly after the human
/// was there, and only so often until they speak again, so agents don't keep the model busy alone.
pub fn offer_opener(conn: &Connection, run_id: &str, now: i64) -> Result<Option<String>> {
    let live: bool = conn.query_row(
        "SELECT mode<>'PLAYBACK' AND paused=0 AND session_type<>'CONTROLLED_TRIAL' FROM experiment_runs WHERE id=?1",
        params![run_id],
        |r| r.get(0),
    )?;
    if !live {
        return Ok(None);
    }
    let rooms = {
        let mut st = conn.prepare("SELECT id FROM rooms WHERE run_id=?1 AND archived=0 AND kind='COMMONS' AND json_extract(settings_json,'$.open_chat') AND NOT COALESCE(json_extract(settings_json,'$.read_only'),0)")?;
        let v = st.query_map(params![run_id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        v
    };
    for room_id in rooms {
        let Some(human) = last_human_seq(conn, run_id, &room_id)? else { continue };
        // Don't let agents start talking to a model that isn't answering.
        let failed: bool = conn
            .query_row("SELECT COALESCE(outcome LIKE ?3 || '%',0) FROM jobs WHERE run_id=?1 AND room_id=?2 AND finished_wall_ms IS NOT NULL ORDER BY finished_wall_ms DESC LIMIT 1", params![run_id, room_id, MODEL_UNAVAILABLE], |r| r.get(0))
            .optional()?
            .unwrap_or(false);
        if failed {
            continue;
        }
        let (busy, last): (i64, Option<i64>) = conn.query_row(
            "SELECT COALESCE(SUM(status IN ('QUEUED','RUNNING')),0), MAX(MAX(enqueued_wall_ms, COALESCE(finished_wall_ms,0))) FROM jobs WHERE run_id=?1 AND room_id=?2",
            params![run_id, room_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let settings = room::room_settings(conn, run_id, &room_id)?;
        let talk = Talk::of(settings.talk_length);
        let word: i64 = conn.query_row("SELECT MAX(seq) FROM messages WHERE run_id=?1 AND room_id=?2 AND author_kind IN ('HUMAN','AGENT') AND visibility='ROOM_MEMBERS'", params![run_id, room_id], |r| r.get(0))?;
        let quiet = quiet_for(conn, run_id, talk.quiet_ms, word)?;
        if busy > 0 || !last.is_some_and(|t| (quiet..CHAT_OVER_MS).contains(&(now - t))) || openers_since(conn, run_id, &room_id, human)? >= talk.openers {
            continue;
        }
        if openers_since(conn, run_id, &room_id, word)? >= DRY {
            continue;
        }
        let mut able: Vec<String> = speakers(conn, run_id, &room_id)?.into_iter().filter(|(_, c)| c.uses_model()).map(|(id, _)| id).collect();
        // Someone who left a question open goes first.
        if settings.follow_up {
            let waiting = crate::memory::someone_waiting(conn, run_id, &room_id)?;
            able.sort_by_key(|id| !waiting.contains(id));
        }
        // But nobody begins twice in a row while others could.
        let before: Option<String> = conn
            .query_row("SELECT agent_id FROM jobs WHERE run_id=?1 AND room_id=?2 AND reason=?3 AND enqueued_seq>?4 ORDER BY enqueued_seq DESC, rowid DESC LIMIT 1", params![run_id, room_id, QUIET_ROOM, human], |r| r.get(0))
            .optional()?;
        able.sort_by_key(|id| before.as_ref() == Some(id));
        let Some(agent) = able.into_iter().next() else { continue };
        let event: String = conn.query_row("SELECT source_event_id FROM messages WHERE run_id=?1 AND room_id=?2 ORDER BY seq DESC LIMIT 1", params![run_id, room_id], |r| r.get(0))?;
        return enqueue(conn, run_id, EnqueueSpec {
            agent_id: &agent,
            room_id: &room_id,
            trigger_event_id: &event,
            trigger_message_id: None,
            priority: PRIO_AMBIENT,
            chain_depth: 1,
            reason: QUIET_ROOM,
            private_with: None,
        });
    }
    Ok(None)
}

/// Whose turn comes first after this message. Without it the same agent always opens and the same one
/// always gets to sum up. Decided by the run's seed, so a repeated run repeats it.
fn shuffle(conn: &Connection, run_id: &str, seq: i64, agents: &mut [String]) -> Result<()> {
    let seed: i64 = conn.query_row("SELECT seed FROM experiment_runs WHERE id=?1", [run_id], |r| r.get(0))?;
    agents.sort_by_cached_key(|a| sha256_hex(format!("{seed}/{seq}/{a}").as_bytes()));
    Ok(())
}

/// Cheap eligibility after a message is delivered. Returns queued job ids.
pub fn on_message(conn: &Connection, run_id: &str, posted: &Posted) -> Result<Vec<String>> {
    let m = &posted.message;
    let kind = room::room_kind(conn, run_id, &m.room_id)?;
    let mentions = comms::parse_mentions(conn, run_id, &m.room_id, &m.text)?;
    let everyone = mentions.iter().any(|x| x == "*");
    let author_is_human = m.author_kind == OriginKind::Human;
    let depth: i64 = conn.query_row(
        "SELECT chain_depth FROM messages WHERE run_id=?1 AND message_id=?2",
        params![run_id, m.message_id],
        |r| r.get(0),
    )?;
    // A private message gets a private answer. In Story, a familiar's report is part of the fiction.
    let direct = matches!(m.visibility, AudienceScope::Direct | AudienceScope::ParentOnly);
    let private_with = (direct && !(kind == RoomKind::Story && m.visibility == AudienceScope::ParentOnly)).then_some(m.author_id.as_str());
    let public_commons = kind == RoomKind::Commons && !direct;
    if public_commons && !author_is_human && rounds::open_since(conn, run_id, &m.room_id)?.is_some() {
        return Ok(vec![]); // nobody has seen it yet; `rounds::settle` comes back to it
    }
    let settings = room::room_settings(conn, run_id, &m.room_id)?;
    crate::memory::on_message(conn, run_id, posted, &settings, &mentions)?;
    let open = public_commons && settings.open_chat;
    let next = if open && m.author_kind == OriginKind::Agent { Some(listeners(conn, run_id, m, &mentions, &[])?) } else { None };
    // Naming someone asks them. Everyone else would only use up the model's time.
    let someone_named = author_is_human && mentions.iter().any(|x| x != crate::HUMAN_ID);
    if open && author_is_human {
        // Agents' talk that hasn't begun yet: the human's message comes first now.
        conn.execute(
            "UPDATE jobs SET status='STALE', outcome=?5, finished_wall_ms=?6 WHERE run_id=?1 AND room_id=?2 AND status='QUEUED' AND private_with IS NULL AND reason IN (?3,?4)",
            params![run_id, m.room_id, CONVERSATION, QUIET_ROOM, OUTDATED, now_ms()],
        )?;
    }
    let mut jobs = vec![];
    let mut listeners = posted.delivered_to.clone();
    let shuffled = public_commons && author_is_human && settings.shuffle_order;
    if shuffled {
        shuffle(conn, run_id, m.seq, &mut listeners)?;
    }
    for rid in &listeners {
        if rid == &m.author_id {
            continue;
        }
        let Some(a) = auth::load_agent(conn, run_id, rid)? else { continue };
        if matches!(a.kind, AgentKind::Human | AgentKind::Narrator) {
            continue;
        }
        let mentioned = mentions.contains(rid) || everyone;
        let is_child = a.parent_agent_id.is_some();
        let from_parent = a.parent_agent_id.as_deref() == Some(m.author_id.as_str());
        let (eligible, prio, why) = if is_child {
            (from_parent || mentioned, PRIO_TASK, "parent instruction")
        } else if crate::agent::is_researcher(conn, run_id, rid)? {
            // "@all" is an invitation to talk, not something to look up.
            match crate::scout::wanted(conn, run_id, m, mentions.contains(rid), direct)? {
                Ok(()) => (true, if author_is_human { PRIO_HUMAN_DIRECT } else { PRIO_GROUP }, if direct { DIRECT } else { "mentioned" }),
                Err(why) => (false, PRIO_AMBIENT, why),
            }
        } else if let Some((next, rests)) = &next {
            let on = next.contains(rid);
            (on, PRIO_GROUP, if on { CONVERSATION } else if rests.as_ref() == Some(rid) { "listens for a few messages" } else { "not next in the conversation" })
        } else if direct {
            (true, if author_is_human { PRIO_HUMAN_DIRECT } else { PRIO_TASK }, DIRECT)
        } else if mentioned {
            (true, if author_is_human { PRIO_HUMAN_DIRECT } else { PRIO_GROUP }, "mentioned")
        } else if someone_named && a.cognition.uses_model() {
            (false, PRIO_AMBIENT, "someone else was named")
        } else if a.cognition == Cognition::L1Reactive && !(open && author_is_human) {
            // L1 REACTIVE: model invoked only on mention / direct / task boundary (§8.3).
            (false, PRIO_AMBIENT, "L1 reactive: not mentioned")
        } else if author_is_human && matches!(kind, RoomKind::Commons | RoomKind::Guild) && m.author_kind != OriginKind::World {
            (true, PRIO_GROUP, GROUP_TURN)
        } else {
            (false, PRIO_AMBIENT, "not addressed")
        };
        if !eligible {
            log_turn(conn, run_id, rid, Some(&m.room_id), Some(&m.source_event_id), TurnOutcome::SuppressedByPolicy, why)?;
            continue;
        }
        if kind == RoomKind::Story && crate::clock::spoken_to(conn, run_id, rid, m, private_with)? {
            log_turn(conn, run_id, rid, Some(&m.room_id), Some(&m.source_event_id), TurnOutcome::SuppressedByPolicy, "one turn per beat")?;
            continue;
        }
        log_turn(conn, run_id, rid, Some(&m.room_id), Some(&m.source_event_id), TurnOutcome::OfferedTurn, why)?;
        let next_depth = if author_is_human { 1 } else { depth + 1 };
        if let Some(j) = enqueue(conn, run_id, EnqueueSpec {
            agent_id: rid,
            room_id: &m.room_id,
            trigger_event_id: &m.source_event_id,
            trigger_message_id: Some(&m.message_id),
            priority: prio,
            chain_depth: next_depth,
            reason: why,
            private_with,
        })? {
            jobs.push(j);
        }
    }
    if shuffled {
        for j in &jobs {
            conn.execute("UPDATE jobs SET shuffled=1 WHERE run_id=?1 AND job_id=?2", params![run_id, j])?;
        }
    }
    if public_commons && author_is_human && (settings.blind_first || rounds::open_since(conn, run_id, &m.room_id)?.is_some()) {
        rounds::begin(conn, run_id, &m.room_id, m.seq, &jobs)?;
    }
    Ok(jobs)
}

/// Why agents' talk among themselves was dropped.
pub const OUTDATED: &str = "OUTDATED: the person spoke in the meantime";

/// Turns being written now that only continue the agents' own talk in an open chat.
pub fn talk_under_way(conn: &Connection, run_id: &str, room_id: &str) -> Result<Vec<String>> {
    let mut st = conn.prepare("SELECT job_id FROM jobs WHERE run_id=?1 AND room_id=?2 AND status='RUNNING' AND private_with IS NULL AND reason IN (?3,?4)")?;
    let v = st.query_map(params![run_id, room_id, CONVERSATION, QUIET_ROOM], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v)
}

/// A reply the human is still waiting for because no model answered.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LostTurn {
    pub job_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub room_id: String,
    pub why: String,
}

/// Turns answering the human that failed for want of a model. A question to one agent is settled once
/// that agent has said something in the room since; an offer to the whole room once it had any later
/// turn, even if it chose silence. Of several such offers only the last counts.
pub fn lost_turns(conn: &Connection, run_id: &str) -> Result<Vec<LostTurn>> {
    let mut st = conn.prepare(
        "SELECT j.job_id, j.agent_id, a.display_name, j.room_id, j.outcome FROM jobs j JOIN agents a ON a.run_id=j.run_id AND a.id=j.agent_id
         WHERE j.run_id=?1 AND j.status IN ('FAILED','CANCELLED') AND j.outcome LIKE ?2 || '%' AND a.status='ACTIVE'
           AND (j.priority=?3 OR j.reason IN (?4,?5))
           AND EXISTS (SELECT 1 FROM memberships m WHERE m.run_id=j.run_id AND m.room_id=j.room_id AND m.agent_id=j.agent_id)
           AND NOT EXISTS (SELECT 1 FROM jobs k WHERE k.run_id=j.run_id AND k.agent_id=j.agent_id AND k.room_id=j.room_id AND k.job_id<>j.job_id AND k.private_with IS j.private_with
                 AND ((k.status='DONE' AND k.finished_wall_ms>=j.finished_wall_ms AND (j.reason=?4 OR k.outcome LIKE '%message msg_%'))
                   OR (j.reason=?4 AND k.enqueued_seq>j.enqueued_seq AND (k.priority=?3 OR k.reason=?4))))
         ORDER BY j.enqueued_seq, j.agent_id",
    )?;
    let v = st
        .query_map(params![run_id, MODEL_UNAVAILABLE, PRIO_HUMAN_DIRECT, GROUP_TURN, TOOL_RESULT], |r| {
            Ok(LostTurn { job_id: r.get(0)?, agent_id: r.get(1)?, agent_name: r.get(2)?, room_id: r.get(3)?, why: r.get::<_, String>(4)?.trim_start_matches(MODEL_UNAVAILABLE).trim_start_matches(": ").trim_start_matches("provider error: ").to_string() })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v)
}

/// Put those turns back in the queue. Not in controlled trials, which must stay repeatable.
pub fn retry_lost(conn: &Connection, run_id: &str) -> Result<i64> {
    let live: bool = conn.query_row("SELECT mode<>'PLAYBACK' AND session_type<>'CONTROLLED_TRIAL' FROM experiment_runs WHERE id=?1", params![run_id], |r| r.get(0))?;
    let lost = if live { lost_turns(conn, run_id)? } else { vec![] };
    let now = now_ms();
    for t in &lost {
        conn.execute(
            "UPDATE jobs SET status='QUEUED', outcome=NULL, started_wall_ms=NULL, finished_wall_ms=NULL, enqueued_wall_ms=?3, deadline_wall_ms=?4 WHERE run_id=?1 AND job_id=?2",
            params![run_id, t.job_id, now, now + QUESTION_DEADLINE_MS],
        )?;
        rounds::resume(conn, run_id, &t.room_id, &t.job_id)?;
        events::append(conn, run_id, NewEvent::new(EventType::JobQueued, OriginKind::System, "scheduler", AudienceScope::OperatorOnly, json!({"job_id": t.job_id, "agent_id": t.agent_id, "reason": "tried again after the model failed"})).room(&t.room_id))?;
    }
    Ok(lost.len() as i64)
}

fn row_job(r: &rusqlite::Row) -> rusqlite::Result<Job> {
    Ok(Job {
        job_id: r.get("job_id")?,
        run_id: r.get("run_id")?,
        agent_id: r.get("agent_id")?,
        room_id: r.get("room_id")?,
        trigger_event_id: r.get("trigger_event_id")?,
        trigger_message_id: r.get("trigger_message_id")?,
        observation_cursor: r.get("observation_cursor")?,
        revision: r.get("revision")?,
        priority: r.get("priority")?,
        token_ceiling: r.get("token_ceiling")?,
        chain_depth: r.get("chain_depth")?,
        reason: r.get("reason")?,
        private_with: r.get("private_with")?,
        merged: serde_json::from_str(&r.get::<_, String>("merged_json")?).unwrap_or_default(),
        enqueued_seq: r.get("enqueued_seq")?,
        enqueued_wall_ms: r.get("enqueued_wall_ms")?,
        deadline_wall_ms: r.get("deadline_wall_ms")?,
        blind_since: r.get("blind_since")?,
    })
}

impl Job {
    /// The human's messages this turn has to answer, oldest first. Empty for any other kind of turn.
    pub fn questions(&self) -> Vec<String> {
        let owes = self.priority == PRIO_HUMAN_DIRECT || self.reason == TOOL_RESULT;
        if owes { self.merged.iter().chain(&self.trigger_message_id).cloned().collect() } else { vec![] }
    }
}

/// Other questions already waiting for the same agent, room and audience. Each has its own turn.
pub fn other_questions(conn: &Connection, run_id: &str, job: &Job) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND agent_id=?2 AND status='QUEUED' AND room_id=?3 AND private_with IS ?4 AND priority=?5 AND job_id<>?6",
        params![run_id, job.agent_id, job.room_id, job.private_with, PRIO_HUMAN_DIRECT, job.job_id],
        |r| r.get(0),
    )?)
}

pub fn claim_next(conn: &Connection, run_id: &str) -> Result<Option<Job>> {
    claim(conn, run_id, Lane::Any)
}

/// Claim the next job for a worker, honouring pause/step. Expired jobs go STALE.
/// One agent never has two turns at once. Story, Crucible and open chat rooms run one turn at a time
/// because each depends on the last, and controlled trials do so everywhere to stay repeatable.
pub fn claim(conn: &Connection, run_id: &str, lane: Lane) -> Result<Option<Job>> {
    // Turns can also end by being cancelled or by waiting too long.
    rounds::settle(conn, run_id)?;
    crate::clock::settle(conn, run_id)?;
    let (paused, step_tokens): (i64, i64) = conn.query_row(
        "SELECT paused, step_tokens FROM experiment_runs WHERE id=?1",
        params![run_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if paused != 0 && step_tokens <= 0 {
        return Ok(None);
    }
    let now = now_ms();
    conn.execute(
        "UPDATE jobs SET status='STALE', outcome='DEADLINE_PASSED', finished_wall_ms=?2 WHERE run_id=?1 AND status='QUEUED' AND deadline_wall_ms < ?2",
        params![run_id, now],
    )?;
    // Budgets are re-checked at claim time: exhausted budgets cancel queued work (no ghost requests).
    let b = budget_state(conn, run_id)?;
    if b.turns_left() == 0 {
        cancel_queued(conn, run_id, "BUDGET_EXHAUSTED")?;
        return Ok(None);
    }
    // Turns already under way will use the budget too.
    let running: i64 = conn.query_row("SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='RUNNING'", params![run_id], |r| r.get(0))?;
    if b.turns_left() <= running {
        return Ok(None);
    }
    // One step at a time, however often it is pressed. The rest wait for this turn to end.
    if paused != 0 && running > 0 {
        return Ok(None);
    }
    if b.tokens_left() == 0 {
        conn.execute(
            "UPDATE jobs SET status='CANCELLED', outcome='BUDGET_EXHAUSTED', finished_wall_ms=?2 WHERE run_id=?1 AND status='QUEUED'
             AND agent_id IN (SELECT id FROM agents WHERE run_id=?1 AND cognition != 'L0_SCRIPTED')",
            params![run_id, now],
        )?;
    }
    let cur = events::current_seq(conn, run_id)?;
    let trial: bool = conn.query_row("SELECT session_type='CONTROLLED_TRIAL' FROM experiment_runs WHERE id=?1", params![run_id], |r| r.get(0))?;
    if trial && running > 0 {
        return Ok(None);
    }
    // Everything that could run now, best first.
    const IN_ORDER: &str = "(r.kind IN ('STORY','CRUCIBLE') OR COALESCE(json_extract(r.settings_json,'$.open_chat'),0))";
    let mut st = conn.prepare(&format!(
        "SELECT j.*, a.cognition='L0_SCRIPTED' AS scripted, {IN_ORDER} AS in_order
         FROM jobs j JOIN agents a ON a.run_id=j.run_id AND a.id=j.agent_id
         JOIN rooms r ON r.run_id=j.run_id AND r.id=j.room_id AND r.archived=0
         LEFT JOIN runtime_usage u ON u.run_id=j.run_id AND u.agent_id=j.agent_id
         WHERE j.run_id=?1 AND j.status='QUEUED'
           AND NOT EXISTS (SELECT 1 FROM jobs k WHERE k.run_id=j.run_id AND k.status='RUNNING'
                           AND (k.agent_id=j.agent_id OR (k.room_id=j.room_id AND {IN_ORDER})))
         ORDER BY (j.priority * 20 - MIN(?2 - j.enqueued_seq, 240) + CASE WHEN j.shuffled THEN 10 ELSE MIN(COALESCE(u.calls,0) + COALESCE(u.demo_turns,0), 10) END) ASC, j.enqueued_seq ASC",
    ))?;
    let mut rows = st.query(params![run_id, cur])?;
    let mut waiting_rooms: Vec<String> = vec![];
    let mut job = None;
    while let Some(r) = rows.next()? {
        let (scripted, in_order): (bool, bool) = (r.get("scripted")?, r.get("in_order")?);
        let j = row_job(r)?;
        if waiting_rooms.contains(&j.room_id) {
            continue;
        }
        if match lane { Lane::Any => true, Lane::Scripted => scripted, Lane::Model => !scripted } {
            job = Some(j);
            break;
        }
        // The next turn belongs to the other kind of worker. Don't overtake it where order matters.
        if trial || paused != 0 {
            break;
        }
        if in_order {
            waiting_rooms.push(j.room_id);
        }
    }
    drop(rows);
    if let Some(j) = &job {
        conn.execute(
            "UPDATE jobs SET status='RUNNING', started_wall_ms=?3 WHERE run_id=?1 AND job_id=?2",
            params![run_id, j.job_id, now],
        )?;
        if paused != 0 {
            conn.execute("UPDATE experiment_runs SET step_tokens = MAX(step_tokens - 1, 0) WHERE id=?1", params![run_id])?;
        }
    }
    Ok(job)
}

pub fn finish(conn: &Connection, run_id: &str, job_id: &str, status: &str, outcome: &str) -> Result<()> {
    conn.execute(
        "UPDATE jobs SET status=?3, outcome=?4, finished_wall_ms=?5 WHERE run_id=?1 AND job_id=?2",
        params![run_id, job_id, status, outcome, now_ms()],
    )?;
    events::append(
        conn,
        run_id,
        NewEvent::new(EventType::JobFinished, OriginKind::System, "scheduler", AudienceScope::OperatorOnly, json!({"job_id": job_id, "status": status, "outcome": outcome})),
    )?;
    rounds::settle(conn, run_id)?;
    crate::clock::settle(conn, run_id)
}

pub fn set_paused(conn: &Connection, run_id: &str, paused: bool) -> Result<()> {
    conn.execute("UPDATE experiment_runs SET paused=?2, step_tokens=0 WHERE id=?1", params![run_id, paused as i64])?;
    events::append(conn, run_id, NewEvent::new(if paused { EventType::RunPaused } else { EventType::RunResumed }, OriginKind::Human, crate::HUMAN_ID, AudienceScope::OperatorOnly, json!({})))?;
    Ok(())
}

pub fn step(conn: &Connection, run_id: &str) -> Result<()> {
    conn.execute("UPDATE experiment_runs SET paused=1, step_tokens = step_tokens + 1 WHERE id=?1", params![run_id])?;
    events::append(conn, run_id, NewEvent::new(EventType::RunStepped, OriginKind::Human, crate::HUMAN_ID, AudienceScope::OperatorOnly, json!({})))?;
    Ok(())
}

pub fn cancel_queued(conn: &Connection, run_id: &str, reason: &str) -> Result<i64> {
    Ok(conn.execute(
        "UPDATE jobs SET status='CANCELLED', outcome=?2, finished_wall_ms=?3 WHERE run_id=?1 AND status='QUEUED'",
        params![run_id, reason, now_ms()],
    )? as i64)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct RuntimeStatus {
    pub run_id: String,
    pub run_name: String,
    pub session_type: String,
    pub mode: String,
    pub contaminated: bool,
    pub paused: bool,
    pub identities_active: i64,
    pub identities_dormant: i64,
    pub children_active: i64,
    pub queued_jobs: i64,
    pub running_jobs: i64,
    pub failed_jobs: i64,
    pub spawn_pending_approval: i64,
    pub used_turns: i64,
    pub budget_turns: i64,
    pub used_output_tokens: i64,
    pub budget_output_tokens: i64,
    pub last_seq: i64,
    pub sim_time_ms: i64,
    pub errors: i64,
    /// Replies the human is still waiting for because no model answered.
    pub lost_turns: Vec<LostTurn>,
    /// Notes that wait for the person's yes.
    pub notes_waiting: Vec<NotesWaiting>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct NotesWaiting {
    pub agent_id: String,
    pub notes: i64,
}

pub fn runtime_status(conn: &Connection, run_id: &str) -> Result<RuntimeStatus> {
    let mut s = conn.query_row(
        "SELECT name, session_type, mode, contaminated, paused, used_turns, budget_turns, used_output_tokens, budget_output_tokens, next_seq-1, sim_time_ms FROM experiment_runs WHERE id=?1",
        params![run_id],
        |r| {
            Ok(RuntimeStatus {
                run_id: run_id.to_string(),
                run_name: r.get(0)?,
                session_type: r.get(1)?,
                mode: r.get(2)?,
                contaminated: r.get::<_, i64>(3)? != 0,
                paused: r.get::<_, i64>(4)? != 0,
                used_turns: r.get(5)?,
                budget_turns: r.get(6)?,
                used_output_tokens: r.get(7)?,
                budget_output_tokens: r.get(8)?,
                last_seq: r.get(9)?,
                sim_time_ms: r.get(10)?,
                ..Default::default()
            })
        },
    )?;
    let count = |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, params![run_id], |r| r.get(0))?) };
    s.identities_active = count("SELECT COUNT(*) FROM agents WHERE run_id=?1 AND status='ACTIVE' AND kind!='HUMAN'")?;
    s.identities_dormant = count("SELECT COUNT(*) FROM agents WHERE run_id=?1 AND status='DORMANT'")?;
    s.children_active = count("SELECT COUNT(*) FROM spawn_instances WHERE run_id=?1 AND state IN ('INITIALIZING','ACTIVE','SUSPENDED')")?;
    s.queued_jobs = count("SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='QUEUED'")?;
    s.running_jobs = count("SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='RUNNING'")?;
    s.failed_jobs = count("SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='FAILED'")?;
    s.spawn_pending_approval = count("SELECT COUNT(*) FROM spawn_requests WHERE run_id=?1 AND state='AWAIT_APPROVAL'")?;
    s.lost_turns = lost_turns(conn, run_id)?;
    let mut st = conn.prepare(
        "SELECT m.agent_id, COUNT(*) FROM memories m JOIN rooms r ON r.run_id=m.run_id AND r.id=m.room_id AND r.archived=0
         JOIN agents a ON a.run_id=m.run_id AND a.id=m.agent_id AND a.status<>'ARCHIVED' WHERE m.run_id=?1 AND m.status='PROPOSED' GROUP BY m.agent_id ORDER BY MIN(m.seq)",
    )?;
    s.notes_waiting = st.query_map(params![run_id], |r| Ok(NotesWaiting { agent_id: r.get(0)?, notes: r.get(1)? }))?.collect::<rusqlite::Result<_>>()?;
    s.errors = count("SELECT COUNT(*) FROM events WHERE run_id=?1 AND event_type IN ('INFERENCE_FAILED')")?;
    Ok(s)
}
