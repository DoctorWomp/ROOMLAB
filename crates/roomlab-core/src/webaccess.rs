//! Web access as a whole: the one switch for it, the log of everything that was asked for, and links the
//! person puts in a message. Fetching itself is in `web`, looking things up in `scout`.

use std::collections::VecDeque;
use std::future::Future;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::agent;
use crate::attachments::{self, Source};
use crate::contracts::*;
use crate::error::{CoreError, Result};
use crate::ids::{new_id, now_utc};
use crate::room;
use crate::web::{self, Page, Web, Why};
use crate::{Engine, HUMAN_ID, WORKSPACE_ID};

pub const OFF: &str = "web access is switched off";

/// What was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A link the person put in a message.
    Link,
    Search,
    /// A page that a search led to.
    Page,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Link => "LINK",
            Kind::Search => "SEARCH",
            Kind::Page => "PAGE",
        }
    }
}

pub fn on(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("SELECT web_on FROM workspaces WHERE id=?1", [WORKSPACE_ID], |r| r.get(0)).optional()?.unwrap_or(false))
}

/// A recording can't fetch anything, and a controlled trial must give the same result every time.
pub fn problem(conn: &Connection, run_id: &str) -> Result<Option<&'static str>> {
    let (mode, session): (String, String) = conn.query_row("SELECT mode, session_type FROM experiment_runs WHERE id=?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(if mode == "PLAYBACK" {
        Some("this is a recording")
    } else if session == "CONTROLLED_TRIAL" {
        Some("a controlled trial can't use the web, because pages change")
    } else if !on(conn)? {
        Some(OFF)
    } else {
        None
    })
}

/// One line of the log.
#[derive(Serialize, Clone, Debug)]
pub struct Asked {
    pub at: String,
    pub kind: String,
    pub what: String,
    pub who: String,
    pub room: String,
    /// None: under way, or the app was closed meanwhile.
    pub result: Option<String>,
}

/// A page read for a message that is being written.
#[derive(Serialize, Clone, Debug)]
pub struct LinkRead {
    pub id: String,
    pub title: String,
    pub site: String,
    pub chars: i64,
    pub cut: bool,
}

impl Engine {
    pub fn web_access(&self) -> Result<bool> {
        self.read(on)
    }

