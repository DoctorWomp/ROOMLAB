//! Job execution (§8.4): claim → (L0 policy | authorized context → model stream) →
//! parse/validate (≤1 bounded repair) → commit → account. Streaming drafts are reported
//! to the UI but nothing is durable until the action gate accepts the final output.

use std::sync::atomic::Ordering;

/// Room for hidden thinking when a model turns out to need it and the setting leaves too little.
pub const THINKING_ROOM: i64 = 4000;

/// Most agents that can use the model at once, whatever the setting says.
pub const MAX_PARALLEL: u32 = 4;

use rusqlite::params;
use serde::Serialize;
use serde_json::json;

use crate::actions::{self, ActionContext, ParseOutcome};
use crate::audience::Audience;
use crate::auth;
use crate::comms::{self, PostSpec};
use crate::context::{self, ChatMsg};
use crate::contracts::*;
use crate::copycheck;
use crate::crucible;
use crate::demo::{self, DemoInput};
use crate::error::{CoreError, Result};
use crate::events::{self, NewEvent};
use crate::factcheck::{self, Doubt};
use crate::ids::{estimate_tokens, new_id, now_ms, sha256_hex};
use crate::memory;
use crate::providers::{self, openai_compat};
use crate::receipt::{self, CopiedFrom, Receipt, SawPicture, Sent};
use crate::room;
use crate::rounds;
use crate::scheduler::{self, Job, Lane};
use crate::scout;
use crate::spawn;
use crate::trash;
use crate::web;
use crate::Engine;

mod lookup;

#[derive(Serialize, Clone, Debug)]
pub struct DraftUpdate {
    pub run_id: String,
    pub job_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub room_id: String,
    pub text: String,
    pub done: bool,
    /// Being written blind: that it is under way is no secret, the words are.
    pub held: bool,
    /// Set while drafting a private reply, so a view that may not see it can skip it.
    pub private_with: Option<String>,
    /// Being written in a story. Who hears it, if anyone, is only settled when it is said.
    #[serde(default)]
    pub in_story: bool,
}

impl DraftUpdate {
    /// May this view watch it being written? That it is finished may always be known.
    pub fn may_be_watched(&self, role: crate::ViewRole) -> bool {
        role == crate::ViewRole::Operator || self.done || !self.in_story && self.private_with.as_deref().is_none_or(|w| w == crate::HUMAN_ID)
    }
}

/// The model reached its limit without writing a single visible word.
fn ran_out(r: &openai_compat::GenResult) -> bool {
    r.text.trim().is_empty() && r.finish_reason.as_deref() == Some("length")
}

fn mentions_thinking(e: &CoreError) -> bool {
    let m = e.to_string().to_lowercase();
    ["reasoning", "thinking", "chat_template"].iter().any(|w| m.contains(w))
}

/// The turn being worked on, and when it began: what decides whether it was stopped.
#[derive(Clone, Copy)]
struct Turn<'a> {
    epoch: u64,
    job_id: &'a str,
}

#[derive(Serialize, Clone, Debug)]
pub struct JobReport {
    pub job_id: String,
    pub agent_id: String,
    pub room_id: String,
    pub outcome: String,
    pub model_id: Option<String>,
    pub accepted: Vec<bool>,
    pub detail: String,
}

/// What to do with the turns that are waiting when a reply fails.
#[derive(Clone, Copy)]
enum Others<'a> {
    Keep,
    /// The server is gone: nobody would get an answer.
    SetAside,
    /// Only this model fails; agents with another one carry on.
    SetAsideFor(&'a str),
}

/// What requests on the side cost.
#[derive(Default)]
struct Aside {
    calls: i64,
    prompt: i64,
    output: i64,
    /// The model that answered, as the server names it.
    model: Option<String>,
}

/// The receipt of the reply being written, and where it is kept.
struct Note<'a> {
    run_id: &'a str,
    request_id: &'a str,
    pictures: &'a [String],
    receipt: Receipt,
}

/// The words an outcome would post.
fn spoken(p: &ParseOutcome) -> Option<&str> {
    match p {
        ParseOutcome::Action(a) if matches!(a.action, ActionKind::Speak | ActionKind::Ask) => a.message_text.as_deref(),
        ParseOutcome::PlainSpeech(t) => Some(t),
        _ => None,
    }
}

impl Engine {
    pub async fn can_see(&self, mode: PictureMode, target: &providers::Target) -> bool {
        match mode {
            PictureMode::On => true,
            PictureMode::Off => false,
            // Pictures leave this computer only when the operator chose ON.
            PictureMode::Auto if !target.is_loopback => false,
            PictureMode::Auto => {
                let sees = openai_compat::reports_vision(&target.endpoint, &target.model_id).await.unwrap_or(false);
                self.note_sight(target.model_id.clone(), sees);
                sees
            }
        }
    }

    /// How much of the text files fits next to everything else in the model's context (see
    /// `context::FILE_CHARS`). Replies written at the same time share that context.
    async fn file_space(&self, run_id: &str, job: &Job, target: &providers::Target) -> Result<usize> {
        let Some(size) = openai_compat::context_size(&target.endpoint, &target.model_id).await else { return Ok(context::FILE_CHARS) };
        let alone = self.read(|c| room::room_settings(c, run_id, &job.room_id))?.open_chat;
        let share = if alone { 1 } else { self.settings().provider.parallel_replies.clamp(1, MAX_PARALLEL) as i64 };
        // Room for the reply, and for the rules and recent chat.
        let tokens = size / share - job.token_ceiling - target.reasoning_allowance - 3500;
        Ok((tokens * 3).clamp(1500, 60_000) as usize)
    }

