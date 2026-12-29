//! RoomLab trusted control plane.
//!
//! The Rust core is the only production authority for room access, identities, world facts,
//! action effects, token budgets and spawn slots (§2.2). The GUI sends operator intents;
//! model output is treated as untrusted data and passes through `actions::apply`.

pub mod actions;
pub mod agent;
pub mod attachments;
pub mod audience;
pub mod auth;
pub mod bench;
pub mod clock;
pub mod comms;
pub mod context;
pub mod contracts;
pub mod copycheck;
pub mod crucible;
pub mod db;
pub mod demo;
pub mod error;
pub mod factcheck;
pub mod events;
pub mod experiments;
pub mod ids;
pub mod knowledge;
pub mod memory;
pub mod narrative;
pub mod ops;
pub mod org;
pub mod providers;
pub mod receipt;
pub mod redact;
pub mod room;
pub mod roomlog;
pub mod rounds;
pub mod runner;
pub mod scenarios;
pub mod scheduler;
pub mod scout;
pub mod settings;
pub mod soma;
pub mod spawn;
pub mod timeline;
pub mod tools;
pub mod trash;
pub mod sound;
pub mod web;
pub mod webaccess;
pub mod world;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, RwLock};

use rusqlite::{params, Connection};

pub use error::{CoreError, Result};
use settings::{DataPaths, Settings};

pub const HUMAN_ID: &str = "human_01";
pub(crate) const NO_THINKING: &str = "#no-thinking";
pub(crate) const THINKS: &str = "#thinks";
pub const WORKSPACE_ID: &str = "ws_soma_lab";

/// Backend-enforced session view role (§12.6). The frontend cannot pass a role label;
/// truth-revealing commands check this value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ViewRole {
    Operator,
    Participant,
}

pub struct Engine {
    conn: Mutex<Connection>,
    pub paths: DataPaths,
    settings: RwLock<Settings>,
    view_role: RwLock<ViewRole>,
    /// Provider secrets live in memory only (never in settings.json, DB, exports or prompts).
    secrets: Mutex<HashMap<String, String>>,
    /// Goes up by one to cancel every generation now in flight. Later ones are unaffected.
    pub(crate) cancel_epoch: AtomicU64,
    /// The cancel_epoch that `restart_replies` made: turns it stopped are taken again.
    restart_epoch: AtomicU64,
    /// Turns under way that no longer fit, because the person said something in the meantime.
    outdated: Mutex<HashSet<String>>,
    /// Requests each model failed since the last one that worked.
    failures: Mutex<HashMap<String, u32>>,
    /// Whether a model could see, and which pictures it accepted (true) or refused (false). Memory
    /// only: a restart asks again.
    pub(crate) sight: Mutex<HashMap<String, bool>>,
    /// Text replies share the model; a reply with pictures has it to itself. Reading a picture next to
    /// another reply overflowed a nearly full graphics card and stalled the server for minutes.
    pub(crate) model_gate: tokio::sync::RwLock<()>,
    /// What came of checking a message's facts, by model and message. The agents of a room share it.
    pub(crate) checked: tokio::sync::Mutex<Vec<(String, Vec<factcheck::Doubt>)>>,
    /// Only one notebook is brought up to date at a time.
    pub(crate) reviewing: tokio::sync::Mutex<()>,
    /// Goes up by one when web access is switched off, which stops what is being fetched.
    pub(crate) web_epoch: AtomicU64,
    pub(crate) wikipedia: std::sync::Mutex<webaccess::Wikipedia>,
    /// Port of a pretend web for tests, or 0.
    pub(crate) web_pretend: AtomicU16,
    /// Owned llama-server sidecar (MANAGED_LOCAL), if started by this app.
    pub managed: tokio::sync::Mutex<Option<providers::managed_llama::ManagedLlama>>,
}

