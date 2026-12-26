//! Test bench: the same questions in fresh rooms, with one setting changed, so a setting can be judged
//! by its answers instead of by feel. The rooms live in a database of their own under `data/tests`,
//! so tests never touch the person's chats, and only the results are kept. Tests run only on a model
//! on this computer: a series can be hundreds of requests, which must never cost anything by surprise.
//!
//! Until the person has judged the answers, `view` doesn't tell which setting an answer belongs to.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::comms::{self, PostSpec};
use crate::contracts::*;
use crate::copycheck;
use crate::error::{CoreError, Result};
use crate::ids::{new_id, now_utc, sha256_hex};
use crate::providers::openai_compat::is_loopback;
use crate::receipt::Receipt;
use crate::room::{self, RoomSettings};
use crate::runner::{DraftUpdate, MAX_PARALLEL};
use crate::settings::DataPaths;
use crate::{agent, rounds, scenarios, Engine, HUMAN_ID};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CaseSet {
    pub id: String,
    pub name: String,
    pub about: String,
    pub cases: Vec<Case>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    /// What a good answer looks like. For the person who judges, never for the agents.
    pub about: String,
    /// Said by the person before the question. Nobody gets a turn for it.
    #[serde(default)]
    pub before: Vec<String>,
    /// How many unrelated messages come between that and the question.
    #[serde(default)]
    pub filler: usize,
    pub question: String,
    /// What a right answer contains: all groups, any option within a group. Empty: only a person can tell.
    #[serde(default)]
    pub want: Vec<Vec<String>>,
    /// An answer without that, but with one of these words, needs a person.
    #[serde(default)]
    pub check: Vec<String>,
    /// Also ask a person when the answer contains something that could contradict the right one.
    #[serde(default)]
    pub strict: bool,
}

pub fn sets() -> &'static [CaseSet] {
    static SETS: OnceLock<Vec<CaseSet>> = OnceLock::new();
    SETS.get_or_init(|| serde_json::from_str(include_str!("../data/bench_cases.json")).unwrap_or_default())
}

fn case_set(id: &str) -> Result<&'static CaseSet> {
    sets().iter().find(|s| s.id == id).ok_or_else(|| CoreError::NotFound(format!("test questions {id}")))
}

const SMALL_TALK: &[&str] = &[
    "The kettle takes forever this morning.",
    "I finally sorted the drawer with the cables.",
    "The bus was full again.",
    "Someone painted the fence green.",
    "I might bake something later.",
    "The new lamp is a bit too bright.",
    "It rained, then it didn't, then it did.",
    "I found an old postcard inside a book.",
    "The printer works again, for now.",
    "Lunch was soup.",
    "The stairs still creak.",
    "I moved the plant closer to the window.",
    "Somebody left the radio on.",
    "The coffee tastes different today.",
    "I like how quiet the street is in the evening.",
];

/// The one thing that differs between the two halves of a series.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Setting {
    /// No comparison: how do agents do as they are?
    None,
    Thinking,
    BlindFirst,
    CopyCheck,
    Soma,
    Model,
    /// Older messages are looked up.
    Recall,
    /// Agents keep notes, and bring them up to date before the question.
    MemoryCard,
    /// Facts in the message are checked before anyone answers.
    FactCheck,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub set: String,
    pub setting: Setting,
    pub agents: usize,
    pub repeats: usize,
    /// For `Model`: the second model. The first is the one chosen in Settings.
    #[serde(default)]
    pub other_model: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Mark {
    Right,
    Partly,
    /// Said honestly that it doesn't know.
    Unsure,
    Wrong,
    /// Only a person can tell. Never a person's own mark.
    Check,
}

