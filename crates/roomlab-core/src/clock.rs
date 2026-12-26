//! Story time. A world with a clock moves on one beat at a time: the person does something, every
//! character does one thing, and then the minutes pass. What the world itself does (a patrol, a bell,
//! the tide) happens at a set minute, whether or not anyone is ready for it.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::contracts::*;
use crate::error::Result;
use crate::events::{self, NewEvent};
use crate::scheduler::{self, EnqueueSpec};
use crate::world::{self, WorldOutcome, WorldRef};
use crate::room;

pub const TURN: &str = "world tick";
pub const LAST_WORDS: &str = "the scene is over";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub minute: i64,
    /// The characters are taking their turns; the minutes pass when all are done.
    pub open: bool,
    pub done: Vec<String>,
    pub ended: bool,
    pub last_words: bool,
}

/// What the world file says about time. None for a world without a clock.
pub struct Script {
    pub clock: WorldClock,
    pub outcomes: Vec<Outcome>,
}

pub fn script(conn: &Connection, run_id: &str, wid: &str) -> Result<Option<Script>> {
    let spec: String = conn.query_row("SELECT spec_json FROM worlds WHERE run_id=?1 AND world_id=?2", params![run_id, wid], |r| r.get(0))?;
    let spec: WorldSpec = serde_json::from_str(&spec)?;
    Ok(spec.clock.map(|clock| Script { clock, outcomes: spec.outcomes }))
}

pub fn state(conn: &Connection, run_id: &str, wid: &str) -> Result<Option<State>> {
    let s: Option<String> = conn.query_row("SELECT clock_json FROM worlds WHERE run_id=?1 AND world_id=?2", params![run_id, wid], |r| r.get(0))?;
    Ok(s.map(|s| serde_json::from_str(&s)).transpose()?)
}

pub fn save(conn: &Connection, run_id: &str, wid: &str, s: &State) -> Result<()> {
    conn.execute("UPDATE worlds SET clock_json=?3 WHERE run_id=?1 AND world_id=?2", params![run_id, wid, serde_json::to_string(s)?])?;
    Ok(())
}

/// A sound the whole place hears, coming within this beat or waiting for a knock here. It covers the last blow.
pub fn about_to_sound(conn: &Connection, run_id: &str, wid: &str, at: &str) -> Result<Option<Moment>> {
    let (Some(script), Some(s)) = (script(conn, run_id, wid)?, state(conn, run_id, wid)?) else { return Ok(None) };
    let end = s.minute + script.clock.minutes_per_turn;
    Ok(if s.ended { None } else { script.clock.moments.into_iter().find(|m| m.location.is_none() && !s.done.contains(&m.id) && (m.minute <= end || m.on_knock.as_ref().is_some_and(|k| k.location == at && k.from <= s.minute))) })
}

/// Let a moment happen now.
pub fn happen(conn: &Connection, run_id: &str, w: &WorldRef, m: &Moment, out: &mut WorldOutcome) -> Result<()> {
    let (Some(script), Some(mut s)) = (script(conn, run_id, &w.world_id)?, state(conn, run_id, &w.world_id)?) else { return Ok(()) };
    if s.ended || s.done.contains(&m.id) {
        return Ok(());
    }
    s.done.push(m.id.clone());
    s.ended = m.ends;
    save(conn, run_id, &w.world_id, &s)?;
    let ev = events::append(conn, run_id, NewEvent::new(EventType::WorldStateChanged, OriginKind::World, "world", AudienceScope::OperatorOnly, json!({"moment": m.id, "minute": m.minute, "ends": m.ends})).room(&w.room_id))?;
    let who = match &m.location {
        Some(l) => world::listeners_at(conn, run_id, &w.world_id, l)?,
        None => world::everyone(conn, run_id, &w.world_id)?.into_iter().map(|c| c.0).collect(),
    };
    for id in &who {
        world::obs(conn, run_id, &w.room_id, id, &ev.event_id, if m.location.is_some() { ObsKind::VisibleObjectState } else { ObsKind::Sound }, json!({"moment": m.id, "told": true}), ev.seq)?;
    }
    world::world_msg(conn, run_id, &w.room_id, &m.text, who, vec![ev.event_id.clone()], out)?;
    for l in &m.locks {
        world::lock(conn, run_id, &w.world_id, &l.object, &l.why, ev.seq)?;
    }
    if m.ends {
        for o in &script.outcomes {
            if world::entity(conn, run_id, &w.world_id, &o.object)?.is_some_and(|e| e.state == o.state) {
                world::world_msg(conn, run_id, &w.room_id, &o.text, world::listeners_at(conn, run_id, &w.world_id, &o.location)?, vec![ev.event_id.clone()], out)?;
            }
        }
    }
    Ok(())
}