impl Engine {
    pub fn open(paths: DataPaths) -> Result<Engine> {
        let conn = db::open(&paths.db_file)?;
        let settings = Settings::load(&paths.settings_file);
        let e = Engine {
            conn: Mutex::new(conn),
            paths,
            settings: RwLock::new(settings),
            view_role: RwLock::new(ViewRole::Operator),
            secrets: Mutex::new(HashMap::new()),
            cancel_epoch: AtomicU64::new(0),
            restart_epoch: AtomicU64::new(0),
            outdated: Mutex::new(HashSet::new()),
            failures: Mutex::new(HashMap::new()),
            sight: Mutex::new(HashMap::new()),
            model_gate: tokio::sync::RwLock::new(()),
            checked: tokio::sync::Mutex::new(vec![]),
            reviewing: tokio::sync::Mutex::new(()),
            web_epoch: AtomicU64::new(0),
            web_pretend: AtomicU16::new(0),
            wikipedia: Default::default(),
            managed: tokio::sync::Mutex::new(None),
        };
        e.bootstrap()?;
        Ok(e)
    }

    /// Fresh engine in a temporary directory (tests and benchmarks).
    pub fn open_temp(dir: &std::path::Path) -> Result<Engine> {
        let paths = DataPaths::at(dir, false, None)?;
        Engine::open(paths)
    }

