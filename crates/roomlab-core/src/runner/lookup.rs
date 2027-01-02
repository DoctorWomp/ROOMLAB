//! A turn of Scout: search, read, answer. What it may see and how the answer is cleaned up is in `scout`.

use futures_util::future::{BoxFuture, FutureExt};

use super::*;
use crate::actions::ModelAction;
use crate::attachments::Source;
use crate::receipt::{LookedUp, Saw, SawFile};
use crate::scout::{self, Brief};
use crate::webaccess::{self, Kind};

const TEMPLATE: &str = "roomlab-scout-v3";
/// As many as a message can carry.
const SOURCES: usize = 4;

/// What an agent's own search came to.
pub(super) struct OwnFound {
    pub text: String,
    pub sources: Vec<(Source, String)>,
}

/// What came of a lookup.
struct Found {
    text: String,
    /// The pages it rests on, with what was read of them.
    sources: Vec<(Source, String)>,
    /// False: nothing was found or read, and the text says so in fixed words.
    from_model: bool,
}

fn only_says(text: impl Into<String>) -> Found {
    Found { text: text.into(), sources: vec![], from_model: false }
}

fn titles(hits: &[web::Page]) -> String {
    if hits.is_empty() { "nothing found".into() } else { format!("found {}", hits.iter().map(|p| p.title.as_str()).collect::<Vec<_>>().join(", ")) }
}

type Answer<T> = Result<std::result::Result<T, web::Why>>;

/// Ask Wikipedia when it is our turn, and once more when it says that was too often.
async fn again<'a, T>(e: &Engine, web: &web::Web, show: &mut (dyn FnMut(String) + Send), what: &str, ask: impl Fn() -> BoxFuture<'a, Answer<T>>) -> Answer<T> {
    for last in [false, true] {
        e.wikipedia_turn(&mut |secs| show(format!("Wikipedia allows only a few requests a minute. Going on in {secs} s…"))).await;
        show(what.into());
        let r = ask().await?;
        let secs = web.retry_after.load(Ordering::SeqCst);
        if last || !matches!(&r, Err(why) if why == web::TOO_MANY) || secs > 60 {
            return Ok(r);
        }
        show(format!("Wikipedia is getting too many requests. Trying again in {secs} s…"));
        tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
    }
    unreachable!("the last try returns")
}