/// Give every character in the world a turn. Returns the queued turns.
pub fn offer_turns(conn: &Connection, run_id: &str, w: &WorldRef, reason: &str) -> Result<Vec<String>> {
    let ev = events::append(conn, run_id, NewEvent::new(EventType::WorldStateChanged, OriginKind::World, "world", AudienceScope::OperatorOnly, json!({"tick": true})).room(&w.room_id))?;
    let timed = state(conn, run_id, &w.world_id)?;
    let mut jobs = vec![];
    for m in room::members(conn, run_id, &w.room_id)? {
        if m.status != "ACTIVE" || matches!(m.kind.as_str(), "HUMAN" | "NARRATOR") || world::char_location(conn, run_id, &w.world_id, &m.agent_id)?.is_none() {
            continue;
        }
        // Someone who was just spoken to already has a turn coming. One thing per beat.
        let waiting: Option<String> = conn
            .query_row("SELECT job_id FROM jobs WHERE run_id=?1 AND room_id=?2 AND agent_id=?3 AND status IN ('QUEUED','RUNNING') LIMIT 1", params![run_id, w.room_id, m.agent_id], |r| r.get(0))
            .optional()?;
        if timed.is_some() && waiting.is_some() {
            jobs.extend(waiting);
            continue;
        }
        let spec = EnqueueSpec { agent_id: &m.agent_id, room_id: &w.room_id, trigger_event_id: &ev.event_id, trigger_message_id: None, priority: scheduler::PRIO_GROUP, chain_depth: 0, reason, private_with: None };
        jobs.extend(scheduler::enqueue(conn, run_id, spec)?);
    }
    if let Some(mut s) = timed {
        s.open = true;
        save(conn, run_id, &w.world_id, &s)?;
    }
    Ok(jobs)
}

