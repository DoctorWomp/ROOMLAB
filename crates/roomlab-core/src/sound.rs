//! How sound travels. One thing happens; everyone within reach perceives their own version of it, and
//! nobody is told what they missed. What was really done and who heard what is kept for the operator.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::clock;
use crate::contracts::*;
use crate::error::Result;
use crate::events::{self, NewEvent};
use crate::world::{self, Entity, WorldOutcome, WorldRef};

/// Every way sound can take, hidden passages included. A locked door counts as one more room.
fn ways(conn: &Connection, run_id: &str, wid: &str) -> Result<HashMap<String, Vec<(String, i64)>>> {
    let mut st = conn.prepare(
        "SELECT e.from_loc, e.to_loc, COALESCE(d.state='LOCKED',0) FROM world_edges e
         LEFT JOIN world_entities d ON d.run_id=e.run_id AND d.world_id=e.world_id AND d.id=e.door_entity_id WHERE e.run_id=?1 AND e.world_id=?2 ORDER BY e.to_loc",
    )?;
    let mut out: HashMap<String, Vec<(String, i64)>> = HashMap::new();
    for row in st.query_map(params![run_id, wid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
        let (a, b, locked) = row?;
        out.entry(a).or_default().push((b, 1 + locked));
    }
    Ok(out)
}

/// How many rooms away each place is from `from`.
fn distances(ways: &HashMap<String, Vec<(String, i64)>>, from: &str) -> HashMap<String, i64> {
    let mut dist = HashMap::from([(from.to_string(), 0)]);
    let mut todo = vec![from.to_string()];
    while let Some(at) = todo.pop() {
        let d = dist[&at];
        for (to, cost) in ways.get(&at).into_iter().flatten() {
            if dist.get(to).is_none_or(|old| d + cost < *old) {
                dist.insert(to.clone(), d + cost);
                todo.push(to.clone());
            }
        }
    }
    dist
}

struct Listener {
    id: String,
    place: String,
    rooms_away: i64,
    /// "from the Stairwell", as this listener would put it.
    from: String,
}

/// Everyone in another place, with how far off the sound is and where it seems to come from. A way the
/// listener hasn't found isn't given away: then it comes from behind the wall.
fn elsewhere(conn: &Connection, run_id: &str, wid: &str, source: &str) -> Result<Vec<Listener>> {
    let ways = ways(conn, run_id, wid)?;
    let dist = distances(&ways, source);
    let mut out = vec![];
    for (id, place) in world::everyone(conn, run_id, wid)? {
        let Some(&rooms_away) = dist.get(&place).filter(|d| **d > 0) else { continue };
        let next = ways.get(&place).into_iter().flatten().find(|(to, cost)| dist.get(to).is_some_and(|d| d + cost == rooms_away));
        let seen = world::exits_for(conn, run_id, wid, &place, &id)?;
        let from = match next.and_then(|(to, _)| seen.iter().find(|e| &e.to == to)) {
            Some(e) => format!("from the {}", e.name),
            None => "from somewhere behind the wall".into(),
        };
        out.push(Listener { id, place, rooms_away, from });
    }
    Ok(out)
}

/// Tell each listener their version, and keep the whole truth for the operator.
#[allow(clippy::too_many_arguments)]
fn deliver(conn: &Connection, run_id: &str, w: &WorldRef, by: &str, at: &str, really: &str, heard: Vec<(Listener, Value, String)>, parent: &str, out: &mut WorldOutcome) -> Result<()> {
    let who: Vec<Value> = heard.iter().map(|(l, _, text)| json!({"who": l.id, "where": l.place, "as": text})).collect();
    let ev = events::append(conn, run_id, NewEvent::new(EventType::WorldStateChanged, OriginKind::World, "world", AudienceScope::OperatorOnly, json!({"sound": really, "by": by, "at": at, "heard": who})).room(&w.room_id).parents(vec![parent.into()]))?;
    let mut same: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (l, mut data, text) in heard {
        data["told"] = json!(true);
        world::obs(conn, run_id, &w.room_id, &l.id, &ev.event_id, ObsKind::Sound, data, ev.seq)?;
        same.entry(text).or_default().push(l.id);
    }
    for (text, ids) in same {
        world::world_msg(conn, run_id, &w.room_id, &text, ids, vec![ev.event_id.clone()], out)?;
    }
    Ok(())
}

const NUMBERS: [&str; 10] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];