impl Engine {
    pub(super) async fn run_lookup(&self, run_id: &str, job: &Job, agent: &auth::AgentRow, epoch: u64, on_draft: &mut (dyn FnMut(DraftUpdate) + Send)) -> Result<JobReport> {
        let turn = Turn { epoch, job_id: &job.job_id };
        let before = self.read(|c| events::current_seq(c, run_id))?;
        let owes_answer = !job.questions().is_empty();
        if job.private_with.is_some() {
            return self.close_lookup(run_id, job, epoch, before, scout::IN_PRIVATE);
        }
        let (brief, problem, settings_revision) = self.read(|c| Ok((scout::brief(c, run_id, job)?, webaccess::problem(c, run_id)?, c.query_row("SELECT rule_revision FROM rooms WHERE run_id=?1 AND id=?2", params![run_id, job.room_id], |r| r.get(0))?)))?;
        let said = match problem {
            Some(webaccess::OFF) => Some("Web access is switched off, so I can't look anything up. You can switch it on in Settings.".to_string()),
            Some(why) => Some(format!("I can't look anything up here: {why}.")),
            None if brief.asks.is_empty() => Some(scout::UNCLEAR.to_string()),
            None => None,
        };
        if let Some(said) = said {
            if owes_answer {
                return self.close_lookup(run_id, job, epoch, before, &said);
            }
            self.close_job(run_id, job, TurnOutcome::ExplicitNoop, "DONE", "nothing it may look up", before)?;
            return Ok(JobReport { job_id: job.job_id.clone(), agent_id: agent.id.clone(), room_id: job.room_id.clone(), outcome: TurnOutcome::ExplicitNoop.as_str(), model_id: None, accepted: vec![], detail: "nothing it may look up".into() });
        }
        let (target, own) = match self.target_for(run_id, agent).await? {
            Ok(t) => t,
            Err(why) => return self.fail_model_job(run_id, job, &agent.display_name, &why, Others::Keep),
        };
        let preq_id = new_id("preq");
        let started = now_ms();
        let host = url::Url::parse(&target.endpoint.base_url).ok().and_then(|u| u.host_str().map(|h| format!("{h}:{}", u.port_or_known_default().unwrap_or(0))));
        self.tx(|c| {
            c.execute(
                "INSERT INTO provider_requests(run_id, id, job_id, agent_id, provider_kind, endpoint_host, requested_model, prompt_hash, context_refs_json, sampling_json, prompt_tokens_est, wall_start_ms, queue_wait_ms, status)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'[]',?9,0,?10,?11,'STARTED')",
                params![run_id, preq_id, job.job_id, agent.id, target.kind.as_str(), host, target.model_id, TEMPLATE, json!({"thinking": ThinkingMode::Off, "temperature": 0.2}).to_string(), started, started - job.enqueued_wall_ms.max(0)],
            )?;
            Ok(())
        })?;
        let held = self.read(|c| rounds::open_since(c, run_id, &job.room_id))?.is_some();
        let base = DraftUpdate { run_id: run_id.into(), job_id: job.job_id.clone(), agent_id: agent.id.clone(), agent_name: agent.display_name.clone(), room_id: job.room_id.clone(), text: String::new(), done: false, held, private_with: None, in_story: false };
        let files = brief.files.iter().map(|f| {
            let total = f.body.chars().count() as i64;
            SawFile { id: f.id.clone(), name: f.name.clone(), shown: total.min(scout::FILE_CHARS as i64), total }
        });
        let mut note = Note {
            run_id,
            request_id: &preq_id,
            pictures: &[],
            receipt: Receipt { audience: "ROOM".into(), template: TEMPLATE.into(), rule_revision: settings_revision, saw: Saw { messages: brief.messages.clone(), items: brief.messages.len() as i64, blind: held, files: files.collect(), ..Default::default() }, ..Default::default() },
        };
        let mut used = Aside::default();
        let work = async {
            // Another model must not answer in its place, see `run_model_job`.
            if own && !openai_compat::list_models(&target.endpoint).await?.iter().any(|m| m.id == target.model_id) {
                return Err(CoreError::Provider(format!("its own model, “{}”, isn't loaded", target.model_id)));
            }
            let mut show = |text: String| on_draft(DraftUpdate { text: if held { String::new() } else { text }, ..base.clone() });
            self.look_up(run_id, job, agent, &target, &brief, false, &mut note, &mut used, &mut show).await
        };
        let found = self.unless_cancelled(turn, work).await.and_then(|r| r);
        on_draft(DraftUpdate { done: true, ..base.clone() });
        self.tx(|c| {
            scheduler::charge(c, run_id, &agent.id, used.prompt, used.output, false)?;
            if used.calls > 1 {
                scheduler::charge_aside(c, run_id, &agent.id, used.calls - 1, 0, 0)?;
            }
            receipt::save(c, run_id, &preq_id, &note.receipt)
        })?;
        let found = match found {
            Ok(f) => f,
            Err(CoreError::Provider(e)) => {
                let e = CoreError::Provider(e);
                self.tx(|c| Ok(c.execute("UPDATE provider_requests SET status='FAILED', error=?3, wall_end_ms=?4 WHERE run_id=?1 AND id=?2", params![run_id, preq_id, e.to_string(), now_ms()])?))?;
                let others = if openai_compat::is_down(&e) { Others::SetAside } else { Others::Keep };
                return self.fail_model_job(run_id, job, &agent.display_name, &e.to_string(), others);
            }
            Err(e) => return Err(e),
        };
        let model = used.model.clone().unwrap_or_else(|| target.model_id.clone());
        let text = scout::call(&brief.askers) + &found.text;
        let urls: Vec<String> = found.sources.iter().map(|s| s.0.url.clone()).collect();
        let r = scout::say(self, run_id, job, epoch, text, found.from_model.then(|| model.clone()), found.sources)?;
        self.tx(|c| {
            c.execute(
                "UPDATE provider_requests SET resolved_model=?3, usage_json=?4, wall_end_ms=?5, status='ACTION', committed_event_id=?6 WHERE run_id=?1 AND id=?2",
                params![run_id, preq_id, model, json!({"prompt_tokens": used.prompt, "completion_tokens": used.output}).to_string(), now_ms(), r.result_event_ids.first()],
            )?;
            events::append(c, run_id, NewEvent::new(EventType::InferenceCompleted, OriginKind::System, "gateway", AudienceScope::OperatorOnly, json!({
                "provider_request_id": preq_id, "agent_id": agent.id, "provider_kind": target.kind, "endpoint_host": host, "requested_model": target.model_id, "resolved_model": model,
                "prompt_template_hash": TEMPLATE, "looked_up": note.receipt.looked_up, "sources": urls, "usage": {"prompt_tokens": used.prompt, "completion_tokens": used.output}, "total_ms": now_ms() - started, "accepted": r.accepted
            })).room(&job.room_id))?;
            Ok(())
        })?;
        self.finish_lookup(run_id, job, before, r, found.from_model.then_some(model))
    }