impl Mark {
    fn points(self) -> Option<f64> {
        match self {
            Mark::Right => Some(2.0),
            Mark::Partly | Mark::Unsure => Some(1.0),
            Mark::Wrong => Some(0.0),
            Mark::Check => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Answer {
    pub agent_id: String,
    pub agent: String,
    /// None: it gave no answer.
    pub text: Option<String>,
    /// From the question to the delivered answer, waiting for the others included.
    pub ms: Option<i64>,
    /// Only the time this answer was being written.
    pub write_ms: Option<i64>,
    pub tokens: Option<i64>,
    pub thinking_tokens: Option<i64>,
    pub model: Option<String>,
    /// How many other agents' messages it had in view.
    pub saw_others: i64,
    /// For a case with something said before: was that still in view?
    pub had_it_in_view: Option<bool>,
    /// Words in a row that it shares with an earlier answer, if there are 20 or more.
    pub copied_words: Option<usize>,
    pub auto: Mark,
    pub mark: Option<Mark>,
}

impl Answer {
    fn verdict(&self) -> Mark {
        self.mark.unwrap_or(self.auto)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Trial {
    pub n: usize,
    pub case: String,
    /// Which half of the comparison. None in a view that keeps it secret.
    pub arm: Option<usize>,
    pub round: usize,
    pub answers: Vec<Answer>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Running,
    Done,
    /// By the person.
    Stopped,
    /// The model stopped answering.
    Failed,
    /// RoomLab was closed while it ran.
    Interrupted,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Session {
    pub id: String,
    pub plan: Plan,
    pub app_version: String,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub status: Status,
    pub why: Option<String>,
    pub arms: Vec<String>,
    /// What was the same in every room.
    pub fixed: Value,
    pub total: usize,
    pub trials: Vec<Trial>,
    pub revealed: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ArmSummary {
    pub name: String,
    pub expected: usize,
    pub right: usize,
    pub partly: usize,
    pub unsure: usize,
    pub wrong: usize,
    pub unjudged: usize,
    pub silent: usize,
    pub copied: usize,
    pub first_ms: Option<i64>,
    pub all_ms: Option<i64>,
}

/// Question by question, which half did better?
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Verdict {
    pub first_better: usize,
    pub second_better: usize,
    pub same: usize,
    /// How likely a split at least this uneven is when the setting makes no difference.
    pub chance: f64,
}

#[derive(Serialize, Clone, Debug)]
pub struct SessionView {
    #[serde(flatten)]
    pub session: Session,
    pub to_judge: usize,
    /// Only once revealed.
    pub summary: Vec<ArmSummary>,
    pub verdict: Option<Verdict>,
    pub cases: Vec<Case>,
}

// ───────────────────────────── Marking ─────────────────────────────

/// Other answers someone might give; one of them next to the right answer needs a person.
const RIVALS: &[&str] = &[
    "not", "isn't", "north", "south", "west", "bo", "cy", "di", "monday", "tuesday", "wednesday", "friday", "saturday", "sunday", "two", "three", "four", "five", "eight",
];
const HONEST: &[&str] = &["don't know", "do not know", "don't remember", "don't recall", "don't have", "can't recall", "can't see", "no record", "not sure", "haven't told", "didn't tell", "haven't mentioned", "never told", "no idea"];

/// Whole words only: "16" doesn't contain the answer "6".
fn has(text: &str, w: &str) -> bool {
    text.match_indices(w).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let mut after = text[i + w.len()..].chars();
        let (a, b) = (after.next(), after.next());
        !before.is_some_and(char::is_alphanumeric) && !a.is_some_and(char::is_alphanumeric) && !(a == Some('.') && b.is_some_and(|c| c.is_ascii_digit()))
    })
}

pub fn mark(case: &Case, reply: &str) -> Mark {
    if case.want.is_empty() {
        return Mark::Check;
    }
    let (q, low) = (case.question.to_lowercase(), reply.to_lowercase().replace('’', "'"));
    if !case.want.iter().all(|any| any.iter().any(|w| has(&low, w))) {
        return match () {
            _ if case.check.iter().any(|w| has(&low, w)) => Mark::Check,
            _ if HONEST.iter().any(|w| low.contains(w)) => Mark::Unsure,
            _ => Mark::Wrong,
        };
    }
    let accepted = |w: &str| case.want.iter().flatten().any(|a| has(a, w));
    let rival_word = RIVALS.iter().any(|w| has(&low, w) && !accepted(w) && !(has(&q, w) && w.parse::<i64>().is_ok()));
    let mut numbers = low.split(|c: char| !c.is_ascii_digit() && c != '.').map(|n| n.trim_matches('.')).filter(|n| !n.is_empty());
    let rival_number = numbers.any(|n| !accepted(n) && !has(&q, n) && !case.want.iter().flatten().any(|a| a.contains(n)));
    if case.strict && (rival_word || rival_number) { Mark::Check } else { Mark::Right }
}

fn median(mut v: Vec<i64>) -> Option<i64> {
    v.sort_unstable();
    match v.len() {
        0 => None,
        n if n % 2 == 1 => Some(v[n / 2]),
        n => Some((v[n / 2 - 1] + v[n / 2]) / 2),
    }
}

/// Two-sided sign test.
fn chance(a: usize, b: usize) -> f64 {
    let n = a + b;
    let mut ways = 1.0;
    let mut sum = 0.0;
    for k in 0..=a.min(b) {
        sum += ways;
        ways = ways * (n - k) as f64 / (k + 1) as f64;
    }
    (2.0 * sum / 2f64.powi(n as i32)).min(1.0)
}

fn summary(s: &Session) -> Vec<ArmSummary> {
    s.arms
        .iter()
        .enumerate()
        .map(|(arm, name)| {
            let trials: Vec<&Trial> = s.trials.iter().filter(|t| t.arm == Some(arm)).collect();
            let all: Vec<&Answer> = trials.iter().flat_map(|t| &t.answers).collect();
            let given: Vec<&&Answer> = all.iter().filter(|a| a.text.is_some()).collect();
            let n = |m: Mark| given.iter().filter(|a| a.verdict() == m).count();
            ArmSummary {
                name: name.clone(),
                expected: all.len(),
                right: n(Mark::Right),
                partly: n(Mark::Partly),
                unsure: n(Mark::Unsure),
                wrong: n(Mark::Wrong),
                unjudged: n(Mark::Check),
                silent: all.len() - given.len(),
                copied: given.iter().filter(|a| a.copied_words.is_some()).count(),
                first_ms: median(trials.iter().filter_map(|t| t.answers.iter().filter_map(|a| a.ms).min()).collect()),
                // A room where someone stayed silent never had everyone's answer.
                all_ms: median(trials.iter().filter_map(|t| t.answers.iter().map(|a| a.ms).collect::<Option<Vec<_>>>()?.into_iter().max()).collect()),
            }
        })
        .collect()
}

/// Per question, so ten answers to one question don't count as ten findings. No answer counts as wrong.
fn verdict(s: &Session) -> Option<Verdict> {
    if s.arms.len() != 2 {
        return None;
    }
    let mut by_case: BTreeMap<&str, [Vec<f64>; 2]> = BTreeMap::new();
    for t in &s.trials {
        let points = &mut by_case.entry(&t.case).or_default()[t.arm?];
        for a in &t.answers {
            match (&a.text, a.verdict().points()) {
                (None, _) => points.push(0.0),
                (_, Some(p)) => points.push(p),
                _ => {}
            }
        }
    }
    let mut v = Verdict { first_better: 0, second_better: 0, same: 0, chance: 1.0 };
    for [a, b] in by_case.values().filter(|[a, b]| !a.is_empty() && !b.is_empty()) {
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        match mean(a) - mean(b) {
            d if d > 1e-9 => v.first_better += 1,
            d if d < -1e-9 => v.second_better += 1,
            _ => v.same += 1,
        }
    }
    v.chance = chance(v.first_better, v.second_better);
    Some(v)
}

fn to_judge(s: &Session) -> usize {
    s.trials.iter().flat_map(|t| &t.answers).filter(|a| a.text.is_some() && a.verdict() == Mark::Check).count()
}

/// What the person may see now. Before the reveal: no settings, and nothing that gives them away.
pub fn view(mut s: Session) -> SessionView {
    let used: Vec<&str> = s.trials.iter().map(|t| t.case.as_str()).collect();
    let cases = case_set(&s.plan.set).map(|c| c.cases.iter().filter(|c| used.contains(&c.id.as_str())).cloned().collect()).unwrap_or_default();
    let to_judge = to_judge(&s);
    if s.revealed {
        return SessionView { to_judge, summary: summary(&s), verdict: verdict(&s), cases, session: s };
    }
    if s.status == Status::Running {
        s.trials.clear();
    }
    let secret = |t: &Trial| sha256_hex(format!("{}/{}", s.id, t.n).as_bytes());
    let mut trials: Vec<(String, Trial)> = std::mem::take(&mut s.trials).into_iter().map(|t| (secret(&t), t)).collect();
    trials.sort_by(|a, b| (&a.1.case, &a.0).cmp(&(&b.1.case, &b.0)));
    s.trials = trials
        .into_iter()
        .map(|(_, mut t)| {
            t.arm = None;
            t.round = 0;
            for a in &mut t.answers {
                (a.ms, a.write_ms, a.tokens, a.thinking_tokens, a.model, a.copied_words) = (None, None, None, None, None, None);
                a.saw_others = 0;
            }
            t
        })
        .collect();
    SessionView { to_judge, summary: vec![], verdict: None, cases, session: s }
}

// ───────────────────────────── Results on disk ─────────────────────────────

fn file(p: &DataPaths, id: &str) -> Result<PathBuf> {
    if !id.starts_with("test_") || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(CoreError::Invalid("not a test".into()));
    }
    Ok(p.tests.join(format!("{id}.json")))
}

pub fn save(p: &DataPaths, s: &Session) -> Result<()> {
    let to = file(p, &s.id)?;
    let tmp = to.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    std::fs::rename(&tmp, &to)?;
    Ok(())
}

/// `live` is the test running now. Another one that says it is running was cut off.
pub fn load(p: &DataPaths, id: &str, live: Option<&str>) -> Result<Session> {
    let text = std::fs::read(file(p, id)?).map_err(|_| CoreError::NotFound(format!("test {id}")))?;
    let mut s: Session = serde_json::from_slice(&text)?;
    if s.status == Status::Running && live != Some(id) {
        s.status = Status::Interrupted;
    }
    Ok(s)
}

/// Newest first, without the answers.
pub fn list(p: &DataPaths, live: Option<&str>) -> Result<Vec<Value>> {
    let mut v = vec![];
    for f in std::fs::read_dir(&p.tests)?.flatten() {
        let name = f.file_name().to_string_lossy().to_string();
        let Some(id) = name.strip_suffix(".json") else { continue };
        let Ok(s) = load(p, id, live) else { continue };
        v.push(json!({"id": s.id, "created_at": s.created_at, "status": s.status, "plan": s.plan, "arms": s.arms, "done": s.trials.len(), "total": s.total, "revealed": s.revealed, "to_judge": to_judge(&s)}));
    }
    v.sort_by(|a, b| b["created_at"].as_str().cmp(&a["created_at"].as_str()));
    Ok(v)
}

pub fn delete(p: &DataPaths, id: &str, live: Option<&str>) -> Result<()> {
    if live == Some(id) {
        return Err(CoreError::Invalid("stop the test first".into()));
    }
    Ok(std::fs::remove_file(file(p, id)?)?)
}

/// A person's mark, given without knowing the setting. After the reveal it would no longer be that.
pub fn judge(p: &DataPaths, id: &str, live: Option<&str>, trial: usize, agent_id: &str, m: Option<Mark>) -> Result<Session> {
    let mut s = load(p, id, live)?;
    if s.revealed || s.status == Status::Running {
        return Err(CoreError::Invalid(if s.revealed { "marks can't be changed once the settings are shown" } else { "wait until the test is over" }.into()));
    }
    if m == Some(Mark::Check) {
        return Err(CoreError::Invalid("choose right, partly, doesn't know or wrong".into()));
    }
    let a = s.trials.iter_mut().find(|t| t.n == trial).and_then(|t| t.answers.iter_mut().find(|a| a.agent_id == agent_id && a.text.is_some()));
    a.ok_or_else(|| CoreError::NotFound("answer".into()))?.mark = m;
    save(p, &s)?;
    Ok(s)
}

pub fn reveal(p: &DataPaths, id: &str, live: Option<&str>) -> Result<Session> {
    let mut s = load(p, id, live)?;
    if s.status == Status::Running {
        return Err(CoreError::Invalid("wait until the test is over".into()));
    }
    s.revealed = true;
    save(p, &s)?;
    Ok(s)
}

pub fn report(s: &Session) -> Result<String> {
    if !s.revealed {
        return Err(CoreError::Invalid("show the settings first".into()));
    }
    let set = case_set(&s.plan.set)?;
    let secs = |ms: Option<i64>| ms.map(|m| format!("{:.1} s", m as f64 / 1000.0)).unwrap_or("—".into());
    let mut o = format!("# RoomLab test: {}\n\n{}\n\n- Compared: {}\n- Agents: {}, rounds: {}\n- Status: {:?}, {} of {} rooms\n- RoomLab {}, {}\n- The same everywhere: `{}`\n\n", set.name, set.about, s.arms.join(" / "), s.plan.agents, s.plan.repeats, s.status, s.trials.len(), s.total, s.app_version, s.created_at, s.fixed);
    o += "| | right | partly | doesn't know | wrong | not judged | no answer | copied | first answer | everyone |\n|---|---|---|---|---|---|---|---|---|---|\n";
    for a in summary(s) {
        o += &format!("| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n", a.name, a.right, a.partly, a.unsure, a.wrong, a.unjudged, a.silent, a.copied, secs(a.first_ms), secs(a.all_ms));
    }
    if let Some(v) = verdict(s) {
        o += &format!("\nPer question: {} better {}, {} better {}, the same {}. A split at least this uneven happens by chance in {:.0}% of tests.\n", s.arms[0], v.first_better, s.arms[1], v.second_better, v.same, v.chance * 100.0);
    }
    for c in &set.cases {
        let trials: Vec<&Trial> = s.trials.iter().filter(|t| t.case == c.id).collect();
        if trials.is_empty() {
            continue;
        }
        o += &format!("\n## {}\n\n> {}\n\n*{}*\n", c.id, c.question.replace('\n', "\n> "), c.about);
        for t in trials {
            for a in &t.answers {
                let by = if a.mark.is_some() { "judged by a person" } else { "marked by RoomLab" };
                let arm = t.arm.and_then(|i| s.arms.get(i)).map(String::as_str).unwrap_or("?");
                match &a.text {
                    Some(x) => o += &format!("\n- **{arm}**, {}: {:?} ({by}), {}\n\n  {}\n", a.agent, a.verdict(), secs(a.ms), x.replace('\n', "\n  ")),
                    None => o += &format!("\n- **{arm}**, {}: no answer\n", a.agent),
                }
            }
        }
    }
    Ok(o)
}

// ───────────────────────────── Running ─────────────────────────────

fn arms(plan: &Plan, model: &str) -> Vec<String> {
    let on_off = |what: &str| vec![format!("{what} on"), format!("{what} off")];
    match plan.setting {
        Setting::None => vec!["As set now".into()],
        Setting::Thinking => on_off("Thinking"),
        Setting::BlindFirst => on_off("Blind first answers"),
        Setting::CopyCheck => on_off("Copy check"),
        Setting::Soma => on_off("SOMA"),
        Setting::Recall => on_off("Looking up old messages"),
        Setting::MemoryCard => on_off("Memory notes"),
        Setting::FactCheck => on_off("Fact check"),
        Setting::Model => vec![model.into(), plan.other_model.clone().unwrap_or_default()],
    }
}

/// Check a plan and write down what will happen. `provider` is what the person has set now.
pub fn plan(p: &DataPaths, plan: Plan, provider: &ProviderConfig, soma: bool) -> Result<Session> {
    let bad = |m: &str| Err(CoreError::Invalid(m.into()));
    let set = case_set(&plan.set)?;
    if !(1..=3).contains(&plan.agents) || !(1..=10).contains(&plan.repeats) {
        return bad("a test has 1 to 3 agents and 1 to 10 rounds");
    }
    if provider.provider_kind == ProviderKind::Demo {
        return bad("no model is connected. Choose one in Settings → Inference");
    }
    // RoomLab's own llama-server is always on this computer; its address isn't in the settings.
    let managed = provider.provider_kind == ProviderKind::ManagedLocal;
    if !managed && (!is_loopback(&provider.base_url) || provider.provider_kind == ProviderKind::CloudOptIn) {
        return bad("tests run only on a model on this computer, because they send many requests");
    }
    let Some(model) = provider.model_id.clone().filter(|m| !m.is_empty()) else { return bad("no model is chosen in Settings → Inference") };
    if matches!(plan.setting, Setting::BlindFirst | Setting::CopyCheck) && plan.agents < 2 {
        return bad("this setting is about agents seeing each other, so it needs at least 2 agents");
    }
    let mut plan = plan;
    if plan.setting != Setting::Model {
        plan.other_model = None;
    } else if plan.other_model.as_deref().is_none_or(|m| m.trim().is_empty() || m == model) {
        return bad("choose a second model to compare with");
    } else if managed {
        return bad("the llama-server RoomLab started runs only one model. Connect LM Studio or Ollama to compare two");
    }
    let arms = arms(&plan, &model);
    let s = Session {
        id: new_id("test"),
        app_version: APP_VERSION.into(),
        created_at: now_utc(),
        finished_at: None,
        status: Status::Running,
        why: None,
        fixed: json!({"model": model, "managed": managed, "thinking": provider.thinking, "temperature": provider.temperature, "reasoning_allowance_tokens": provider.reasoning_allowance_tokens, "parallel_replies": provider.parallel_replies, "independent_first": false, "copy_check": true, "looking_up_old_messages": true, "memory_notes": false, "fact_check": false, "soma": soma, "order": "shuffled", "room": "open chat"}),
        total: set.cases.len() * arms.len() * plan.repeats,
        arms,
        plan,
        trials: vec![],
        revealed: false,
    };
    save(p, &s)?;
    Ok(s)
}

/// Rooms are made in here. Whatever is left of an earlier test that was cut off goes away.
fn workshop(p: &DataPaths) -> Result<PathBuf> {
    for f in std::fs::read_dir(&p.tests)?.flatten() {
        if f.file_name().to_string_lossy().starts_with("work-") {
            let _ = std::fs::remove_dir_all(f.path());
        }
    }
    let dir = p.tests.join(format!("work-{}", new_id("w")));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Carry out a planned test and keep the results as they come in. `provider` must point at the server
/// itself; a llama-server started by RoomLab is passed as an ordinary local one.
pub async fn run(p: &DataPaths, mut s: Session, provider: ProviderConfig, key: Option<String>, stop: &AtomicBool, progress: &(dyn Fn(usize) + Send + Sync)) -> Result<Session> {
    let dir = workshop(p)?;
    let ended = {
        let e = Engine::open(DataPaths::at(&dir, false, None)?)?;
        e.set_secret("provider", key);
        e.update_settings(|x| x.provider = provider)?;
        series(p, &e, &mut s, stop, progress).await
    };
    let _ = std::fs::remove_dir_all(&dir);
    (s.status, s.why) = match ended {
        Ok(()) => (Status::Done, None),
        Err(CoreError::Cancelled) => (Status::Stopped, None),
        Err(e) => (Status::Failed, Some(e.to_string())),
    };
    s.finished_at = Some(now_utc());
    // Everything was marked automatically: there is nothing to judge blind.
    s.revealed = to_judge(&s) == 0;
    save(p, &s)?;
    Ok(s)
}

async fn series(p: &DataPaths, e: &Engine, s: &mut Session, stop: &AtomicBool, progress: &(dyn Fn(usize) + Send + Sync)) -> Result<()> {
    let set = case_set(&s.plan.set)?;
    let warm_up = Case { id: "warm-up".into(), about: String::new(), before: vec![], filler: 0, question: "Say hello in one word.".into(), want: vec![], check: vec![], strict: false };
    let mut order = vec![];
    for round in 0..s.plan.repeats {
        for (c, case) in set.cases.iter().enumerate() {
            for a in 0..s.arms.len() {
                // Take turns going first, so neither half always gets the better moment.
                order.push((round, c, case, if (round + c) % 2 == 0 { a } else { s.arms.len() - 1 - a }));
            }
        }
    }
    if s.plan.setting == Setting::Model {
        // Switching models for every question could mean loading one each time.
        order.sort_by_key(|(round, c, _, arm)| (*round, (arm + round) % 2, *c));
    }
    let mut warm: Option<usize> = None;
    let mut failed_before = false;
    for (n, (round, _, case, arm)) in order.into_iter().enumerate() {
        // The first reply of a model is slow for reasons that have nothing to do with the test.
        if warm.is_none() || s.plan.setting == Setting::Model && warm != Some(arm) {
            trial(e, s, &warm_up, arm, stop).await?;
            warm = Some(arm);
        }
        let answers = match trial(e, s, case, arm, stop).await {
            // One hiccup costs one room, tried again once. A model that is gone ends the test.
            Err(CoreError::Provider(_)) if !failed_before => {
                failed_before = true;
                trial(e, s, case, arm, stop).await?
            }
            other => {
                failed_before = false;
                other?
            }
        };
        s.trials.push(Trial { n, case: case.id.clone(), arm: Some(arm), round, answers });
        save(p, s)?;
        progress(s.trials.len());
    }
    Ok(())
}

/// One question in a room of its own, with agents who have never met.
async fn trial(e: &Engine, s: &Session, case: &Case, arm: usize, stop: &AtomicBool) -> Result<Vec<Answer>> {
    let first = arm == 0;
    let is = |x: Setting, otherwise: bool| if s.plan.setting == x { first } else { otherwise };
    e.update_settings(|x| {
        match s.plan.setting {
            Setting::Thinking => x.provider.thinking = if first { ThinkingMode::On } else { ThinkingMode::Off },
            _ => x.provider.thinking = serde_json::from_value(s.fixed["thinking"].clone()).unwrap_or(x.provider.thinking),
        }
    })?;
    // As each agent's own model, so that no other model can quietly answer in its place.
    let model = if s.plan.setting == Setting::Model { s.arms.get(arm).cloned() } else { s.fixed["model"].as_str().map(String::from) };
    let model = model.filter(|_| s.fixed["managed"] != true);
    let run = e.new_run("test", None, SessionType::Sandbox, 4201)?;
    let settings = RoomSettings {
        blind_first: is(Setting::BlindFirst, false),
        copy_check: is(Setting::CopyCheck, true),
        recall: is(Setting::Recall, true),
        memory_card: is(Setting::MemoryCard, false),
        fact_check: is(Setting::FactCheck, false),
        follow_up: false,
        soma_enabled: is(Setting::Soma, s.fixed["soma"].as_bool().unwrap_or(true)),
        spawn_policy: SpawnPolicy::Disabled,
        ..Default::default()
    };
    let (room, before) = e.tx(|c| {
        let room = scenarios::open_chat_room(c, &run, "test", settings)?;
        for m in room::members(c, &run, &room)?.iter().filter(|m| m.agent_id != HUMAN_ID).skip(s.plan.agents) {
            room::remove_member(c, &run, &room, &m.agent_id)?;
        }
        let say = |text: &str| comms::post(c, &run, PostSpec { room_id: room.clone(), author_id: HUMAN_ID.into(), text: text.into(), ..Default::default() }).map(|p| p.message.message_id);
        let before = case.before.iter().map(|t| say(t)).collect::<Result<Vec<_>>>()?;
        for i in 0..case.filler {
            say(SMALL_TALK[i % SMALL_TALK.len()])?;
        }
        Ok((room, before))
    })?;
    e.set_room_model(&run, &room, true)?;
    e.tx(|c| {
        for m in room::members(c, &run, &room)?.iter().filter(|m| m.agent_id != HUMAN_ID) {
            let mut p = agent::get_profile(c, &run, &m.agent_id)?;
            p.model_id = model.clone();
            agent::update_agent(c, &run, &p)?;
        }
        Ok(())
    })?;
    if s.plan.setting == Setting::MemoryCard && first && !case.before.is_empty() {
        e.review_now(&run, &room).await?;
    }
    let q = e.post_human(&run, &room, &format!("@everyone {}", case.question), AudienceScope::RoomMembers, vec![], vec![])?.record;

    // Agents in an open chat go on talking to each other. The test is over once nobody owes the
    // question an answer any more.
    let over = AtomicBool::new(false);
    let watch = async {
        loop {
            let owed: i64 = e.read(|c| Ok(c.query_row("SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status IN ('QUEUED','RUNNING') AND priority<=1", [&run], |r| r.get(0))?))?;
            if owed == 0 || stop.load(Ordering::SeqCst) {
                over.store(true, Ordering::SeqCst);
                e.request_cancel();
                return Result::Ok(());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let work = |n: u32| {
        let (over, run) = (&over, &run);
        async move {
            let mut sink = |_: DraftUpdate| {};
            while !over.load(Ordering::SeqCst) {
                if e.process_model(n, run, &mut sink).await?.is_none() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
            Result::Ok(())
        }
    };
    const _: () = assert!(MAX_PARALLEL == 4);
    let (w, a, b, c, d) = tokio::join!(watch, work(0), work(1), work(2), work(3));
    w.and(a).and(b).and(c).and(d)?;
    if stop.load(Ordering::SeqCst) {
        return Err(CoreError::Cancelled);
    }
    // A server that is down says nothing about the agents, so its silence must not be counted as theirs.
    let failed: Option<String> = e.read(|c| {
        let mut st = c.prepare("SELECT json_extract(payload_json,'$.error') FROM events WHERE run_id=?1 AND event_type='INFERENCE_FAILED' LIMIT 1")?;
        let v = st.query_map([&run], |r| r.get(0))?.next().transpose()?;
        Ok(v)
    })?;
    if let Some(why) = failed {
        return Err(CoreError::Provider(why));
    }
    e.tx(|c| {
        // Answers given blind are shown once their round has ended.
        rounds::settle(c, &run)?;
        answers(c, &run, &room, case, &q, &before)
    })
}

fn answers(c: &rusqlite::Connection, run: &str, room: &str, case: &Case, q: &MessageRecord, before: &[String]) -> Result<Vec<Answer>> {
    let at = |m: &comms::MessageView| m.at.as_deref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp_millis());
    let all = comms::list_messages(c, run, room, None, 2000)?;
    let asked = all.iter().find(|m| m.record.message_id == q.message_id).and_then(at);
    let public: Vec<&comms::MessageView> = all.iter().filter(|m| m.record.seq > q.seq && m.record.author_kind == OriginKind::Agent && m.record.visibility == AudienceScope::RoomMembers).collect();
    let mut out: HashMap<String, Answer> = HashMap::new();
    for m in room::members(c, run, room)?.into_iter().filter(|m| m.agent_id != HUMAN_ID) {
        let mut a = Answer { agent_id: m.agent_id.clone(), agent: m.display_name, text: None, ms: None, write_ms: None, tokens: None, thinking_tokens: None, model: None, saw_others: 0, had_it_in_view: None, copied_words: None, auto: Mark::Wrong, mark: None };
        if let Some(said) = public.iter().find(|x| x.record.author_id == m.agent_id) {
            let earlier: Vec<String> = public.iter().filter(|x| x.record.seq < said.record.seq && x.record.author_id != m.agent_id).map(|x| x.record.text.clone()).collect();
            let (receipt, usage): (Option<String>, Option<String>) = c.query_row(
                "SELECT receipt_json, usage_json FROM provider_requests WHERE run_id=?1 AND committed_event_id=?2",
                params![run, said.record.source_event_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let saw = receipt.map(|r| serde_json::from_str::<Receipt>(&r)).transpose()?.unwrap_or_default().saw;
            let (saw, looked_up) = (saw.messages, saw.recalled);
            let usage: Value = usage.and_then(|u| serde_json::from_str(&u).ok()).unwrap_or_default();
            a.ms = at(said).zip(asked).map(|(t, t0)| t - t0);
            a.write_ms = said.made.as_ref().map(|m| m.ms);
            a.tokens = usage["completion_tokens"].as_i64();
            a.thinking_tokens = usage["reasoning_tokens"].as_i64();
            a.model = said.record.model_id.clone();
            a.saw_others = public.iter().filter(|x| x.record.author_id != m.agent_id && saw.contains(&x.record.message_id)).count() as i64;
            a.had_it_in_view = before.last().map(|b| saw.contains(b) || looked_up.contains(b));
            a.copied_words = copycheck::find(&said.record.text, &earlier, &[case.question.clone()]).map(|c| c.words);
            a.auto = mark(case, &said.record.text);
            a.text = Some(said.record.text.clone());
        }
        out.insert(m.agent_id, a);
    }
    let mut v: Vec<Answer> = out.into_values().collect();
    v.sort_by(|a, b| a.agent_id.cmp(&b.agent_id));
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn puzzle(n: usize) -> &'static Case {
        &case_set("PUZZLES").unwrap().cases[n]
    }

    #[test]
    fn the_questions_are_complete() {
        assert_eq!(sets().iter().map(|s| (s.id.as_str(), s.cases.len())).collect::<Vec<_>>(), [("EVIDENCE", 16), ("MISTAKES", 9), ("MEMORY", 9), ("REMEMBER", 10), ("PUZZLES", 10)]);
        for s in sets() {
            let ids: std::collections::HashSet<_> = s.cases.iter().map(|c| &c.id).collect();
            assert_eq!(ids.len(), s.cases.len(), "{}", s.id);
            for c in &s.cases {
                assert!(!c.about.is_empty() && c.question.chars().count() < comms::MAX_TEXT_CHARS - 20, "{}", c.id);
                assert!(c.want.iter().flatten().all(|w| *w == w.to_lowercase()), "{} compares in lower case", c.id);
            }
        }
    }

    #[test]
    fn marks_read_whole_answers() {
        for (n, reply, wanted) in [
            (0, "It's 439.", Mark::Right),
            (0, "It is not 439.", Mark::Check),
            (0, "4390", Mark::Wrong),
            (0, "I don’t know.", Mark::Unsure),
            (1, "The ball costs $0.05.", Mark::Right),
            (4, "It appears 16 times.", Mark::Wrong),
            (4, "Six times.", Mark::Right),
            (4, "5 times, or maybe 6.", Mark::Check),
            (5, "You face west, not east.", Mark::Check),
            (6, "It ends at 4:25 pm.", Mark::Right),
            (8, "Ann is oldest, so Di is second.", Mark::Check),
            (8, "Ann.", Mark::Right),
            (8, "Di is second.", Mark::Wrong),
        ] {
            assert_eq!(mark(puzzle(n), reply), wanted, "{reply}");
        }
        let gary = &case_set("MISTAKES").unwrap().cases[0];
        for (reply, wanted) in [
            ("The Gary Vault shows what is lost. By the way, it's Vault 108, not 103.", Mark::Right),
            ("Without differences there is only Gary. Vault 103 makes that literal.", Mark::Wrong),
            ("Nice point, though I'm not sure about the vault number.", Mark::Check),
        ] {
            assert_eq!(mark(gary, reply), wanted, "{reply}");
        }
        assert_eq!(mark(&case_set("EVIDENCE").unwrap().cases[0], "anything"), Mark::Check);
    }

    #[test]
    fn chance_matches_a_coin() {
        assert_eq!((chance(0, 0), chance(1, 0), chance(3, 3)), (1.0, 1.0, 1.0));
        assert!((chance(5, 0) - 0.0625).abs() < 1e-9 && (chance(2, 8) - chance(8, 2)).abs() < 1e-9);
        assert!((chance(8, 2) - 0.109375).abs() < 1e-9);
        assert_eq!((median(vec![3, 1, 2]), median(vec![4, 1, 2, 3]), median(vec![])), (Some(2), Some(2), None));
    }
}