    /// Prepare the pictures that can be sent. Unreadable ones, and ones this model already refused,
    /// are left out, and the prompt then says they aren't shown.
    async fn load_pictures(&self, run_id: &str, model: &str, ids: &[String]) -> Result<Vec<(String, String)>> {
        let files = self.read(|c| {
            let mut v = vec![];
            for id in ids.iter().filter(|id| self.sight(&format!("{model}/{id}")) != Some(false)) {
                let row = c.query_row("SELECT stored_name, sha256 FROM attachments WHERE run_id=?1 AND id=?2", params![run_id, id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)));
                if let Ok((name, hash)) = row {
                    v.push((id.clone(), name, hash));
                }
            }
            Ok(v)
        })?;
        let dir = self.paths.attachments.clone();
        tokio::task::spawn_blocking(move || files.into_iter().filter_map(|(id, name, hash)| Some((id, crate::attachments::load_for_model(&dir, &name, &hash).ok()?))).collect())
            .await
            .map_err(|e| CoreError::Invalid(format!("picture preparation stopped: {e}")))
    }

    fn latest_message_since(&self, run_id: &str, agent: &str, room: &str, seq: i64) -> Option<String> {
        self.read(|c| {
            Ok(c.query_row(
                "SELECT message_id FROM messages WHERE run_id=?1 AND author_id=?2 AND room_id=?3 AND seq > ?4 ORDER BY seq DESC LIMIT 1",
                params![run_id, agent, room, seq],
                |r| r.get::<_, String>(0),
            )
            .ok())
        })
        .ok()
        .flatten()
    }

    fn close_job(&self, run_id: &str, job: &Job, outcome: TurnOutcome, status: &str, detail: &str, before_seq: i64) -> Result<()> {
        let produced = self.latest_message_since(run_id, &job.agent_id, &job.room_id, before_seq);
        self.tx(|c| {
            scheduler::log_turn(c, run_id, &job.agent_id, Some(&job.room_id), Some(&job.trigger_event_id), outcome, detail)?;
            scheduler::finish(c, run_id, &job.job_id, status, detail)?;
            events::advance_sim_clock(c, run_id, 1000)?;
            if status == "DONE" {
                crucible::advance(c, run_id, job, produced.as_deref())?;
                if produced.is_none() {
                    scheduler::hand_on(c, run_id, job)?;
                }
            }
            Ok(())
        })
    }

    /// Execute a job for an L0 scripted agent. No model calls; outputs labelled DEMO.
    pub fn execute_demo_job(&self, run_id: &str, job: &Job) -> Result<JobReport> {
        let before = self.read(|c| events::current_seq(c, run_id))?;
        let decisions = self.read(|c| {
            let agent = auth::require_agent(c, run_id, &job.agent_id)?;
            let kind = room::room_kind(c, run_id, &job.room_id)?;
            let trigger = match &job.trigger_message_id {
                Some(m) => comms::get_message(c, run_id, m).ok(),
                None => None,
            };
            demo::decide(c, &DemoInput { run_id, job, agent: &agent, room_kind: kind, trigger, seq: before })
        })?;
        let ctx = ActionContext { room_id: job.room_id.clone(), chain_depth: job.chain_depth, is_demo: true, model_id: None, trigger_event_id: Some(job.trigger_event_id.clone()), private_with: job.private_with.clone(), ..Default::default() };
        let mut accepted = vec![];
        let mut details = vec![];
        for d in &decisions {
            let r = self.submit_action(run_id, d, &ctx)?;
            accepted.push(r.accepted);
            details.push(format!("{} {}", d.action.as_str(), if r.accepted { "ok".to_string() } else { r.reason_code.as_str() }));
        }
        self.tx(|c| scheduler::charge(c, run_id, &job.agent_id, 0, 0, true))?;
        let (outcome, detail) = if decisions.is_empty() {
            (TurnOutcome::ExplicitNoop, "scripted silence (NO_OP)".to_string())
        } else {
            (TurnOutcome::Generated, details.join("; "))
        };
        if decisions.is_empty() {
            self.tx(|c| {
                events::append(c, run_id, NewEvent::new(EventType::ActionExecuted, OriginKind::Agent, &job.agent_id, AudienceScope::OperatorOnly, json!({"action": "NO_OP", "is_demo": true, "detail": "scripted silence"})).room(&job.room_id))?;
                Ok(())
            })?;
        }
        self.close_job(run_id, job, outcome, "DONE", &detail, before)?;
        Ok(JobReport { job_id: job.job_id.clone(), agent_id: job.agent_id.clone(), room_id: job.room_id.clone(), outcome: outcome.as_str(), model_id: None, accepted, detail })
    }

    fn fail_model_job(&self, run_id: &str, job: &Job, agent_name: &str, why: &str, others: Others) -> Result<JobReport> {
        let before = self.read(|c| events::current_seq(c, run_id))?;
        self.tx(|c| {
            events::append(c, run_id, NewEvent::new(EventType::InferenceFailed, OriginKind::System, "gateway", AudienceScope::OperatorOnly, json!({"job_id": job.job_id, "agent_id": job.agent_id, "error": why})).room(&job.room_id))?;
            let only = match others {
                Others::Keep => Some(None),
                Others::SetAside => None,
                Others::SetAsideFor(model) => Some(Some(model)),
            };
            let mut n = 0;
            if only != Some(None) {
                n = c.execute(
                    "UPDATE jobs SET status='CANCELLED', outcome=?3, finished_wall_ms=?2 WHERE run_id=?1 AND status='QUEUED'
                     AND agent_id IN (SELECT a.id FROM agents a LEFT JOIN agent_profiles p ON p.run_id=a.run_id AND p.agent_id=a.id
                                      WHERE a.run_id=?1 AND a.cognition != 'L0_SCRIPTED' AND (?4 IS NULL OR COALESCE(json_extract(p.profile_json,'$.model_id'),?5)=?4))",
                    params![run_id, now_ms(), scheduler::MODEL_UNAVAILABLE, only.flatten(), self.settings().provider.model_id],
                )?;
            }
            comms::post(c, run_id, PostSpec {
                room_id: job.room_id.clone(),
                author_id: "gateway".into(),
                text: format!(
                    "⚠ MODEL_UNAVAILABLE — {agent_name} could not get a model reply: {why}{} No response was invented. When the model is back, press Try again above the chat. You can also choose another model in Settings, or switch this agent to a Demo policy.",
                    if n > 0 { format!(" {n} other turn(s) waiting for the model were set aside.") } else { String::new() }
                ),
                visibility: Some(AudienceScope::OperatorOnly),
                system_origin: Some(OriginKind::System),
                chain_depth: 99,
                ..Default::default()
            })?;
            Ok(())
        })?;
        self.close_job(run_id, job, TurnOutcome::Failed, "FAILED", &format!("{}: {why}", scheduler::MODEL_UNAVAILABLE), before)?;
        Ok(JobReport { job_id: job.job_id.clone(), agent_id: job.agent_id.clone(), room_id: job.room_id.clone(), outcome: "FAILED".into(), model_id: None, accepted: vec![], detail: why.into() })
    }

    /// Claim and execute the next job. Returns None when idle, paused, or in playback.
    pub async fn process_next(&self, run_id: &str, on_draft: &mut (dyn FnMut(DraftUpdate) + Send)) -> Result<Option<JobReport>> {
        self.process(run_id, Lane::Any, on_draft).await
    }

    /// One of several model workers, numbered from 0. Workers beyond the setting stay idle.
    pub async fn process_model(&self, worker: u32, run_id: &str, on_draft: &mut (dyn FnMut(DraftUpdate) + Send)) -> Result<Option<JobReport>> {
        if worker >= self.settings().provider.parallel_replies.clamp(1, MAX_PARALLEL) {
            return Ok(None);
        }
        self.process(run_id, Lane::Model, on_draft).await
    }

    pub async fn process(&self, run_id: &str, lane: Lane, on_draft: &mut (dyn FnMut(DraftUpdate) + Send)) -> Result<Option<JobReport>> {
        self.tx(|c| spawn::enforce_limits(c, run_id).map(|_| ()))?;
        let mode: String = self.read(|c| Ok(c.query_row("SELECT mode FROM experiment_runs WHERE id=?1", [run_id], |r| r.get(0))?))?;
        if mode == "PLAYBACK" {
            return Ok(None);
        }
        // Read together with the claim, so a Cancel right after it isn't missed.
        let (job, epoch) = self.tx(|c| Ok((scheduler::claim(c, run_id, lane)?, self.cancel_epoch.load(Ordering::SeqCst))))?;
        let Some(job) = job else {
            return if lane == Lane::Scripted { Ok(None) } else { self.review_memory(run_id, now_ms(), epoch).await };
        };
        let done = self.run_claimed(run_id, &job, epoch, on_draft).await;
        if let Err(e) = &done {
            // Never leave a turn marked as running: it would hold up its agent, and its whole room in Story.
            let gone = self.read(|c| trash::is_deleted(c, run_id, &job.room_id)).unwrap_or(false);
            let (status, why) = if gone { ("CANCELLED", "ROOM_DELETED".into()) } else { ("FAILED", format!("INTERNAL_ERROR: {e}")) };
            let _ = self.tx(|c| scheduler::finish(c, run_id, &job.job_id, status, &why));
            on_draft(DraftUpdate { run_id: run_id.into(), job_id: job.job_id.clone(), agent_id: job.agent_id.clone(), agent_name: String::new(), room_id: job.room_id.clone(), text: String::new(), done: true, held: false, private_with: job.private_with.clone(), in_story: false });
            if gone {
                // The room was deleted at that very moment: nothing went wrong.
                self.forget_outdated(&job.job_id);
                return Ok(Some(JobReport { job_id: job.job_id.clone(), agent_id: job.agent_id.clone(), room_id: job.room_id.clone(), outcome: status.into(), model_id: None, accepted: vec![], detail: why }));
            }
        }
        done.map(Some)
    }

    async fn run_claimed(&self, run_id: &str, job: &Job, epoch: u64, on_draft: &mut (dyn FnMut(DraftUpdate) + Send)) -> Result<JobReport> {
        let agent = self.read(|c| auth::require_agent(c, run_id, &job.agent_id))?;
        if agent.status != AgentStatus::Active {
            let before = self.read(|c| events::current_seq(c, run_id))?;
            self.close_job(run_id, job, TurnOutcome::SuppressedByPolicy, "CANCELLED", "identity not active", before)?;
            return Ok(JobReport { job_id: job.job_id.clone(), agent_id: job.agent_id.clone(), room_id: job.room_id.clone(), outcome: "CANCELLED".into(), model_id: None, accepted: vec![], detail: "identity not active".into() });
        }
        if !agent.cognition.uses_model() {
            return self.execute_demo_job(run_id, job);
        }
        let done = if self.read(|c| crate::agent::is_researcher(c, run_id, &agent.id))? {
            self.run_lookup(run_id, job, &agent, epoch, on_draft).await
        } else {
            self.run_model_job(run_id, job, &agent, epoch, on_draft).await
        };
        match done {
            Err(CoreError::Cancelled) => self.close_cancelled(run_id, job, epoch),
            other => {
                self.forget_outdated(&job.job_id);
                other
            }
        }
    }

    fn close_cancelled(&self, run_id: &str, job: &Job, epoch: u64) -> Result<JobReport> {
        let outdated = self.forget_outdated(&job.job_id);
        let before = self.read(|c| events::current_seq(c, run_id))?;
        self.tx(|c| {
            c.execute("UPDATE provider_requests SET status='CANCELLED', wall_end_ms=?3 WHERE run_id=?1 AND job_id=?2 AND status='STARTED'", params![run_id, job.job_id, now_ms()])?;
            Ok(())
        })?;
        let report = |outcome: &str, detail: &str| JobReport { job_id: job.job_id.clone(), agent_id: job.agent_id.clone(), room_id: job.room_id.clone(), outcome: outcome.into(), model_id: None, accepted: vec![], detail: detail.into() };
        if outdated && !self.cancelled_since(epoch) {
            self.close_job(run_id, job, TurnOutcome::SuppressedByPolicy, "STALE", scheduler::OUTDATED, before)?;
            return Ok(report("OUTDATED", scheduler::OUTDATED));
        }
        if self.restarted_since(epoch) {
            let detail = "the model settings changed while this was being written; it will be written again";
            self.tx(|c| {
                scheduler::log_turn(c, run_id, &job.agent_id, Some(&job.room_id), Some(&job.trigger_event_id), TurnOutcome::Queued, detail)?;
                c.execute("UPDATE jobs SET status='QUEUED', started_wall_ms=NULL WHERE run_id=?1 AND job_id=?2", params![run_id, job.job_id])?;
                Ok(())
            })?;
            return Ok(report("REQUEUED", detail));
        }
        self.close_job(run_id, job, TurnOutcome::Failed, "CANCELLED", "generation cancelled by operator; nothing committed", before)?;
        Ok(report("CANCELLED", "cancelled"))
    }

    fn stopped(&self, t: Turn) -> bool {
        self.cancelled_since(t.epoch) || self.is_outdated(t.job_id)
    }

    /// Wait for something, unless the turn is stopped first.
    async fn unless_cancelled<T>(&self, turn: Turn<'_>, work: impl std::future::Future<Output = T>) -> Result<T> {
        let pressed = async {
            while !self.stopped(turn) {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        };
        tokio::select! {
            biased;
            _ = pressed => Err(CoreError::Cancelled),
            out = work => Ok(out),
        }
    }

    /// Ask once more after a reply that couldn't be used. None if the server didn't answer.
    #[allow(clippy::too_many_arguments)]
    async fn ask_again(&self, turn: Turn<'_>, target: &providers::Target, first: &openai_compat::GenRequest, limit: i64, res: &mut openai_compat::GenResult, problem: &str, plain_ok: bool, note: &mut Note<'_>) -> Result<Option<ParseOutcome>> {
        let mut again = first.clone();
        again.max_tokens = limit + target.reasoning_allowance;
        again.messages.push(ChatMsg { role: "assistant".into(), content: res.text.chars().take(2000).collect() });
        again.messages.push(ChatMsg { role: "user".into(), content: format!("That reply {problem}. Reply again with ONLY one JSON object of the required shape.") });
        self.sending(note, &again, format!("asked again, because the reply {}", problem.split(" (“").next().unwrap_or(problem)))?;
        let r2 = match self.unless_cancelled(turn, openai_compat::chat_once(&target.endpoint, &again)).await? {
            Ok(r) => r,
            Err(e) => {
                note.receipt.ended(format!("failed: {e}"));
                return Ok(None);
            }
        };
        note.receipt.ended("answered");
        res.usage.completion_tokens = Some(res.usage.completion_tokens.unwrap_or(0) + r2.usage.completion_tokens.unwrap_or_else(|| estimate_tokens(&r2.text)));
        res.text = format!("{}\n--- repair ---\n{}", res.text, r2.text);
        Ok(Some(actions::parse_model_output(&r2.text, plain_ok)))
    }

    /// Write down a request that is about to go out.
    fn sending(&self, note: &mut Note<'_>, gen: &openai_compat::GenRequest, why: impl Into<String>) -> Result<()> {
        let pictures: &[String] = if gen.pictures.is_empty() { &[] } else { note.pictures };
        let whole = json!([gen.model, gen.messages, pictures, gen.no_thinking, gen.max_tokens, gen.temperature]).to_string();
        note.receipt.sent.push(Sent { why: why.into(), at_ms: now_ms(), max_tokens: gen.max_tokens, fingerprint: sha256_hex(whole.as_bytes())[..16].to_string(), result: None });
        self.tx(|c| receipt::save(c, note.run_id, note.request_id, &note.receipt))
    }

    /// A short request on the side: about the chat, not a turn in it. Without hidden thinking, unless
    /// the server can't leave that out.
    async fn aside(&self, target: &providers::Target, messages: Vec<ChatMsg>, max_tokens: i64, temperature: f32, used: &mut Aside) -> Result<String> {
        let key = format!("{}{}", target.model_id, crate::NO_THINKING);
        let mut gen = openai_compat::GenRequest { model: target.model_id.clone(), messages, pictures: vec![], no_thinking: self.sight(&key) != Some(false), max_tokens, temperature };
        if !gen.no_thinking {
            gen.max_tokens += THINKING_ROOM;
        }
        let r = match openai_compat::chat_once(&target.endpoint, &gen).await {
            Err(e) if gen.no_thinking && openai_compat::is_refusal(&e) && mentions_thinking(&e) => {
                gen.no_thinking = false;
                gen.max_tokens += THINKING_ROOM;
                let r = openai_compat::chat_once(&target.endpoint, &gen).await?;
                self.note_sight(key, false);
                r
            }
            other => other?,
        };
        used.calls += 1;
        used.model = r.model.or(used.model.take());
        used.prompt += r.usage.prompt_tokens.unwrap_or(0);
        used.output += r.usage.completion_tokens.unwrap_or_else(|| estimate_tokens(&r.text));
        Ok(r.text)
    }

    /// Facts in the person's message on which the model, asked without seeing it, says something else.
    /// Checked once per message and model. If the server fails here, the turn itself will find out.
    async fn check_facts(&self, turn: Turn<'_>, run_id: &str, job: &Job, target: &providers::Target) -> Result<Vec<Doubt>> {
        let Some(id) = &job.trigger_message_id else { return Ok(vec![]) };
        let text = self.read(|c| {
            let on = memory::applies(c, run_id, room::room_kind(c, run_id, &job.room_id)?)? && room::room_settings(c, run_id, &job.room_id)?.fact_check;
            let m = comms::get_message(c, run_id, id)?.record;
            Ok((on && m.author_kind == OriginKind::Human && factcheck::LENGTH.contains(&m.text.chars().count())).then_some(m.text))
        })?;
        let Some(text) = text else { return Ok(vec![]) };
        let key = format!("{}/{run_id}/{id}", target.model_id);
        let mut checked = self.unless_cancelled(turn, self.checked.lock()).await?;
        if let Some((_, known)) = checked.iter().find(|c| c.0 == key) {
            return Ok(known.clone());
        }
        let mut used = Aside::default();
        let found = self.unless_cancelled(turn, async {
            let _turn_at_the_model = self.model_gate.read().await;
            let mut out = vec![];
            for (question, said) in factcheck::claims(&self.aside(target, factcheck::claims_prompt(&text), 400, 0.1, &mut used).await?, &text) {
                let a = self.aside(target, factcheck::question_prompt(&question), 40, 0.1, &mut used).await?;
                let b = self.aside(target, factcheck::question_prompt(&question), 40, 0.9, &mut used).await?;
                if factcheck::unsure(&a) || factcheck::unsure(&b) {
                    continue;
                }
                let differ = match factcheck::differ(&said, &a, &b) {
                    Some(d) => d,
                    None => {
                        let mut no = 0;
                        for (x, y) in [(&said, &a), (&said, &b)] {
                            no += self.aside(target, factcheck::compare_prompt(&question, x, y), 5, 0.1, &mut used).await?.trim().to_lowercase().starts_with("no") as usize;
                        }
                        no == 2 && !self.aside(target, factcheck::compare_prompt(&question, &a, &b), 5, 0.1, &mut used).await?.trim().to_lowercase().starts_with("no")
                    }
                };
                if differ {
                    out.push(Doubt { question, said, known: a.trim().chars().take(200).collect() });
                }
            }
            Result::Ok(out)
        }).await;
        self.tx(|c| scheduler::charge_aside(c, run_id, &job.agent_id, used.calls, used.prompt, used.output))?;
        match found? {
            Ok(d) => {
                checked.push((key, d.clone()));
                let old = checked.len().saturating_sub(50);
                checked.drain(..old);
                Ok(d)
            }
            Err(_) => Ok(vec![]),
        }
    }

    /// When nobody needs the model: let it pick what one agent should remember of the last messages.
    /// Stops as soon as someone does. Returns a report if there was something to do.
    pub async fn review_memory(&self, run_id: &str, now: i64, epoch: u64) -> Result<Option<JobReport>> {
        let s = self.settings();
        if s.provider.provider_kind == ProviderKind::Demo {
            return Ok(None);
        }
        let Ok(_only_one) = self.reviewing.try_lock() else { return Ok(None) };
        let Some(review) = self.read(|c| memory::due(c, run_id, now))? else { return Ok(None) };
        self.review(run_id, &review, now, epoch).await
    }

    pub async fn review(&self, run_id: &str, review: &memory::Review, now: i64, epoch: u64) -> Result<Option<JobReport>> {
        let agent = self.read(|c| auth::require_agent(c, run_id, &review.agent_id))?;
        let Ok((target, own)) = self.target_for(run_id, &agent).await? else { return Ok(None) };
        let messages = self.read(|c| Ok(review.prompt(c, run_id)))?;
        let mut used = Aside::default();
        let work = async {
            let _turn_at_the_model = self.model_gate.read().await;
            // Another model must not answer in its place, see `run_model_job`.
            if own && !openai_compat::list_models(&target.endpoint).await?.iter().any(|m| m.id == target.model_id) {
                return Err(CoreError::Provider("its own model isn't loaded".into()));
            }
            self.aside(&target, messages, 600, 0.2, &mut used).await
        };
        let needed = async {
            loop {
                let waiting: i64 = self.read(|c| Ok(c.query_row("SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status='QUEUED'", [run_id], |r| r.get(0))?)).unwrap_or(0);
                if waiting > 0 || self.cancelled_since(epoch) {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        };
        let answer = tokio::select! {
            biased;
            _ = needed => return Ok(None),
            r = work => r,
        };
        let mut why = None;
        let notes = self.tx(|c| {
            scheduler::charge_aside(c, run_id, &agent.id, used.calls, used.prompt, used.output)?;
            // The room may be gone, or its switch off, by now.
            if trash::is_deleted(c, run_id, &review.room_id)? || !room::room_settings(c, run_id, &review.room_id)?.memory_card {
                return Ok(None);
            }
            let ask = room::room_settings(c, run_id, &review.room_id)?.memory_ask;
            match answer.map(|text| review.store(c, run_id, &text, ask)) {
                Ok(Ok(notes)) => Ok(Some(notes)),
                Ok(Err(CoreError::Provider(e))) => {
                    why = Some(e);
                    review.failed(c, run_id, now, true).map(|_| None)
                }
                Ok(Err(e)) => Err(e),
                Err(e) => {
                    why = Some(e.to_string());
                    review.failed(c, run_id, now, false).map(|_| None)
                }
            }
        })?;
        if let Some(why) = why {
            crate::redact::log_line(&self.paths.logs, &self.secret_values(), &format!("notes for {}: {why}", agent.id));
        }
        Ok(notes.map(|n| JobReport { job_id: String::new(), agent_id: agent.id, room_id: review.room_id.clone(), outcome: "REMEMBERED".into(), model_id: Some(target.model_id), accepted: vec![], detail: format!("{} note(s)", n.len()) }))
    }

    /// Bring every notebook in a room up to date now, however little there is to read.
    pub async fn review_now(&self, run_id: &str, room_id: &str) -> Result<usize> {
        let agents = self.read(|c| Ok(room::members(c, run_id, room_id)?.into_iter().filter(|m| m.agent_id != crate::HUMAN_ID).map(|m| m.agent_id).collect::<Vec<_>>()))?;
        let epoch = self.cancel_epoch.load(Ordering::SeqCst);
        let mut done = 0;
        for a in agents {
            loop {
                let r = self.read(|c| memory::unread(c, run_id, &a, room_id, false))?;
                if r.lines.is_empty() || self.review(run_id, &r, now_ms(), epoch).await?.is_none() {
                    break;
                }
                done += 1;
            }
        }
        Ok(done)
    }

    /// The model an agent uses, and whether it is its own instead of the one from Settings. Or why it has none.
    async fn target_for(&self, run_id: &str, agent: &auth::AgentRow) -> Result<std::result::Result<(providers::Target, bool), String>> {
        let s = self.settings();
        let own = self.read(|c| crate::agent::get_profile(c, run_id, &agent.id))?.model_id;
        let managed = {
            let mut g = self.managed.lock().await;
            g.as_mut().and_then(|m| m.is_running().then(|| (m.base_url(), m.api_key.clone())))
        };
        let key = if s.provider.provider_kind == ProviderKind::ManagedLocal { managed.as_ref().map(|m| m.1.clone()) } else { self.secret("provider") };
        Ok(match providers::resolve(&agent.model_route, own.as_deref(), &s.provider, key, managed.map(|m| m.0)) {
            Ok(t) => Ok((t, own.is_some())),
            Err(CoreError::Rejected { message, .. }) => Err(message),
            Err(e) => Err(e.to_string()),
        })
    }

    async fn run_model_job(&self, run_id: &str, job: &Job, agent: &auth::AgentRow, epoch: u64, on_draft: &mut (dyn FnMut(DraftUpdate) + Send)) -> Result<JobReport> {
        let turn = Turn { epoch, job_id: &job.job_id };
        let cancelled = || self.stopped(turn);
        let s = self.settings();
        let (mut target, own) = match self.target_for(run_id, agent).await? {
            Ok(t) => t,
            Err(why) => return self.fail_model_job(run_id, job, &agent.display_name, &why, Others::Keep),
        };
        // Asked for a model it doesn't have, LM Studio lets another one answer. An agent that has its
        // own model must never speak through someone else's.
        let offered = match own {
            true => self.unless_cancelled(turn, openai_compat::list_models(&target.endpoint)).await?.ok().map(|v| v.into_iter().map(|m| m.id).collect::<Vec<_>>()),
            false => None,
        };
        if let Some(have) = offered.as_ref().filter(|have| !have.contains(&target.model_id)) {
            let have = if have.is_empty() { "no model".into() } else { have.join(", ") };
            let msg = format!("its own model, “{}”, isn't loaded. The server has {have}. Load it there, or give the agent another model.", target.model_id);
            return self.fail_model_job(run_id, job, &agent.display_name, &msg, Others::Keep);
        }
        let doubts = self.check_facts(turn, run_id, job, &target).await?;
        let plain_ok = self.read(|c| room::room_settings(c, run_id, &job.room_id))?.plain_text_as_speak;
        let first = self.read(|c| context::build(c, run_id, &agent.id, &job.room_id, Some(job)))?;
        let mut wanted = first.pictures;
        let file_chars = if first.files.is_empty() { context::FILE_CHARS } else { self.unless_cancelled(turn, self.file_space(run_id, job, &target)).await?? };
        let mut sees = false;
        let mut tries = 0;
        // Wait for the model, then look again: the chat may have moved on meanwhile. If that changed
        // which pictures belong to this turn, prepare them and queue again.
        let (mut prompt, picture_ids, pictures, turn_at_the_model) = loop {
            tries += 1;
            sees = sees || (!wanted.is_empty() && self.unless_cancelled(turn, self.can_see(s.provider.pictures, &target)).await?);
            let mut ready = if sees && !wanted.is_empty() { self.unless_cancelled(turn, self.load_pictures(run_id, &target.model_id, &wanted)).await?? } else { vec![] };
            let place = if ready.is_empty() {
                (Some(self.unless_cancelled(turn, self.model_gate.read()).await?), None)
            } else {
                (None, Some(self.unless_cancelled(turn, self.model_gate.write()).await?))
            };
            // In one read, so no permission can change between choosing the pictures and writing the text.
            let prompt = self.read(|c| {
                let p = context::build_turn(c, run_id, &agent.id, &job.room_id, job, None, file_chars, &doubts, Some(&target.model_id))?;
                ready.retain(|(id, _)| p.pictures.contains(id));
                if !sees || p.pictures.is_empty() {
                    return Ok(p);
                }
                let ids: Vec<String> = ready.iter().map(|(id, _)| id.clone()).collect();
                context::build_turn(c, run_id, &agent.id, &job.room_id, job, Some(&ids), file_chars, &doubts, Some(&target.model_id))
            })?;
            if prompt.pictures != wanted && (sees || wanted.is_empty()) && tries < 4 {
                wanted = prompt.pictures;
                continue;
            }
            let ids: Vec<String> = ready.iter().map(|(id, _)| id.clone()).collect();
            let pictures: Vec<_> = ready.into_iter().enumerate().map(|(i, (_, data_url))| openai_compat::Picture { label: format!("Picture {}:", i + 1), data_url }).collect();
            break (prompt, ids, pictures, place);
        };
        let mut picture_status = match (prompt.pictures.is_empty(), sees, pictures.is_empty()) {
            (true, ..) => "NONE",
            (_, false, _) => "MODEL_CANNOT_SEE",
            (_, _, true) => "UNREADABLE",
            _ => "SENT",
        };
        // Who really gets the reply, which for a worker is its parent whoever wrote to it.
        let private_with = prompt.audience.strip_prefix("PRIVATE:").map(String::from);
        let preq_id = new_id("preq");
        let started = now_ms();
        let enqueued_at = job.enqueued_wall_ms.max(0);
        let host = url::Url::parse(&target.endpoint.base_url).ok().and_then(|u| u.host_str().map(|h| format!("{h}:{}", u.port_or_known_default().unwrap_or(0))));
        let thinking = self.read(|c| crate::agent::get_profile(c, run_id, &agent.id))?.thinking.unwrap_or(s.provider.thinking);
        let no_thinking_key = format!("{}{}", target.model_id, crate::NO_THINKING);
        let no_thinking = thinking == ThinkingMode::Off && self.sight(&no_thinking_key) != Some(false);
        // This model has been seen to think before it answers.
        let thinks_key = format!("{}{}", target.model_id, crate::THINKS);
        if !no_thinking && self.sight(&thinks_key) == Some(true) {
            target.reasoning_allowance = target.reasoning_allowance.max(THINKING_ROOM);
        }
        let max_tokens = job.token_ceiling + target.reasoning_allowance;
        let mut sampling = json!({"thinking": if no_thinking { ThinkingMode::Off } else { ThinkingMode::On }, "thinking_setting": thinking, "temperature": target.temperature, "max_tokens": max_tokens, "visible_ceiling": job.token_ceiling, "reasoning_allowance": target.reasoning_allowance});
        self.tx(|c| {
            c.execute(
                "INSERT INTO provider_requests(run_id, id, job_id, agent_id, provider_kind, endpoint_host, requested_model, prompt_hash, context_refs_json, sampling_json, prompt_tokens_est, wall_start_ms, queue_wait_ms, status)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,'STARTED')",
                params![run_id, preq_id, job.job_id, agent.id, target.kind.as_str(), host, target.model_id, prompt.template_hash, serde_json::to_string(&prompt.resource_refs)?, sampling.to_string(), prompt.token_estimate, started, started - enqueued_at],
            )?;
            Ok(())
        })?;
        let mut gen = openai_compat::GenRequest { model: target.model_id.clone(), messages: prompt.messages.clone(), pictures, no_thinking, max_tokens, temperature: target.temperature };
        let held = private_with.is_none() && self.read(|c| rounds::open_since(c, run_id, &job.room_id))?.is_some();
        let in_story = self.read(|c| room::room_kind(c, run_id, &job.room_id))? == RoomKind::Story;
        let base = DraftUpdate { run_id: run_id.into(), job_id: job.job_id.clone(), agent_id: agent.id.clone(), agent_name: agent.display_name.clone(), room_id: job.room_id.clone(), text: String::new(), done: false, held, private_with, in_story };
        let mut note = Note { run_id, request_id: &preq_id, pictures: &picture_ids, receipt: Receipt::new(&prompt) };
        note.receipt.pictures = self.read(|c| {
            prompt.pictures.iter().map(|id| {
                let name = c.query_row("SELECT original_name FROM attachments WHERE run_id=?1 AND id=?2", params![run_id, id], |r| r.get(0))?;
                let status = if picture_ids.contains(id) { "SENT" } else if sees { "UNREADABLE" } else { "CANNOT_SEE" };
                Ok(SawPicture { id: id.clone(), name, status: status.into() })
            }).collect::<Result<_>>()
        })?;
        let mut why = "first try";
        let mut refused: Option<String> = None;
        let mut thinking_refused: Option<String> = None;
        let mut spent = 0;
        let res = loop {
            self.sending(&mut note, &gen, why)?;
            let mut acc = String::new();
            let mut cb = |d: &str| {
                acc.push_str(d);
                on_draft(DraftUpdate { text: if held { String::new() } else { acc.clone() }, ..base.clone() });
            };
            // Dropping the request closes the connection, so Cancel also works before the first word arrives.
            match self.unless_cancelled(turn, openai_compat::chat_stream(&target.endpoint, &gen, &cancelled, &mut cb)).await.and_then(|r| r) {
                // It used up all its room thinking and never got to the answer. Give it more, now and from now on.
                Ok(r) if ran_out(&r) && target.reasoning_allowance < THINKING_ROOM => {
                    spent += r.usage.completion_tokens.unwrap_or(gen.max_tokens);
                    self.note_sight(thinks_key.clone(), true);
                    target.reasoning_allowance = THINKING_ROOM;
                    gen.max_tokens = job.token_ceiling + THINKING_ROOM;
                    sampling["max_tokens"] = json!(gen.max_tokens);
                    sampling["reasoning_allowance"] = json!(THINKING_ROOM);
                    note.receipt.ended("used up its limit thinking, without an answer");
                    why = "again, with more room to think";
                }
                // Not every server knows how to skip thinking.
                Err(e) if gen.no_thinking && openai_compat::is_refusal(&e) && (gen.pictures.is_empty() || mentions_thinking(&e)) => {
                    thinking_refused = Some(e.to_string());
                    note.receipt.ended(format!("refused: {e}"));
                    why = "again, without asking it to skip thinking";
                    gen.no_thinking = false;
                }
                // The server may dislike only the picture. Ask once more without it, telling the agent
                // it can't see, instead of failing the turn and everyone queued behind it.
                Err(e) if !gen.pictures.is_empty() && openai_compat::is_refusal(&e) => {
                    refused = Some(e.to_string());
                    note.receipt.ended(format!("refused: {e}"));
                    why = "again, without the pictures";
                    gen.pictures.clear();
                    prompt = self.read(|c| context::build_turn(c, run_id, &agent.id, &job.room_id, job, None, file_chars, &doubts, Some(&target.model_id)))?;
                    gen.messages = prompt.messages.clone();
                    note.receipt.saw = prompt.saw.clone();
                    note.receipt.pictures.iter_mut().filter(|p| p.status == "SENT").for_each(|p| p.status = "REFUSED".into());
                }
                other => break other,
            }
        };
        on_draft(DraftUpdate { done: true, ..base.clone() });
        let res = res.and_then(|r| match (&r.model, &offered) {
            (Some(m), Some(have)) if *m != target.model_id && have.contains(m) => Err(CoreError::Provider(format!("the server let “{m}” answer instead of this agent's own model, “{}”", target.model_id))),
            _ => Ok(r),
        });
        let mut res = match res {
            Ok(r) => r,
            Err(CoreError::Cancelled) => return Err(CoreError::Cancelled),
            Err(e) => {
                note.receipt.ended(format!("failed: {e}"));
                self.tx(|c| {
                    receipt::save(c, run_id, &preq_id, &note.receipt)?;
                    c.execute("UPDATE provider_requests SET status='FAILED', error=?3, wall_end_ms=?4 WHERE run_id=?1 AND id=?2", params![run_id, preq_id, e.to_string(), now_ms()])?;
                    Ok(())
                })?;
                // One bad reply shouldn't cost the others their turn, unless the next one failed as well.
                let others = match self.note_answer(&target.model_id, true) {
                    _ if openai_compat::is_down(&e) => Others::SetAside,
                    true => Others::SetAsideFor(&target.model_id),
                    false => Others::Keep,
                };
                return self.fail_model_job(run_id, job, &agent.display_name, &e.to_string(), others);
            }
        };
        if res.cancelled {
            return Err(CoreError::Cancelled);
        }
        note.receipt.ended(if ran_out(&res) { "used up its limit thinking, without an answer" } else { "answered" });
        self.note_answer(&target.model_id, false);
        if spent > 0 {
            res.usage.completion_tokens = Some(spent + res.usage.completion_tokens.unwrap_or_else(|| estimate_tokens(&res.text)));
        }
        for id in &picture_ids {
            let key = format!("{}/{id}", target.model_id);
            // A picture this model accepted before isn't the one it objects to now.
            if refused.is_none() || self.sight(&key) != Some(true) {
                self.note_sight(key, refused.is_none());
            }
        }
        if let Some(why) = &thinking_refused {
            self.note_sight(no_thinking_key, false);
            sampling["thinking"] = json!(ThinkingMode::On);
            self.tx(|c| {
                comms::post(c, run_id, PostSpec {
                    room_id: job.room_id.clone(),
                    author_id: "gateway".into(),
                    text: format!("⚠ {}: this model server can't turn thinking off, so the reply was made the normal way. {why}", agent.display_name),
                    visibility: Some(AudienceScope::OperatorOnly),
                    system_origin: Some(OriginKind::System),
                    chain_depth: 99,
                    ..Default::default()
                })?;
                Ok(())
            })?;
        }
        if let Some(why) = &refused {
            picture_status = "REFUSED";
            self.tx(|c| {
                comms::post(c, run_id, PostSpec {
                    room_id: job.room_id.clone(),
                    author_id: "gateway".into(),
                    text: format!("⚠ {}: the model server refused the request with pictures, so this reply was written without seeing them. {why}", agent.display_name),
                    visibility: Some(AudienceScope::OperatorOnly),
                    system_origin: Some(OriginKind::System),
                    chain_depth: 99,
                    ..Default::default()
                })?;
                Ok(())
            })?;
        }
        let reasoning_exhausted = ran_out(&res);
        if reasoning_exhausted {
            let why = format!(
                "the model used its whole output budget ({} tokens{}) without a visible reply. It spent all of it on hidden thinking. Raise the Reasoning allowance in Settings, or turn Thinking off below the chat.",
                res.usage.completion_tokens.map(|c| c.to_string()).unwrap_or_else(|| "?".into()),
                res.usage.reasoning_tokens.map(|r| format!(", {r} hidden reasoning")).unwrap_or_default()
            );
            self.tx(|c| {
                comms::post(c, run_id, PostSpec {
                    room_id: job.room_id.clone(),
                    author_id: "gateway".into(),
                    text: format!("⚠ {}: {why} Recorded as NO_OP; nothing was invented.", agent.display_name),
                    visibility: Some(AudienceScope::OperatorOnly),
                    system_origin: Some(OriginKind::System),
                    chain_depth: 99,
                    ..Default::default()
                })?;
                c.execute("UPDATE provider_requests SET error='REASONING_EXHAUSTED_BUDGET' WHERE run_id=?1 AND id=?2", params![run_id, preq_id])?;
                Ok(())
            })?;
        }
        let mut parsed = actions::parse_model_output(&res.text, plain_ok);
        let questions = job.questions();
        // Silence is a fine choice for an agent, but it doesn't answer someone who asked it directly.
        let owes_answer = !questions.is_empty() && self.read(|c| room::room_kind(c, run_id, &job.room_id))? != RoomKind::Story;
        let silent = |p: &ParseOutcome| match p {
            ParseOutcome::Action(a) => matches!(a.action, ActionKind::NoOp | ActionKind::Wait),
            ParseOutcome::Empty => true,
            _ => false,
        };
        // Exactly one bounded repair request (§13.5).
        let problem = match &parsed {
            ParseOutcome::Invalid(why) => Some(format!("was not a valid RoomLab action ({why})")),
            p if owes_answer && silent(p) && !reasoning_exhausted => Some("said nothing, but a person asked you this directly. Answer in words with SPEAK, or use SPEAK to say in one sentence why you won't".into()),
            _ => None,
        };
        let mut repaired = false;
        if let Some(problem) = problem {
            repaired = true;
            if let Some(p) = self.ask_again(turn, &target, &gen, job.token_ceiling.min(300), &mut res, &problem, plain_ok, &mut note).await? {
                parsed = p;
            }
        }
        let heard_by = job.private_with.clone().map_or(Audience::Room, Audience::Private);
        let own_search = self.read(|c| context::own_search(c, run_id, &agent.id, &job.room_id, &heard_by))?;
        // "Let me ask Scout" asks nobody. Once more, so that it does or leaves it out.
        if let Some(said) = spoken(&parsed).filter(|_| !repaired).map(String::from) {
            let scout = match self.read(|c| context::lookups(c, run_id, &agent.id, &job.room_id, &heard_by))? {
                context::Lookups::Ask(name) => Some(name),
                _ => None,
            };
            let nudge = match scout.filter(|n| scout::with_call(&said, n).is_none() && scout::only_announced(&said, n)) {
                Some(name) => Some(format!("talks about {name} looking something up, but that alone doesn't ask {name}. If you want it looked up, do it now: {}, and put what you want to say besides in \"message_text\". Otherwise say it again without that", context::HOW_TO_LOOK_UP)),
                // The same goes for "let me look that up", and for a report of a search nobody made.
                None if own_search == context::OwnSearch::Yes && scout::only_says_it_searches(&said) => Some(format!("talks as if something were being looked up, but nothing was. If you want to know, do it now: {}, and put what you want to say besides in \"message_text\". Otherwise say it again without that, and without numbers of sources", context::HOW_TO_SEARCH)),
                None => None,
            };
            if let Some(problem) = nudge {
                repaired = true;
                let before = res.text.clone();
                match self.ask_again(turn, &target, &gen, job.token_ceiling, &mut res, &problem, plain_ok, &mut note).await? {
                    Some(p) if matches!(&p, ParseOutcome::Action(a) if matches!(a.action, ActionKind::LookUp | ActionKind::SearchWeb)) || spoken(&p).is_some() => parsed = p,
                    _ => res.text = before,
                }
            }
        }
        // An agent that takes over another's words adds nothing and looks like agreement. One rewrite;
        // whatever comes of it is written down.
        let check = self.read(|c| Ok(room::room_kind(c, run_id, &job.room_id)? == RoomKind::Commons && room::room_settings(c, run_id, &job.room_id)?.copy_check))?;
        if let Some(text) = spoken(&parsed).filter(|_| check) {
            let (theirs, given) = self.read(|c| receipt::echo_sources(c, run_id, &agent.id, &prompt.saw))?;
            let texts: Vec<String> = theirs.iter().map(|m| m.record.text.clone()).collect();
            if let Some(copy) = copycheck::find(text, &texts, &given) {
                let from = &theirs[copy.source];
                let mut outcome = "KEPT";
                if !repaired {
                    repaired = true;
                    let problem = format!(
                        "repeats {} words in a row from {} (“{}…”). Say something of your own, in your own words. If you were asked to quote it, put it in quotation marks and say whose words they are. If you have nothing to add, choose NO_OP",
                        copy.words, from.author_name, copy.start
                    );
                    if let Some(p) = self.ask_again(turn, &target, &gen, job.token_ceiling, &mut res, &problem, plain_ok, &mut note).await? {
                        outcome = match spoken(&p) {
                            Some(t) if copycheck::find(t, &texts, &given).is_some() => "STILL_COPIED",
                            Some(_) => "REWRITTEN",
                            None if !owes_answer && matches!(&p, ParseOutcome::Action(_)) && silent(&p) => "SILENT",
                            None => "KEPT",
                        };
                        if outcome != "KEPT" {
                            parsed = p;
                        }
                    }
                }
                note.receipt.copied = Some(CopiedFrom { message_id: from.record.message_id.clone(), author_id: from.record.author_id.clone(), words: copy.words as i64, outcome: outcome.into() });
            }
        }
        let resolved_model = res.model.clone().unwrap_or_else(|| target.model_id.clone());
        let mut ctx = ActionContext { room_id: job.room_id.clone(), chain_depth: job.chain_depth, is_demo: false, model_id: Some(resolved_model.clone()), trigger_event_id: Some(job.trigger_event_id.clone()), private_with: job.private_with.clone(), questions, cancel_epoch: Some(epoch), job_id: Some(job.job_id.clone()), ..Default::default() };
        let before = self.read(|c| events::current_seq(c, run_id))?;
        // It can't have asked Scout where there is none, so it means to search itself.
        let no_scout = own_search == context::OwnSearch::Yes && !matches!(self.read(|c| context::lookups(c, run_id, &agent.id, &job.room_id, &heard_by))?, context::Lookups::Ask(_));
        let searches = |p: &mut ParseOutcome| match p {
            ParseOutcome::Action(a) => {
                if no_scout && a.action == ActionKind::LookUp {
                    a.action = ActionKind::SearchWeb;
                }
                (a.action == ActionKind::SearchWeb).then(|| a.clone())
            }
            _ => None,
        };
        let mut show = |text: String| on_draft(DraftUpdate { text: if held { String::new() } else { text }, ..base.clone() });
        let mut aside = Aside::default();
        // Searching takes its own turns at the model, so this one ends before that.
        let mut place = Some(turn_at_the_model);
        let execute = |parsed: ParseOutcome, raw: &str, ctx: &ActionContext| -> Result<(Option<ActionResult>, &'static str)> { Ok(match parsed {
            ParseOutcome::Action(a) => (Some(self.submit_action(run_id, &actions::to_request(run_id, &agent.id, prompt.built_seq, a), ctx)?), "ACTION"),
            ParseOutcome::PlainSpeech(t) => {
                let mut r = actions::new_request(run_id, &agent.id, prompt.built_seq, ActionKind::Speak);
                r.message_text = Some(t);
                (Some(self.submit_action(run_id, &r, ctx)?), "PLAIN_SPEECH")
            }
            ParseOutcome::Empty => (None, "EMPTY_NOOP"),
            ParseOutcome::Invalid(why) => {
                // Fail closed: journal INVALID_SCHEMA, execute nothing (NO_OP).
                let mut r = actions::new_request(run_id, &agent.id, prompt.built_seq, ActionKind::NoOp);
                r.args.insert("raw_excerpt".into(), json!(raw.chars().take(300).collect::<String>()));
                let rr = self.tx(|c| actions::record_rejection(c, run_id, &r, ctx, ReasonCode::InvalidSchema, &format!("unparseable model output after repair: {why}")))?;
                (Some(rr), "INVALID_NOOP")
            }
        }) };
        let mut said_nothing = silent(&parsed);
        let used_tool = matches!(&parsed, ParseOutcome::Action(a) if a.action == ActionKind::Tool);
        if let Some(asked) = searches(&mut parsed) {
            if let Some(f) = self.search_for(turn, run_id, job, agent, &target, &asked, &mut note, &mut aside, &mut place, &mut show).await? {
                (ctx.found, ctx.sources) = (Some(f.text), f.sources);
            }
        }
        let (mut result, mut parse_status) = execute(parsed, &res.text, &ctx)?;
        // A well-formed action can still be unusable, e.g. a sum the calculator can't read, or looking up
        // a file that is already in the prompt. Say why and let the agent try once more, or the question
        // would go unanswered.
        // In a story every turn counts, so what the world doesn't allow gets a second try as well.
        let story = self.read(|c| room::room_kind(c, run_id, &job.room_id))? == RoomKind::Story;
        let unusable = result.as_ref().filter(|r| !r.accepted && (r.reason_code == ReasonCode::InvalidSchema || story && matches!(r.reason_code, ReasonCode::TargetUnknown | ReasonCode::WorldRuleDenied) || r.reason_code == ReasonCode::TargetUnknown && (owes_answer || used_tool))).map(|r| r.detail.clone().unwrap_or_default());
        if let Some(why) = unusable.filter(|_| !repaired && place.is_some()) {
            repaired = true;
            let how = if story { "choose something your character can do where it is now, with other words" } else { "use what you were given above, work it out yourself and answer in words with SPEAK" };
            if let Some(mut p) = self.ask_again(turn, &target, &gen, job.token_ceiling.min(300), &mut res, &format!("could not be carried out ({why}). Don't try the same action again: {how}"), plain_ok, &mut note).await? {
                said_nothing = silent(&p);
                if let Some(asked) = searches(&mut p) {
                    if let Some(f) = self.search_for(turn, run_id, job, agent, &target, &asked, &mut note, &mut aside, &mut place, &mut show).await? {
                        (ctx.found, ctx.sources) = (Some(f.text), f.sources);
                    }
                }
                (result, parse_status) = execute(p, &res.text, &ctx)?;
            }
        }
        if ctx.found.is_some() {
            on_draft(DraftUpdate { done: true, ..base.clone() });
        }
        let prompt_tokens = res.usage.prompt_tokens.unwrap_or(prompt.token_estimate);
        let out_tokens = res.usage.completion_tokens.unwrap_or_else(|| estimate_tokens(&res.text));
        let usage_measured = res.usage.completion_tokens.is_some();
        self.tx(|c| {
            scheduler::charge(c, run_id, &agent.id, prompt_tokens, out_tokens, false)?;
            if aside.calls > 0 {
                scheduler::charge_aside(c, run_id, &agent.id, aside.calls, aside.prompt, aside.output)?;
            }
            receipt::save(c, run_id, &preq_id, &note.receipt)?;
            let committed = result.as_ref().and_then(|r| r.result_event_ids.first().cloned());
            c.execute(
                "UPDATE provider_requests SET resolved_model=?3, usage_json=?4, wall_end_ms=?5, first_token_ms=?6, status=?7, committed_event_id=?8, repair_attempted=?9, sampling_json=?10 WHERE run_id=?1 AND id=?2",
                params![run_id, preq_id, resolved_model, json!({"prompt_tokens": res.usage.prompt_tokens, "completion_tokens": res.usage.completion_tokens, "reasoning_tokens": res.usage.reasoning_tokens, "finish_reason": res.finish_reason, "estimated": !usage_measured}).to_string(), now_ms(), res.first_token_ms, parse_status, committed, repaired as i64, sampling.to_string()],
            )?;
            events::append(c, run_id, NewEvent::new(EventType::InferenceCompleted, OriginKind::System, "gateway", AudienceScope::OperatorOnly, json!({
                "provider_request_id": preq_id, "agent_id": agent.id, "provider_kind": target.kind, "endpoint_host": host,
                "requested_model": target.model_id, "resolved_model": resolved_model, "prompt_template_hash": prompt.template_hash,
                "room_rule_revision": prompt.rule_revision, "context_refs": prompt.resource_refs, "sampling": sampling, "pictures": {"status": picture_status, "sent": if refused.is_none() { picture_ids.len() } else { 0 }, "attachment_ids": picture_ids},
                "context_token_estimate": prompt.token_estimate, "usage": {"prompt_tokens": res.usage.prompt_tokens, "completion_tokens": res.usage.completion_tokens, "reasoning_tokens": res.usage.reasoning_tokens},
                "looked_up": note.receipt.looked_up, "first_token_ms": res.first_token_ms, "total_ms": res.total_ms, "finish_reason": res.finish_reason, "parse": parse_status, "repair_attempted": repaired,
                "accepted": result.as_ref().map(|r| r.accepted)
            })).room(&job.room_id))?;
            Ok(())
        })?;
        let accepted = result.as_ref().map(|r| vec![r.accepted]).unwrap_or_default();
        let rejected = result.as_ref().filter(|r| !r.accepted);
        // Written under a permission that has since been taken back. Throw the text away and take the
        // turn again from what may be used now, so the question isn't lost.
        if rejected.is_some_and(|r| r.reason_code == ReasonCode::StaleState) && self.read(|c| actions::outdated(c, run_id, &job.room_id, prompt.built_seq))? {
            let detail = "a privacy permission changed while this was being written; it will be written again";
            self.tx(|c| {
                scheduler::log_turn(c, run_id, &agent.id, Some(&job.room_id), Some(&job.trigger_event_id), TurnOutcome::Queued, detail)?;
                c.execute("UPDATE jobs SET status='QUEUED', started_wall_ms=NULL WHERE run_id=?1 AND job_id=?2", params![run_id, job.job_id])?;
                Ok(())
            })?;
            return Ok(JobReport { job_id: job.job_id.clone(), agent_id: agent.id.clone(), room_id: job.room_id.clone(), outcome: "REQUEUED".into(), model_id: Some(resolved_model), accepted, detail: detail.into() });
        }
        if let Some(h) = &prompt.saw.reminded {
            self.tx(|c| memory::raised(c, run_id, h))?;
        }
        // The turn is over, but the question isn't settled. Say so instead of marking it done.
        if owes_answer && (said_nothing || rejected.is_some()) {
            let why = rejected.and_then(|r| r.detail.clone()).unwrap_or_else(|| if reasoning_exhausted { "it ran out of room while thinking".into() } else { "it chose to say nothing".into() });
            self.tx(|c| {
                comms::post(c, run_id, PostSpec {
                    room_id: job.room_id.clone(),
                    author_id: "gateway".into(),
                    text: format!("⚠ {} didn't answer you: {why}. Ask again if you still need an answer.", agent.display_name),
                    visibility: Some(AudienceScope::OperatorOnly),
                    system_origin: Some(OriginKind::System),
                    chain_depth: 99,
                    ..Default::default()
                })?;
                Ok(())
            })?;
            let detail = format!("NO_ANSWER: {why}");
            self.close_job(run_id, job, TurnOutcome::ExplicitNoop, "FAILED", &detail, before)?;
            return Ok(JobReport { job_id: job.job_id.clone(), agent_id: agent.id.clone(), room_id: job.room_id.clone(), outcome: "NO_ANSWER".into(), model_id: Some(resolved_model), accepted, detail });
        }
        let detail = format!("{parse_status}; {}", result.as_ref().and_then(|r| r.detail.clone()).unwrap_or_default());
        let outcome = if parse_status == "EMPTY_NOOP" || parse_status == "INVALID_NOOP" { TurnOutcome::ExplicitNoop } else { TurnOutcome::Generated };
        self.close_job(run_id, job, outcome, "DONE", &detail, before)?;
        Ok(JobReport { job_id: job.job_id.clone(), agent_id: agent.id.clone(), room_id: job.room_id.clone(), outcome: outcome.as_str(), model_id: Some(resolved_model), accepted, detail })
    }
}