    /// An agent's own search, in the middle of its turn. Shorter than Scout's: at most two searches, one article
    /// and the introduction of another.
    /// None if it may not, which the action gate then says in words.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn search_for(&self, turn: Turn<'_>, run_id: &str, job: &Job, agent: &auth::AgentRow, target: &providers::Target, asked: &ModelAction, note: &mut Note<'_>, used: &mut Aside, place: &mut Option<impl Send>, show: &mut (dyn FnMut(String) + Send)) -> Result<Option<OwnFound>> {
        let (question, _) = actions::web_question(&asked.args, asked.message_text.clone());
        let audience = job.private_with.clone().map_or(Audience::Room, Audience::Private);
        let brief = self.read(|c| match actions::check_search(c, run_id, &job.room_id, &agent.id, &audience, &question) {
            Ok(()) => scout::own_brief(c, run_id, &job.room_id, &question).map(Some),
            Err(CoreError::Rejected { .. }) => Ok(None),
            Err(e) => Err(e),
        })?;
        let Some(brief) = brief else { return Ok(None) };
        *place = None;
        let found = match self.unless_cancelled(turn, self.look_up(run_id, job, agent, target, &brief, true, note, used, show)).await? {
            Ok(f) => f,
            Err(CoreError::Provider(e)) => only_says(format!("I tried to look this up, but it didn't work: {e}.")),
            Err(e) => return Err(e),
        };
        Ok(Some(OwnFound { text: found.text, sources: found.sources }))
    }

    /// The three steps. Everything they send and get is written into the receipt.
    #[allow(clippy::too_many_arguments)]
    async fn look_up(&self, run_id: &str, job: &Job, agent: &auth::AgentRow, target: &providers::Target, brief: &Brief, quick: bool, note: &mut Note<'_>, used: &mut Aside, show: &mut (dyn FnMut(String) + Send)) -> Result<Found> {
        let mut pages: Vec<(Source, String)> = brief.pages.iter().take(SOURCES).cloned().collect();
        for (s, t) in &pages {
            note.receipt.looked_up.push(LookedUp { kind: "SHARED".into(), what: s.url.clone(), result: format!("“{}”, {} characters", s.title, t.chars().count()) });
        }
        let mut brief = brief.clone();
        let mut searches = vec![];
        let mut troubles: Vec<String> = vec![];
        if pages.len() < SOURCES {
            show("Thinking of what to search for…".into());
            searches = brief.understood(&self.scout_asks(target, brief.search_prompt(), 140, "to write the searches", note, used).await?);
            if quick {
                // It wants to know something, so there is something to search for.
                if searches.is_empty() {
                    searches = brief.searches(&brief.asks.join(" "));
                }
                searches.truncate(2);
            }
            if searches.is_empty() && pages.is_empty() {
                return Ok(only_says(scout::UNCLEAR));
            }
        }
        let web = self.web();
        let (mut found, mut intros) = (vec![], vec![]);
        // Searches that found something.
        let mut done = vec![];
        // The one that found an article of exactly that name.
        let mut exact: Option<String> = None;
        for q in &searches {
            if Brief::covered(q, &done) || exact.as_deref().is_some_and(|e| brief.needless(q, e)) {
                continue;
            }
            let r = again(self, &web, show, &format!("Searching Wikipedia for “{q}”…"), || self.fetch(run_id, &job.room_id, &agent.id, Kind::Search, q, web.wikipedia_search(q, scout::PAGES + 1), |t| titles(t)).boxed()).await?;
            let result = match r {
                Ok(hits) => {
                    let said = titles(&hits);
                    if !hits.is_empty() {
                        done.push(q.clone());
                        exact = exact.or_else(|| hits.iter().any(|p| p.title.eq_ignore_ascii_case(q)).then(|| q.clone()));
                    }
                    found.push(scout::right_number_first(q, &brief.asks.join(" "), hits.iter().map(|p| p.title.clone()).collect()));
                    intros.extend(hits);
                    said
                }
                Err(why) if why == webaccess::OFF => return Ok(only_says("Web access was switched off, so I stopped looking.")),
                Err(why) => {
                    troubles.push(why.clone());
                    why
                }
            };
            note.receipt.looked_up.push(LookedUp { kind: "SEARCH".into(), what: q.clone(), result });
        }
        // Of the second article an agent's own search reads only the introduction, which came with the search.
        let (most, whole) = if quick { (2, 1) } else { (scout::PAGES.max(found.len()).min(SOURCES - pages.len()), scout::WHOLE) };
        let mut order = scout::best(&found, if quick { usize::MAX } else { most });
        if quick {
            // The article that is called just what was searched for comes first.
            order.sort_by_key(|t| !searches.iter().any(|q| q.eq_ignore_ascii_case(t)));
            order.truncate(most);
        }
        for (n, title) in order.into_iter().enumerate() {
            let intro = intros.iter().find(|p| p.title == title).cloned();
            if let Some(p) = intro.clone().filter(|_| n >= whole) {
                if !pages.iter().any(|(s, _)| web::same(&s.url, &p.url)) {
                    pages.push((Source::of(&p.url, &p, true), p.text));
                }
                continue;
            }
            let known = self.wikipedia.lock().unwrap_or_else(|p| p.into_inner()).article(&title);
            let mut tables = None;
            let r = match known {
                Some(p) => Ok(p),
                None => {
                    let mut r = again(self, &web, show, &format!("Reading “{title}”…"), || self.fetch(run_id, &job.room_id, &agent.id, Kind::Page, &title, web.wikipedia_article(&title), webaccess::came).boxed()).await?;
                    if let Some(p) = r.as_mut().ok().filter(|p| web::lacks_tables(&p.title, &p.text)) {
                        let what = format!("{title} (tables)");
                        let t = again(self, &web, show, &format!("Reading the tables in “{title}”…"), || self.fetch(run_id, &job.room_id, &agent.id, Kind::Page, &what, web.wikipedia_tables(&title), webaccess::came).boxed()).await?;
                        let result = match t {
                            Ok(t) => {
                                p.text.push_str(&format!("{}{}", scout::TABLES, t.text));
                                p.cut |= t.cut;
                                webaccess::came(&t)
                            }
                            Err(why) => why,
                        };
                        tables = Some(LookedUp { kind: "PAGE".into(), what, result });
                    }
                    r
                }
            };
            if let Ok(p) = &r {
                self.wikipedia.lock().unwrap_or_else(|p| p.into_inner()).keep(&title, p);
            }
            let result = match r {
                Ok(p) if pages.iter().any(|(s, _)| web::same(&s.url, &p.url)) => "the same page again".into(),
                Ok(p) => {
                    let said = webaccess::came(&p);
                    pages.push((Source::of(&p.url, &p, true), p.text));
                    said
                }
                Err(why) if why == webaccess::OFF => return Ok(only_says("Web access was switched off, so I stopped looking.")),
                Err(why) => {
                    troubles.push(why.clone());
                    // Then what came with the search has to do.
                    if let Some(p) = intro {
                        pages.push((Source::of(&p.url, &p, true), p.text));
                    }
                    why
                }
            };
            note.receipt.looked_up.push(LookedUp { kind: "PAGE".into(), what: title, result });
            note.receipt.looked_up.extend(tables);
        }
        let quoted = searches.iter().map(|q| format!("“{q}”")).collect::<Vec<_>>().join(" and ");
        if pages.is_empty() {
            return Ok(only_says(match troubles.first() {
                Some(why) => format!("I tried to look this up on Wikipedia ({quoted}), but it didn't work: {why}."),
                None => format!("I searched Wikipedia for {quoted} and found nothing about it."),
            }));
        }
        show("Writing the answer…".into());
        let passages = scout::passages(&brief, &searches, pages, scout::READS);
        let raw = self.scout_asks(target, brief.answer_prompt(&agent.display_name, &passages), job.token_ceiling, "to answer from the pages", note, used).await?;
        let (mut text, mut uses) = scout::tidy(&raw, passages.len());
        if text.is_empty() {
            return Ok(only_says(format!("I read {}, but the model gave no answer. Ask again if you still need one.", passages.iter().map(|p| format!("“{}”", p.source.title)).collect::<Vec<_>>().join(", "))));
        }
        show("Checking the answer against the sources…".into());
        let parts = scout::sentences(&text);
        match self.scout_asks(target, brief.check_prompt(&passages, &parts), 20 + 70 * parts.len() as i64, "to check each sentence against the pages", note, used).await {
            Ok(verdict) => {
                let bad = scout::unsupported(&verdict, parts.len());
                for i in &bad {
                    note.receipt.looked_up.push(LookedUp { kind: "LEFT_OUT".into(), what: web::one_line(parts[*i]), result: scout::quoted(&verdict, *i, &passages).map_or("the sources don't say this".into(), |q| format!("the closest the sources come: “{q}”")) });
                }
                if bad.len() == parts.len() {
                    let read: Vec<String> = passages.iter().map(|p| format!("“{}”", p.source.title)).collect();
                    let sources = passages.iter().map(|p| (Source { cut: p.source.cut || p.text.chars().count() < p.total, ..p.source.clone() }, p.text.clone())).collect();
                    return Ok(Found { text: format!("I read {}, but found no answer there that holds up.", read.join(", ")), sources, from_model: true });
                }
                if !bad.is_empty() {
                    let kept: String = parts.iter().enumerate().filter(|(i, _)| !bad.contains(i)).map(|(_, s)| *s).collect();
                    // The sources that are left get new numbers.
                    let (t, left) = scout::tidy(&kept, uses.len());
                    uses = left.iter().map(|n| uses[n - 1]).collect();
                    text = format!("{t}\n({} left out: the sources didn't support {}.)", if bad.len() == 1 { "One sentence".into() } else { format!("{} sentences", bad.len()) }, if bad.len() == 1 { "it" } else { "them" });
                }
            }
            // An answer nobody could check is better than none, and the receipt says so.
            Err(CoreError::Provider(_)) => {}
            Err(e) => return Err(e),
        }
        // An answer without numbers still shows what was read for it.
        let uses = if uses.is_empty() { (1..=passages.len()).collect() } else { uses };
        let sources = uses.iter().map(|n| {
            let p = &passages[n - 1];
            (Source { cut: p.source.cut || p.text.chars().count() < p.total, ..p.source.clone() }, p.text.clone())
        });
        Ok(Found { sources: sources.collect(), text, from_model: true })
    }

    async fn scout_asks(&self, target: &providers::Target, messages: Vec<ChatMsg>, max_tokens: i64, why: &str, note: &mut Note<'_>, used: &mut Aside) -> Result<String> {
        let gen = openai_compat::GenRequest { model: target.model_id.clone(), messages, pictures: vec![], no_thinking: true, max_tokens, temperature: 0.2 };
        self.sending(note, &gen, why)?;
        let r = {
            let _turn_at_the_model = self.model_gate.read().await;
            self.aside(target, gen.messages, max_tokens, 0.2, used).await
        };
        note.receipt.ended(match &r {
            Ok(_) => "answered".to_string(),
            Err(e) => format!("failed: {e}"),
        });
        r
    }

    /// Say something that needs no model and no web.
    fn close_lookup(&self, run_id: &str, job: &Job, epoch: u64, before: i64, text: &str) -> Result<JobReport> {
        let r = scout::say(self, run_id, job, epoch, text.into(), None, vec![])?;
        self.finish_lookup(run_id, job, before, r, None)
    }

    fn finish_lookup(&self, run_id: &str, job: &Job, before: i64, r: ActionResult, model_id: Option<String>) -> Result<JobReport> {
        let why = r.detail.clone().unwrap_or_default();
        let (outcome, status, detail) = if r.accepted { (TurnOutcome::Generated, "DONE", why) } else { (TurnOutcome::Failed, "FAILED", format!("NO_ANSWER: {why}")) };
        self.close_job(run_id, job, outcome, status, &detail, before)?;
        Ok(JobReport { job_id: job.job_id.clone(), agent_id: job.agent_id.clone(), room_id: job.room_id.clone(), outcome: outcome.as_str(), model_id, accepted: vec![r.accepted], detail })
    }
}