    fn bootstrap(&self) -> Result<()> {
        self.tx(|c| {
            c.execute(
                "INSERT OR IGNORE INTO workspaces(id, name, created_at) VALUES (?1, 'SOMA Lab', ?2)",
                params![WORKSPACE_ID, ids::now_utc()],
            )?;
            for (id, kind, desc) in [
                ("demo", "DEMO", "Deterministic scripted (L0) policies. No model."),
                ("local/default", "LOCAL_CONNECTED", "Model selected in Settings on the connected local endpoint."),
                ("room_default_subagent", "LOCAL_CONNECTED", "Sub-agent route: inherits the parent's resolved route."),
            ] {
                c.execute(
                    "INSERT OR IGNORE INTO model_routes(id, provider_kind, model_id, enabled, description) VALUES (?1, ?2, NULL, 1, ?3)",
                    params![id, kind, desc],
                )?;
            }
            // Crash recovery (T10): any job left RUNNING by a forced stop is marked FAILED, never re-run silently.
            c.execute(
                "UPDATE jobs SET status='FAILED', outcome='INTERRUPTED_BY_RESTART', finished_wall_ms=?1 WHERE status='RUNNING'",
                params![ids::now_ms()],
            )?;
            spawn::recover_after_crash(c)?;
            Ok(())
        })
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Run `f` inside one transaction. Any error rolls back every mutation (T60).
    pub fn tx<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut guard = self.conn();
        let tx = guard.transaction()?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    /// Call when closing: leaves one complete database file behind.
    pub fn save_to_main_file(&self) -> Result<()> {
        self.read(db::checkpoint)
    }

    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let guard = self.conn();
        f(&guard)
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn update_settings(&self, f: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let mut s = self.settings.write().unwrap_or_else(|e| e.into_inner());
        f(&mut s);
        s.save(&self.paths.settings_file)?;
        Ok(s.clone())
    }

    pub fn view_role(&self) -> ViewRole {
        *self.view_role.read().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn set_view_role_internal(&self, role: ViewRole) {
        *self.view_role.write().unwrap_or_else(|e| e.into_inner()) = role;
    }

    pub fn require_operator(&self) -> Result<()> {
        if self.view_role() == ViewRole::Operator {
            Ok(())
        } else {
            Err(CoreError::Forbidden(
                "Operator view required. Participant view cannot open omniscient inspection.".into(),
            ))
        }
    }

    pub fn set_secret(&self, key: &str, value: Option<String>) {
        let mut s = self.secrets.lock().unwrap_or_else(|e| e.into_inner());
        match value {
            Some(v) if !v.is_empty() => {
                s.insert(key.to_string(), v);
            }
            _ => {
                s.remove(key);
            }
        }
    }

    pub fn secret(&self, key: &str) -> Option<String> {
        self.secrets.lock().unwrap_or_else(|e| e.into_inner()).get(key).cloned()
    }

    /// All secret values (for redaction of logs/exports).
    pub fn secret_values(&self) -> Vec<String> {
        self.secrets.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect()
    }

    pub(crate) fn sight(&self, key: &str) -> Option<bool> {
        self.sight.lock().unwrap_or_else(|e| e.into_inner()).get(key).copied()
    }

    pub(crate) fn note_sight(&self, key: String, sees: bool) {
        self.sight.lock().unwrap_or_else(|e| e.into_inner()).insert(key, sees);
    }

    /// For previews: would pictures be sent, as far as is known without asking the server?
    /// `own` is the agent's own model, if it has one.
    pub fn model_sees(&self, own: Option<&str>) -> bool {
        let p = self.settings().provider;
        match p.pictures {
            contracts::PictureMode::On => p.provider_kind != contracts::ProviderKind::Demo,
            contracts::PictureMode::Off => false,
            contracts::PictureMode::Auto => self.sight(own.or(p.model_id.as_deref()).unwrap_or("")).unwrap_or(false),
        }
    }

    /// Once this returns, no turn already under way can post or change anything.
    pub fn request_cancel(&self) {
        let _nothing_commits_meanwhile = self.conn();
        self.cancel_epoch.fetch_add(1, Ordering::SeqCst);
    }

    pub(crate) fn cancelled_since(&self, epoch: u64) -> bool {
        self.cancel_epoch.load(Ordering::SeqCst) != epoch
    }

    /// After a change of model: stop the replies being written now and take those turns again with the
    /// new settings, together with turns the old model failed. Returns how many of those there were.
    pub fn restart_replies(&self, run_id: &str) -> Result<i64> {
        {
            let _nothing_commits_meanwhile = self.conn();
            let now = self.cancel_epoch.fetch_add(1, Ordering::SeqCst) + 1;
            self.restart_epoch.store(now, Ordering::SeqCst);
        }
        self.retry_lost(run_id)
    }

    /// Take the turns again that failed because no model answered.
    pub fn retry_lost(&self, run_id: &str) -> Result<i64> {
        self.failures.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.tx(|c| scheduler::retry_lost(c, run_id))
    }

    /// Note how a request to this model went. Returns whether it had already failed right before.
    pub(crate) fn note_answer(&self, model: &str, failed: bool) -> bool {
        let mut f = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        if !failed {
            return f.remove(model).is_some();
        }
        let n = f.entry(model.into()).or_default();
        *n += 1;
        *n > 1
    }

    /// Was a turn that began at `epoch` stopped by `restart_replies`, and not by Cancel since?
    pub(crate) fn restarted_since(&self, epoch: u64) -> bool {
        let r = self.restart_epoch.load(Ordering::SeqCst);
        r > epoch && r == self.cancel_epoch.load(Ordering::SeqCst)
    }

    /// Stop these turns while they are being written.
    pub(crate) fn stop_turns(&self, jobs: Vec<String>) {
        self.outdated.lock().unwrap_or_else(|e| e.into_inner()).extend(jobs);
    }

    /// The person is about to speak in this room: agents' talk among themselves that is still being
    /// written would land after that message and ignore it.
    pub(crate) fn outdate_talk(&self, run_id: &str, room_id: &str) -> Result<()> {
        let jobs = self.read(|c| scheduler::talk_under_way(c, run_id, room_id))?;
        self.stop_turns(jobs);
        Ok(())
    }

    pub(crate) fn is_outdated(&self, job_id: &str) -> bool {
        self.outdated.lock().unwrap_or_else(|e| e.into_inner()).contains(job_id)
    }

    pub(crate) fn forget_outdated(&self, job_id: &str) -> bool {
        self.outdated.lock().unwrap_or_else(|e| e.into_inner()).remove(job_id)
    }

    /// Quick switch for comparing replies. Also retries servers that refused the request before.
    pub fn set_thinking(&self, mode: contracts::ThinkingMode) -> Result<()> {
        self.sight.lock().unwrap_or_else(|e| e.into_inner()).retain(|k, _| !k.ends_with(NO_THINKING));
        self.update_settings(|s| s.provider.thinking = mode)?;
        Ok(())
    }

    pub fn active_run(&self) -> Result<String> {
        self.settings()
            .active_run_id
            .ok_or_else(|| CoreError::NotFound("no active run; complete first-run setup".into()))
    }
}
