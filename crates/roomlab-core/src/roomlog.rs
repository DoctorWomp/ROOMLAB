//! Debug log of one room: what was said, and what happened behind each line (who was offered a turn
//! and why, how long it waited and took, what the model was sent and how much of its work was hidden
//! thinking). Written for a person (.md) and in full for tools (.json). It holds the operator's truth,
//! private messages included, so it is never a public export.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::error::Result;
use crate::ids::{now_utc, slug};
use crate::settings::Settings;
use crate::{agent, redact, room, Engine};

pub const LOG_FORMAT: &str = "roomlab-room-log-v1";

/// Rows of a query about this run and room, as JSON objects. `*_json` columns are parsed.
fn rows(conn: &Connection, sql: &str, run_id: &str, room_id: &str) -> Result<Vec<Value>> {
    let mut st = conn.prepare(sql)?;
    let cols: Vec<String> = st.column_names().iter().map(|s| s.to_string()).collect();
    let out = st
        .query_map(params![run_id, room_id], |r| {
            let mut m = serde_json::Map::new();
            for (i, c) in cols.iter().enumerate() {
                let v = match r.get::<_, rusqlite::types::Value>(i)? {
                    rusqlite::types::Value::Integer(n) => json!(n),
                    rusqlite::types::Value::Real(f) => json!(f),
                    rusqlite::types::Value::Text(t) => match c.strip_suffix("_json").and_then(|_| serde_json::from_str(&t).ok()) {
                        Some(parsed) => parsed,
                        None => json!(t),
                    },
                    _ => Value::Null,
                };
                m.insert(c.trim_end_matches("_json").to_string(), v);
            }
            Ok(Value::Object(m))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(out)
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn n(v: &Value, k: &str) -> Option<i64> {
    v[k].as_i64()
}

/// 12:41:07 from an RFC 3339 time.
fn clock(utc: &str) -> &str {
    utc.get(11..19).unwrap_or(utc)
}

fn clock_ms(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|t| t.format("%H:%M:%S").to_string()).unwrap_or_default()
}

fn secs(ms: Option<i64>) -> String {
    ms.map(|x| format!("{:.1} s", x as f64 / 1000.0)).unwrap_or_else(|| "?".into())
}

fn median(mut v: Vec<i64>) -> Option<i64> {
    v.sort_unstable();
    (!v.is_empty()).then(|| v[v.len() / 2])
}

pub fn collect(conn: &Connection, run_id: &str, room_id: &str, settings: &Settings) -> Result<Value> {
    let info = room::get_room(conn, run_id, room_id)?;
    let members: Vec<Value> = info
        .members
        .iter()
        .map(|m| {
            let mut v = serde_json::to_value(m)?;
            if let Ok(p) = agent::get_profile(conn, run_id, &m.agent_id) {
                v["profile"] = serde_json::to_value(p)?;
            }
            Ok(v)
        })
        .collect::<Result<_>>()?;
    let mut provider = serde_json::to_value(&settings.provider)?;
    if let Some(p) = provider.as_object_mut() {
        p.remove("api_key");
    }
    Ok(json!({
        "format": LOG_FORMAT,
        "app_version": env!("CARGO_PKG_VERSION"),
        "exported_at": now_utc(),
        "notice": "Debug log for the operator. Contains private messages, private notes that were quoted, and agents' instructions. No API keys, no pictures or files, and no hidden model thinking (RoomLab never stores it).",
        "run": rows(conn, "SELECT id, name, session_type, mode, contaminated, paused, budget_turns, used_turns, budget_output_tokens, used_output_tokens, max_chain_depth, created_at FROM experiment_runs WHERE id=?1 AND ?2=?2", run_id, room_id)?.pop(),
        "model_settings_now": provider,
        "room": {"id": info.id, "name": info.name, "kind": info.kind, "rule_revision": info.rule_revision, "settings": info.settings},
        "members": members,
        "messages": rows(conn, "SELECT m.*, e.wall_time_utc, a.display_name AS author_name FROM messages m LEFT JOIN events e ON e.run_id=m.run_id AND e.event_id=m.source_event_id LEFT JOIN agents a ON a.run_id=m.run_id AND a.id=m.author_id WHERE m.run_id=?1 AND m.room_id=?2 ORDER BY m.seq", run_id, room_id)?,
        "attachments": rows(conn, "SELECT id, original_name, mime, width, height, size_bytes, length(body) AS text_chars, uploader_id, source_json FROM attachments WHERE run_id=?1 AND room_id=?2 ORDER BY created_at", run_id, room_id)?,
        "web": rows(conn, "SELECT at, kind, what, agent_id, result FROM web_log WHERE run_id=?1 AND room_id=?2 ORDER BY at, rowid", run_id, room_id)?,
        "turns": rows(conn, "SELECT j.*, a.display_name AS agent_name FROM jobs j LEFT JOIN agents a ON a.run_id=j.run_id AND a.id=j.agent_id WHERE j.run_id=?1 AND j.room_id=?2 ORDER BY j.enqueued_wall_ms, j.enqueued_seq", run_id, room_id)?,
        "model_requests": rows(conn, "SELECT p.* FROM provider_requests p JOIN jobs j ON j.run_id=p.run_id AND j.job_id=p.job_id WHERE p.run_id=?1 AND j.room_id=?2 ORDER BY p.wall_start_ms", run_id, room_id)?,
        "turn_log": rows(conn, "SELECT t.*, a.display_name AS agent_name FROM turn_log t LEFT JOIN agents a ON a.run_id=t.run_id AND a.id=t.agent_id WHERE t.run_id=?1 AND t.room_id=?2 ORDER BY t.seq, t.rowid", run_id, room_id)?,
        // Events without a room apply to the whole run: settings, pauses, changes to agents.
        "events": rows(conn, "SELECT seq, event_id, wall_time_utc, event_type, origin_kind, origin_id, audience_scope, payload_json, parent_event_ids_json, room_id FROM events WHERE run_id=?1 AND (room_id=?2 OR room_id IS NULL) ORDER BY seq", run_id, room_id)?,
    }))
}

/// What the agent had in front of it.
fn seen(receipt: &Value, seq_of: &HashMap<&str, i64>) -> String {
    let none = vec![];
    let list = |v: &'_ Value| v.as_array().cloned().unwrap_or_else(|| none.clone());
    if receipt.is_null() {
        return "\n>   saw: not recorded".into();
    }
    let saw = &receipt["saw"];
    let messages = list(&saw["messages"]);
    let mut out = format!("\n>   saw {} message(s)", messages.len());
    if let Some(oldest) = messages.first().and_then(|m| seq_of.get(m.as_str()?)) {
        out.push_str(&format!(" back to #{oldest}"));
    }
    for f in list(&saw["files"]) {
        let (shown, total) = (n(&f, "shown").unwrap_or(0), n(&f, "total").unwrap_or(0));
        out.push_str(&format!(" · {}: {}", s(&f, "name"), if shown == total { "all of it".into() } else { format!("{}%", shown * 100 / total.max(1)) }));
    }
    for p in list(&receipt["pictures"]) {
        out.push_str(&format!(" · picture {}: {}", s(&p, "name"), s(&p, "status").to_lowercase().replace('_', " ")));
    }
    if saw["blind"] == true {
        out.push_str(" · blind: the others' answers were withheld");
    }
    if list(&receipt["sent"]).len() > 1 {
        let why: Vec<String> = list(&receipt["sent"]).iter().map(|x| s(x, "why").to_string()).collect();
        out.push_str(&format!("\n>   sent {} times: {}", why.len(), why.join("; ")));
    }
    for l in list(&receipt["looked_up"]) {
        let what = match s(&l, "kind") { "SEARCH" => "searched for", "LEFT_OUT" => "left out", _ => "opened" };
        out.push_str(&format!("\n>   {what} “{}”: {}", s(&l, "what"), s(&l, "result")));
    }
    if let Some(m) = receipt["copied"]["message_id"].as_str() {
        out.push_str(&format!("\n>   first copied {} words from #{} ({})", receipt["copied"]["words"], seq_of.get(m).copied().unwrap_or(0), s(&receipt["copied"], "outcome").to_lowercase().replace('_', " ")));
    }
    out
}

/// What the request to the model looked like, in one or two lines.
fn mechanics(turn: &Value, req: Option<&Value>, done: Option<&Value>, seq_of: &HashMap<&str, i64>) -> String {
    let mut out = format!("turn: {}", s(turn, "reason"));
    let waited = n(turn, "started_wall_ms").or(n(turn, "finished_wall_ms")).zip(n(turn, "enqueued_wall_ms")).map(|(a, b)| (a - b).max(0));
    out.push_str(&format!(" · queued {}", secs(waited)));
    let Some(r) = req else { return out };
    let took = n(r, "wall_end_ms").zip(n(r, "wall_start_ms")).map(|(a, b)| a - b);
    out.push_str(&format!(" · model took {} (first visible word after {})", secs(took), secs(n(r, "first_token_ms"))));
    let u = &r["usage"];
    let sampling = &r["sampling"];
    out.push_str(&format!("\n>   {} · thinking {} · read {} tokens", r["resolved_model"].as_str().or(r["requested_model"].as_str()).unwrap_or("?"), s(sampling, "thinking").to_lowercase(), n(u, "prompt_tokens").or(n(r, "prompt_tokens_est")).unwrap_or(0)));
    if let Some(c) = n(u, "completion_tokens") {
        out.push_str(&format!(" · wrote {c}"));
        if let Some(h) = n(u, "reasoning_tokens").filter(|h| *h > 0) {
            out.push_str(&format!(", of which {h} hidden thinking ({}%)", h * 100 / c.max(1)));
        }
        out.push_str(&format!(" · limit {}", n(sampling, "max_tokens").unwrap_or(0)));
    }
    if let Some(p) = done.map(|d| &d["payload"]["pictures"]).filter(|p| !matches!(s(p, "status"), "NONE" | "")) {
        out.push_str(&format!(" · pictures {} ({} sent)", s(p, "status").to_lowercase(), n(p, "sent").unwrap_or(0)));
    }
    if n(r, "repair_attempted") == Some(1) {
        out.push_str(" · had to be asked a second time");
    }
    if let Some(e) = r["error"].as_str() {
        out.push_str(&format!(" · error: {e}"));
    }
    out.push_str(&seen(&r["receipt"], seq_of));
    out
}

pub fn render(log: &Value) -> String {
    let none = vec![];
    let list = |k: &str| log[k].as_array().unwrap_or(&none);
    let (messages, turns, events) = (list("messages"), list("turns"), list("events"));
    let settings = &log["model_settings_now"];
    let mut o = format!("# RoomLab debug log: {}\n\n", s(&log["room"], "name"));
    o.push_str(&format!("> **Private.** {}\n> Times are UTC. Everything here is also in the .json file next to it, in more detail.\n\n", s(log, "notice")));

    o.push_str("## Setup\n\n");
    o.push_str(&format!("- RoomLab {}, exported {}\n", s(log, "app_version"), s(log, "exported_at")));
    o.push_str(&format!("- Run: {} ({}), {} of {} turns used\n", s(&log["run"], "name"), s(&log["run"], "id"), log["run"]["used_turns"], log["run"]["budget_turns"]));
    o.push_str(&format!("- Model settings at export: {} · {} · thinking {} · reasoning allowance {} · {} at once · silence limit {} s · pictures {} · temperature {}\n",
        s(settings, "provider_kind"), settings["model_id"].as_str().unwrap_or("no model"), s(settings, "thinking"), settings["reasoning_allowance_tokens"], settings["parallel_replies"], settings["timeout_secs"], s(settings, "pictures"), (settings["temperature"].as_f64().unwrap_or(0.0) * 100.0).round() / 100.0));
    o.push_str(&format!("- Room settings: `{}`\n\n", log["room"]["settings"]));

    o.push_str("| Member | Id | Level | Expression | Status | Role |\n|---|---|---|---|---|---|\n");
    for m in list("members") {
        let p = &m["profile"];
        o.push_str(&format!("| {} {} | {} | {} | {} | {} | {} |\n", s(m, "icon"), cell(s(m, "display_name")), s(m, "agent_id"), s(m, "cognition"), s(p, "soma_mode"), s(m, "status"), cell(s(&p["character"], "role"))));
    }
    for m in list("members").iter().filter(|m| s(m, "kind") == "AGENT") {
        let p = &m["profile"];
        o.push_str(&format!("\n**{}** persona: {}\n\nDirective: {}\n", s(m, "display_name"), s(p, "persona"), s(p, "directive")));
    }

    // Requests by turn. The last one counts; a turn that was put back has several.
    let mut request: HashMap<&str, &Value> = HashMap::new();
    for r in list("model_requests") {
        request.insert(s(r, "job_id"), r);
    }
    let finished: HashMap<&str, &Value> = events.iter().filter(|e| s(e, "event_type") == "INFERENCE_COMPLETED").map(|e| (s(&e["payload"], "provider_request_id"), e)).collect();
    let seq_of: HashMap<&str, i64> = messages.iter().map(|m| (s(m, "message_id"), n(m, "seq").unwrap_or(0))).collect();
    let mech = |t: &Value| {
        let r = request.get(s(t, "job_id")).copied();
        mechanics(t, r, r.and_then(|r| finished.get(s(r, "id")).copied()), &seq_of)
    };

    // Which turn a message or action came from. A chat reply is named in the outcome of its turn. In a story
    // the outcome says what was done, so there it is the turn the character was taking at that moment.
    let ended: HashMap<&str, i64> = events.iter().filter(|e| s(e, "event_type") == "JOB_FINISHED").map(|e| (s(&e["payload"], "job_id"), n(e, "seq").unwrap_or(0))).collect();
    let taking = |who: &str, seq: i64| {
        let end = |t: &&Value| ended.get(s(t, "job_id")).copied().unwrap_or(0);
        turns.iter().filter(|t| s(t, "agent_id") == who && n(t, "enqueued_seq").unwrap_or(0) < seq && end(t) > seq).min_by_key(end)
    };
    let mut said_in: HashMap<&str, &Value> = HashMap::new();
    for m in messages.iter().filter(|m| s(m, "author_kind") == "AGENT") {
        let id = s(m, "message_id");
        if let Some(t) = turns.iter().find(|t| s(t, "outcome").contains(id)).or_else(|| taking(s(m, "author_id"), n(m, "seq").unwrap_or(0))) {
            said_in.insert(id, t);
        }
    }
    let mut did: HashMap<&str, Vec<&str>> = HashMap::new();
    for e in events.iter().filter(|e| s(e, "event_type") == "ACTION_EXECUTED" && e["payload"]["accepted"] == true) {
        let only_words = matches!(s(&e["payload"]["request"], "action"), "" | "SPEAK" | "ASK" | "SHOUT" | "WHISPER" | "WAIT" | "NO_OP");
        if let Some(t) = taking(s(e, "origin_id"), n(e, "seq").unwrap_or(0)).filter(|_| !only_words) {
            did.entry(s(t, "job_id")).or_default().push(s(&e["payload"], "detail"));
        }
    }
    let spoke = |t: &Value| said_in.values().any(|x| s(x, "job_id") == s(t, "job_id"));
    let acts = |t: &Value| did.get(s(t, "job_id")).map(|d| d.join("; "));

    o.push_str("\n## Numbers per agent\n\n| Agent | Turns | Spoke | Only acted | Silent | Failed | Dropped | Median wait | Median model time | Median read | Written | Hidden thinking |\n|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    let mut by_agent: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
    for t in turns {
        by_agent.entry(t["agent_name"].as_str().unwrap_or(s(t, "agent_id"))).or_default().push(t);
    }
    for (name, ts) in &by_agent {
        let of = |st: &str| ts.iter().filter(|t| s(t, "status") == st).count();
        let done = |f: &dyn Fn(&Value) -> bool| ts.iter().filter(|t| s(t, "status") == "DONE" && f(t)).count();
        let (said, acted) = (ts.iter().filter(|t| spoke(t)).count(), done(&|t| !spoke(t) && acts(t).is_some()));
        let rs: Vec<&Value> = ts.iter().filter_map(|t| request.get(s(t, "job_id")).copied()).collect();
        let sum = |k: &str| rs.iter().filter_map(|r| n(&r["usage"], k)).sum::<i64>();
        let (wrote, hidden) = (sum("completion_tokens"), sum("reasoning_tokens"));
        o.push_str(&format!("| {} | {} | {said} | {acted} | {} | {} | {} | {} | {} | {} | {wrote} | {}% |\n",
            cell(name), ts.len(), done(&|t| !spoke(t) && acts(t).is_none()), of("FAILED"), of("CANCELLED") + of("STALE"),
            secs(median(ts.iter().filter_map(|t| n(t, "started_wall_ms").zip(n(t, "enqueued_wall_ms")).map(|(a, b)| (a - b).max(0))).collect())),
            secs(median(rs.iter().filter_map(|r| n(r, "wall_end_ms").zip(n(r, "wall_start_ms")).map(|(a, b)| a - b)).collect())),
            median(rs.iter().filter_map(|r| n(&r["usage"], "prompt_tokens")).collect()).map(|x| format!("{x} tokens")).unwrap_or_else(|| "?".into()),
            hidden * 100 / wrote.max(1)));
    }

    // ── the conversation, with what happened around it ──
    let files: HashMap<&str, &Value> = list("attachments").iter().map(|a| (s(a, "id"), a)).collect();
    let mut decisions: HashMap<&str, Vec<&Value>> = HashMap::new();
    for t in list("turn_log") {
        decisions.entry(s(t, "trigger_event_id")).or_default().push(t);
    }
    let by_id: HashMap<&str, &Value> = messages.iter().map(|m| (s(m, "message_id"), m)).collect();
    let name_of = |id: &str| list("members").iter().find(|m| s(m, "agent_id") == id).map(|m| s(m, "display_name").to_string()).unwrap_or_else(|| id.to_string());
    let mut entries: Vec<(i64, String)> = vec![];
    for m in messages {
        let id = s(m, "message_id");
        let private = matches!(s(m, "visibility"), "DIRECT" | "PARENT_ONLY");
        let to = m["recipient_ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(name_of).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        let mut e = format!("### #{} · {} · {}{}\n\n", m["seq"], clock(s(m, "wall_time_utc")), m["author_name"].as_str().unwrap_or(s(m, "author_id")), if private { format!(" → {to} (private)") } else if s(m, "visibility") == "OPERATOR_ONLY" { " (notice, only you see it)".into() } else { String::new() });
        e.push_str(s(m, "text"));
        e.push('\n');
        if let Some(steps) = m["reaction_lane"]["steps"].as_array() {
            e.push_str(&format!("\nReaction lane: {}\n", steps.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" → ")));
        }
        for a in m["attachments"].as_array().unwrap_or(&none).iter().filter_map(|a| a.as_str()) {
            match files.get(a) {
                Some(f) if !s(&f["source"], "url").is_empty() => e.push_str(&format!("\n{}: {} — {}\n", if f["source"]["cited"] == true { "Source" } else { "Shared page" }, s(f, "original_name"), s(&f["source"], "url"))),
                Some(f) => e.push_str(&format!("\nAttached: {} ({}, {} bytes)\n", s(f, "original_name"), match n(f, "text_chars") { Some(c) => format!("{c} characters"), None => format!("{}×{}", f["width"], f["height"]) }, f["size_bytes"])),
                None => e.push_str(&format!("\nAttached: {a} (no longer there)\n")),
            }
        }
        if let Some(t) = said_in.get(id) {
            e.push_str(&format!("\n> {}\n", mech(t)));
            if let Some(what) = acts(t) {
                e.push_str(&format!(">   also did: {what}\n"));
            }
            let missed: Vec<String> = messages.iter().filter(|h| s(h, "author_kind") == "HUMAN" && n(h, "seq") > n(t, "enqueued_seq") && n(h, "seq") < n(m, "seq") && s(h, "message_id") != s(t, "trigger_message_id")).map(|h| format!("#{}", h["seq"])).collect();
            if let Some(q) = by_id.get(s(t, "trigger_message_id")) {
                e.push_str(&format!(">   answers #{} ({})\n", q["seq"], q["author_name"].as_str().unwrap_or("?")));
            }
            if !missed.is_empty() {
                e.push_str(&format!(">   ⚠ you wrote {} while this was waiting or being written\n", missed.join(", ")));
            }
        }
        // Who got a turn because of this message, and who didn't.
        let mut offers = vec![];
        for d in decisions.get(s(m, "source_event_id")).into_iter().flatten() {
            let who = d["agent_name"].as_str().unwrap_or(s(d, "agent_id"));
            match s(d, "outcome") {
                "OFFERED_TURN" => offers.push(format!("{who} gets a turn ({})", s(d, "detail"))),
                "SUPPRESSED_BY_POLICY" => offers.push(format!("{who} doesn't ({})", s(d, "detail"))),
                "COALESCED" => offers.push(format!("{who}: added to a turn already waiting")),
                _ => {}
            }
        }
        if !offers.is_empty() {
            e.push_str(&format!("\n> next: {}\n", offers.join("; ")));
        }
        entries.push((n(m, "seq").unwrap_or(0), e));
    }
    // Turns that produced no message.
    let last = messages.last().and_then(|m| n(m, "seq")).unwrap_or(0) + 1;
    for t in turns.iter().filter(|t| !spoke(t)) {
        let at = n(t, "finished_wall_ms").or(n(t, "started_wall_ms")).or(n(t, "enqueued_wall_ms")).map(clock_ms).unwrap_or_default();
        let seq = match s(t, "status") { "QUEUED" | "RUNNING" => i64::MAX, _ => ended.get(s(t, "job_id")).copied().unwrap_or(n(t, "enqueued_seq").unwrap_or(last) + 1) };
        let what = acts(t).map(|a| format!("said nothing, but acted: {a}")).unwrap_or_else(|| format!("posted nothing: {} {}", s(t, "status"), s(t, "outcome")));
        entries.push((seq, format!("- `{at}` **{}** {what}\n> {}\n", t["agent_name"].as_str().unwrap_or(s(t, "agent_id")), mech(t))));
    }
    for e in events {
        let p = &e["payload"];
        let what = match s(e, "event_type") {
            "PROVIDER_STATUS" => format!("model settings saved: {} · {}", s(p, "provider_kind"), p["model_id"].as_str().unwrap_or("no model")),
            "SETTINGS_CHANGED" | "INTERVENTION" | "AGENT_CREATED" | "AGENT_UPDATED" | "AGENT_STATUS" | "MEMBERSHIP_CHANGED" | "RUN_PAUSED" | "RUN_RESUMED" | "RUN_STEPPED" | "ACTION_REJECTED" => {
                format!("{}: `{}`", s(e, "event_type").to_lowercase().replace('_', " "), p.to_string().chars().take(400).collect::<String>())
            }
            _ => continue,
        };
        entries.push((n(e, "seq").unwrap_or(0), format!("- `{}` {what}\n", clock(s(e, "wall_time_utc")))));
    }
    entries.sort_by_key(|e| e.0);
    o.push_str("\n## Conversation and what happened behind it\n\n");
    for (_, e) in entries {
        o.push_str(&e);
        o.push('\n');
    }
    o
}

/// Text for a table cell.
fn cell(t: &str) -> String {
    t.replace('|', "\\|").replace(['\r', '\n'], " ")
}

impl Engine {
    /// Write the log of a room to the exports folder. Returns the readable file; the .json is next to it.
    pub fn export_room_log(&self, run_id: &str, room_id: &str) -> Result<PathBuf> {
        self.require_operator()?;
        let settings = self.settings();
        let log = self.read(|c| collect(c, run_id, room_id, &settings))?;
        let secrets = self.secret_values();
        let stamp = s(&log, "exported_at").replace([':', '.'], "-");
        let base = format!("roomlog_{}_{stamp}", slug(s(&log["room"], "name")));
        std::fs::create_dir_all(&self.paths.exports)?; // someone may have tidied it away while RoomLab was open
        let md = self.paths.exports.join(format!("{base}.md"));
        std::fs::write(&md, redact::redact(&render(&log), &secrets))?;
        std::fs::write(self.paths.exports.join(format!("{base}.json")), redact::redact(&serde_json::to_string_pretty(&log)?, &secrets))?;
        Ok(md)
    }
}