/// Let the minutes pass in every world whose characters have all had their turn.
pub fn settle(conn: &Connection, run_id: &str) -> Result<()> {
    let rooms = {
        let mut st = conn.prepare(
            "SELECT w.room_id FROM worlds w JOIN rooms r ON r.run_id=w.run_id AND r.id=w.room_id AND r.archived=0
             WHERE w.run_id=?1 AND json_extract(w.clock_json,'$.open')=1
               AND NOT EXISTS (SELECT 1 FROM jobs j WHERE j.run_id=w.run_id AND j.room_id=w.room_id AND j.status IN ('QUEUED','RUNNING'))",
        )?;
        let v = st.query_map([run_id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        v
    };
    for r in rooms {
        let w = world::world_for_room(conn, run_id, &r)?;
        let (Some(script), Some(mut s)) = (script(conn, run_id, &w.world_id)?, state(conn, run_id, &w.world_id)?) else { continue };
        s.open = false;
        if !s.ended {
            s.minute += script.clock.minutes_per_turn;
        }
        save(conn, run_id, &w.world_id, &s)?;
        let mut out = WorldOutcome::default();
        for m in script.clock.moments.iter().filter(|m| m.minute <= s.minute) {
            happen(conn, run_id, &w, m, &mut out)?;
        }
        // Everyone may react once to how it ended.
        let mut s = state(conn, run_id, &w.world_id)?.unwrap_or_default();
        if s.ended && !s.last_words {
            s.last_words = true;
            save(conn, run_id, &w.world_id, &s)?;
            offer_turns(conn, run_id, &w, LAST_WORDS)?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct Deadline {
    pub rule: String,
    pub minutes: i64,
    pub turns: i64,
}

/// The time as one character knows it: only the deadlines it has been told about.
#[derive(Clone, Debug, Serialize)]
pub struct ClockView {
    pub time: String,
    pub minutes_per_turn: i64,
    pub open: bool,
    pub ended: bool,
    pub deadlines: Vec<Deadline>,
}

pub fn view(conn: &Connection, run_id: &str, wid: &str, viewer: Option<&str>) -> Result<Option<ClockView>> {
    let (Some(script), Some(s)) = (script(conn, run_id, wid)?, state(conn, run_id, wid)?) else { return Ok(None) };
    let c = script.clock;
    let known = |m: &Moment| viewer.is_none_or(|v| m.known_by.is_empty() || m.known_by.iter().any(|k| k == v));
    let deadlines = c.moments.iter().filter(|m| !s.ended && !s.done.contains(&m.id) && known(m));
    let deadlines = deadlines.filter_map(|m| m.rule.clone().map(|rule| Deadline { rule, minutes: m.minute - s.minute, turns: (m.minute - s.minute + c.minutes_per_turn - 1) / c.minutes_per_turn })).collect();
    Ok(Some(ClockView { time: time_of_day(&c.start, s.minute), minutes_per_turn: c.minutes_per_turn, open: s.open, ended: s.ended, deadlines }))
}

fn minutes_of(start: &str) -> Option<i64> {
    let (h, m) = start.split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

fn time_of_day(start: &str, minute: i64) -> String {
    let t = (minutes_of(start).unwrap_or(0) + minute).rem_euclid(1440);
    format!("{:02}:{:02}", t / 60, t % 60)
}

/// What is wrong with a world's clock, if anything.
pub fn problem(spec: &WorldSpec) -> Option<String> {
    let place = |l: &str| spec.locations.iter().any(|x| x.id == l);
    let thing = |o: &str| spec.objects.iter().find(|x| x.id == o);
    for o in &spec.outcomes {
        if !place(&o.location) || !thing(&o.object).is_some_and(|t| t.settings.iter().any(|s| s.state == o.state)) {
            return Some(format!("an outcome names an unknown place, object or state: {} = {}", o.object, o.state));
        }
    }
    let Some(c) = &spec.clock else { return None };
    if minutes_of(&c.start).is_none() || !(1..=1440).contains(&c.minutes_per_turn) {
        return Some("the clock needs a start such as 23:30 and at least one minute per turn".into());
    }
    let mut ids = std::collections::HashSet::new();
    for m in &c.moments {
        if !ids.insert(&m.id) || m.minute < 1 || m.text.trim().is_empty() || m.location.as_deref().or(m.on_knock.as_ref().map(|k| k.location.as_str())).is_some_and(|l| !place(l)) || m.locks.iter().any(|l| thing(&l.object).is_none()) {
            return Some(format!("moment {} is a duplicate, has no text, comes before the start, or names something unknown", m.id));
        }
    }
    None
}

/// Are the characters still taking their turns?
pub fn busy(conn: &Connection, run_id: &str, room_id: &str) -> Result<bool> {
    let Ok(w) = world::world_for_room(conn, run_id, room_id) else { return Ok(false) };
    Ok(state(conn, run_id, &w.world_id)?.is_some_and(|s| s.open))
}

/// Does something the person does here start the next beat?
pub fn moves_time(conn: &Connection, run_id: &str, room_id: &str) -> Result<bool> {
    let Ok(w) = world::world_for_room(conn, run_id, room_id) else { return Ok(false) };
    Ok(state(conn, run_id, &w.world_id)?.is_some_and(|s| !s.open && !s.ended))
}