    /// Off also stops what is being fetched at this moment.
    pub fn set_web_access(&self, yes: bool) -> Result<()> {
        self.tx(|c| Ok(c.execute("UPDATE workspaces SET web_on=?2 WHERE id=?1", params![WORKSPACE_ID, yes])?))?;
        if !yes {
            self.web_epoch.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }

    /// Everything RoomLab asked the web for, latest first.
    pub fn web_log(&self, limit: i64) -> Result<Vec<Asked>> {
        self.require_operator()?;
        self.read(|c| {
            let mut st = c.prepare(
                "SELECT w.at, w.kind, w.what, COALESCE(a.display_name, w.agent_id), COALESCE(r.name, w.room_id), w.result FROM web_log w
                 LEFT JOIN agents a ON a.run_id=w.run_id AND a.id=w.agent_id LEFT JOIN rooms r ON r.run_id=w.run_id AND r.id=w.room_id ORDER BY w.at DESC, w.rowid DESC LIMIT ?1",
            )?;
            let v = st.query_map([limit], |r| Ok(Asked { at: r.get(0)?, kind: r.get(1)?, what: r.get(2)?, who: r.get(3)?, room: r.get(4)?, result: r.get(5)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(v)
        })
    }

    pub(crate) fn web(&self) -> Web {
        let model = url::Url::parse(&self.settings().provider.base_url).ok().and_then(|u| u.host_str().map(String::from));
        Web { refuse: model.into_iter().collect(), pretend: Some(self.web_pretend.load(Ordering::SeqCst)).filter(|p| *p > 0), ..Default::default() }
    }

    /// For tests: a pretend web on this local port. See `web::Web`.
    pub fn pretend_web(&self, port: u16) {
        self.web_pretend.store(port, Ordering::SeqCst);
    }

    /// The only way anything is fetched: only while web access is on, and written down before it goes out.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn fetch<T>(&self, run_id: &str, room_id: &str, who: &str, kind: Kind, what: &str, work: impl Future<Output = std::result::Result<T, Why>>, came: impl Fn(&T) -> String) -> Result<std::result::Result<T, Why>> {
        let epoch = self.web_epoch.load(Ordering::SeqCst);
        let id = new_id("web");
        let no = self.tx(|c| {
            let no = problem(c, run_id)?;
            if no.is_none() {
                room::room_kind(c, run_id, room_id)?; // not for a deleted room
                c.execute("INSERT INTO web_log(run_id, id, room_id, agent_id, kind, what, at) VALUES (?1,?2,?3,?4,?5,?6,?7)", params![run_id, id, room_id, who, kind.as_str(), what, now_utc()])?;
            }
            Ok(no)
        })?;
        if let Some(why) = no {
            return Ok(Err(why.into()));
        }
        let switched_off = async {
            while self.web_epoch.load(Ordering::SeqCst) == epoch {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        let out = tokio::select! {
            biased;
            _ = switched_off => Err(OFF.to_string()),
            out = work => out,
        };
        let result = out.as_ref().map(&came).unwrap_or_else(|why| format!("Not read: {why}"));
        self.tx(|c| Ok(c.execute("UPDATE web_log SET result=?3 WHERE run_id=?1 AND id=?2", params![run_id, id, result])?))?;
        Ok(out)
    }

    /// Open a link the person is about to send. The page goes out with their message, like a text file.
    pub async fn read_link(&self, run_id: &str, room_id: &str, url: &str) -> Result<LinkRead> {
        if self.read(|c| room::room_kind(c, run_id, room_id))? == RoomKind::Story {
            return Err(CoreError::Invalid("pages can't be shared in Story rooms".into()));
        }
        let web = self.web();
        // What was typed, before anything is written down or sent.
        let url = web::check(url, &web.refuse).map_err(CoreError::Invalid)?.to_string();
        let page = self.fetch(run_id, room_id, HUMAN_ID, Kind::Link, &url, web.read(&url), came).await?.map_err(CoreError::Invalid)?;
        let source = Source::of(&url, &page, false);
        let a = self.tx(|c| attachments::store_page(c, run_id, room_id, HUMAN_ID, &source, &page.text))?;
        Ok(LinkRead { id: a.id, title: source.title, site: web::site(&page.url), chars: page.text.chars().count() as i64, cut: page.cut })
    }
}

/// Wikipedia allows ten requests a minute to a program that doesn't say who runs it. RoomLab doesn't, so
/// it keeps one in reserve and waits for its turn.
const A_MINUTE: usize = 9;
const MINUTE: Duration = Duration::from_secs(60);
const KEEP: usize = 30;

/// What was asked of Wikipedia lately, and the articles read, so the next question about the same thing
/// doesn't ask for them again.
#[derive(Default)]
pub(crate) struct Wikipedia {
    asked: VecDeque<Instant>,
    articles: VecDeque<(String, Page)>,
}

impl Wikipedia {
    /// Take the next turn. Or how long to wait for it.
    fn turn(&mut self, now: Instant) -> Option<Duration> {
        while self.asked.front().is_some_and(|t| now.duration_since(*t) >= MINUTE) {
            self.asked.pop_front();
        }
        if self.asked.len() >= A_MINUTE {
            return Some(MINUTE - now.duration_since(self.asked[0]));
        }
        self.asked.push_back(now);
        None
    }

    pub(crate) fn article(&self, title: &str) -> Option<Page> {
        self.articles.iter().find(|a| a.0 == title).map(|a| a.1.clone())
    }

    pub(crate) fn keep(&mut self, title: &str, page: &Page) {
        self.articles.retain(|a| a.0 != title);
        self.articles.push_back((title.into(), page.clone()));
        if self.articles.len() > KEEP {
            self.articles.pop_front();
        }
    }
}

impl Engine {
    /// Wait until Wikipedia may be asked again. `tell` gets the seconds left.
    pub(crate) async fn wikipedia_turn(&self, tell: &mut (dyn FnMut(u64) + Send)) {
        loop {
            let wait = self.wikipedia.lock().unwrap_or_else(|p| p.into_inner()).turn(Instant::now());
            let Some(left) = wait else { return };
            // Switched off meanwhile: no use waiting. The request itself will be refused.
            if !self.web_access().unwrap_or(false) {
                return;
            }
            tell(left.as_secs() + 1);
            tokio::time::sleep(left.min(Duration::from_secs(1))).await;
        }
    }
}

/// For the log: what a page turned out to be.
pub(crate) fn came(p: &Page) -> String {
    format!("“{}”, {} characters{}", p.title, p.text.chars().count(), if p.cut { ", and there was more" } else { "" })
}

/// Who looks things up in this room.
pub fn scout_in(conn: &Connection, run_id: &str, room_id: &str) -> Result<Option<String>> {
    for m in room::members(conn, run_id, room_id)? {
        if m.status == "ACTIVE" && agent::is_researcher(conn, run_id, &m.agent_id)? {
            return Ok(Some(m.agent_id));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_more_than_wikipedia_allows() {
        let (mut w, start) = (Wikipedia::default(), Instant::now());
        for i in 0..A_MINUTE as u64 {
            assert_eq!(w.turn(start + Duration::from_secs(i)), None);
        }
        assert_eq!(w.turn(start + Duration::from_secs(20)), Some(Duration::from_secs(40)));
        assert_eq!(w.turn(start + Duration::from_secs(60)), None);
        assert_eq!(w.turn(start + Duration::from_millis(60_500)), Some(Duration::from_millis(500)));
    }
}