pub fn number(n: i64) -> String {
    NUMBERS.get(n as usize).map(|s| s.to_string()).unwrap_or_else(|| n.to_string())
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Knocks reach the next room, and the far end of whatever they are made on. If a bell is about to ring
/// it falls together with the last knock: beside the one knocking you still hear all of them, elsewhere you don't.
pub fn knock(conn: &Connection, run_id: &str, w: &WorldRef, by: &str, at: &str, on: &Entity, count: i64, parent: &str, out: &mut WorldOutcome) -> Result<()> {
    let bell = clock::about_to_sound(conn, run_id, &w.world_id, by, at)?;
    let carries: Vec<String> = on.props.get("carries_to").and_then(|c| serde_json::from_value(c.clone()).ok()).unwrap_or_default();
    let n = count - bell.is_some() as i64;
    let mut heard = vec![];
    for l in elsewhere(conn, run_id, &w.world_id, at)? {
        let s = if n == 1 { "" } else { "s" };
        let text = if n < 1 {
            continue;
        } else if carries.contains(&l.place) {
            format!("{} hard knock{s} come{} through the {}.", capital(&number(n)), if n == 1 { "s" } else { "" }, on.name)
        } else if l.rooms_away == 1 {
            format!("You hear {} knock{s} {}.", number(n), l.from)
        } else {
            continue;
        };
        heard.push((l, json!({"sound": "knocks", "count": n}), text));
    }
    let drowned = bell.as_ref().map(|b| format!("; {} covers the last one", b.id.replace('_', " "))).unwrap_or_default();
    deliver(conn, run_id, w, by, at, &format!("{} knock{} on the {}{drowned}", number(count), if count == 1 { "" } else { "s" }, on.name), heard, parent, out)?;
    if let Some(b) = bell {
        clock::happen(conn, run_id, w, &b, out)?;
    }
    Ok(())
}

/// A shout is understood one room away. Two rooms away it is only a shout.
pub fn shout(conn: &Connection, run_id: &str, w: &WorldRef, by: (&str, &str), at: &str, words: &str, parent: &str, out: &mut WorldOutcome) -> Result<()> {
    let mut heard = vec![];
    for l in elsewhere(conn, run_id, &w.world_id, at)? {
        let (data, text) = match l.rooms_away {
            1 => (json!({"sound": "shout", "words": words}), format!("{} you hear {} shout: “{words}”", capital(&l.from), by.1)),
            2 => (json!({"sound": "shout"}), format!("Someone shouts far off, {}. You can’t make out the words.", l.from)),
            _ => continue,
        };
        heard.push((l, data, text));
    }
    deliver(conn, run_id, w, by.0, at, &format!("a shout: “{words}”"), heard, parent, out)
}

/// Talk next door is only voices, and is mentioned once per beat.
pub fn voices(conn: &Connection, run_id: &str, w: &WorldRef, by: &str, at: &str, parent: &str, out: &mut WorldOutcome) -> Result<()> {
    let since: i64 = conn.query_row(
        "SELECT COALESCE(MAX(seq),0) FROM events WHERE run_id=?1 AND room_id=?2 AND event_type='WORLD_STATE_CHANGED' AND json_extract(payload_json,'$.tick')=1",
        params![run_id, w.room_id],
        |r| r.get(0),
    )?;
    let mut heard = vec![];
    for l in elsewhere(conn, run_id, &w.world_id, at)?.into_iter().filter(|l| l.rooms_away == 1) {
        let already: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM observations WHERE run_id=?1 AND observer_id=?2 AND room_id=?3 AND kind='SOUND' AND seq>?4 AND json_extract(data_json,'$.voices')=?5)",
            params![run_id, l.id, w.room_id, since, at],
            |r| r.get(0),
        )?;
        if !already {
            let text = format!("You hear voices {}, too low to make out.", l.from);
            heard.push((l, json!({"sound": "voices", "voices": at}), text));
        }
    }
    if heard.is_empty() { Ok(()) } else { deliver(conn, run_id, w, by, at, "talking", heard, parent, out) }
}

/// Something heavy being worked is heard next door.
#[allow(clippy::too_many_arguments)]
pub fn noise(conn: &Connection, run_id: &str, w: &WorldRef, by: &str, at: &str, what: &str, sees: &[String], parent: &str, out: &mut WorldOutcome) -> Result<()> {
    let heard: Vec<_> = elsewhere(conn, run_id, &w.world_id, at)?
        .into_iter()
        .filter(|l| l.rooms_away == 1 && !sees.contains(&l.place))
        .map(|l| {
            let text = format!("You hear {what} {}.", l.from);
            (l, json!({"sound": what}), text)
        })
        .collect();
    if heard.is_empty() { Ok(()) } else { deliver(conn, run_id, w, by, at, what, heard, parent, out) }
}

/// What really sounded and what each character made of it, newest first. Operator truth.
pub fn log(conn: &Connection, run_id: &str, room_id: &str) -> Result<Vec<Value>> {
    let mut st = conn.prepare("SELECT seq, payload_json FROM events WHERE run_id=?1 AND room_id=?2 AND event_type='WORLD_STATE_CHANGED' AND json_extract(payload_json,'$.heard') IS NOT NULL ORDER BY seq DESC LIMIT 40")?;
    let rows = st.query_map(params![run_id, room_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(seq, p)| {
            let mut v: Value = serde_json::from_str(&p)?;
            v["seq"] = json!(seq);
            Ok(v)
        })
        .collect()
}
