//! Scout with the real model and the real Wikipedia. Prints what it searched, read and said, to be judged
//! by eye. Needs a model server and the internet, so it only runs when asked:
//! ROOMLAB_REAL_URL=http://127.0.0.1:1234/v1 ROOMLAB_REAL_MODEL=... cargo test --test real_scout -- --ignored --nocapture
mod common;

use common::*;
use roomlab_core::contracts::*;

#[tokio::test]
#[ignore = "needs a real model and the internet"]
async fn scout_on_the_real_web() {
    let (Ok(url), Ok(model)) = (std::env::var("ROOMLAB_REAL_URL"), std::env::var("ROOMLAB_REAL_MODEL")) else { panic!("set ROOMLAB_REAL_URL and ROOMLAB_REAL_MODEL") };
    let env = engine();
    let e = &env.e;
    point_provider_at(e, &url, &model);
    e.update_settings(|s| s.provider.timeout_secs = 90).unwrap();
    let run = e.new_run("scout", None, SessionType::Sandbox, 1).unwrap();
    let room = e.create_open_chat(&run, "lab").unwrap();
    e.set_scout(&run, &room, true).unwrap();
    e.set_web_access(true).unwrap();
    let ask = |t: &str| e.post_human(&run, &room, t, AudienceScope::RoomMembers, vec![], vec![]).unwrap();
    let default = "how tall is the Eiffel Tower, and when was it finished?|I think Sydney is the capital of Australia. Is that right?|who won the 1998 FIFA World Cup final, and what was the score?|what did Ada Lovelace's Zorblax theorem prove?|should I call my sister back tonight?";
    for q in std::env::var("ROOMLAB_REAL_ASK").unwrap_or(default.into()).split('|') {
        let start = std::time::Instant::now();
        ask(&format!("@Scout {q}"));
        // Only Scout's own turn: what the others make of it doesn't matter here.
        let mut sink = |_d| {};
        e.process_next(&run, &mut sink).await.unwrap();
        let (id, text): (String, String) = e.read(|c| Ok(c.query_row("SELECT message_id, text FROM messages WHERE run_id=?1 AND author_id='scout' ORDER BY seq DESC LIMIT 1", [&run], |r| Ok((r.get(0)?, r.get(1)?)))?)).unwrap();
        println!("\nQ: {q}\nA ({:.1} s): {text}", start.elapsed().as_secs_f32());
        if let Some(r) = e.reply_receipt(&run, &id).unwrap().receipt {
            r.looked_up.iter().for_each(|l| println!("   {} {}: {}", l.kind, l.what, l.result));
        }
        e.tx(|c| Ok(c.execute("UPDATE jobs SET status='CANCELLED' WHERE run_id=?1 AND status='QUEUED'", [&run])?)).unwrap();
    }
}

/// An agent asks Scout by itself, and carries on with what it hears.
#[tokio::test]
#[ignore = "needs a real model and the internet"]
async fn an_agent_asks_scout() {
    let (Ok(url), Ok(model)) = (std::env::var("ROOMLAB_REAL_URL"), std::env::var("ROOMLAB_REAL_MODEL")) else { panic!("set ROOMLAB_REAL_URL and ROOMLAB_REAL_MODEL") };
    let env = engine();
    let e = &env.e;
    point_provider_at(e, &url, &model);
    e.update_settings(|s| (s.provider.timeout_secs, s.provider.thinking) = (90, ThinkingMode::Off)).unwrap();
    let run = e.new_run("scout", None, SessionType::Sandbox, 1).unwrap();
    let room = e.create_open_chat(&run, "lab").unwrap();
    e.set_scout(&run, &room, true).unwrap();
    e.set_web_access(true).unwrap();
    for q in ["@Agent-X find out how tall Ulm Minster is. Don't guess, get it looked up.", "Thanks! Is that taller than Cologne Cathedral?"] {
        e.post_human(&run, &room, q, AudienceScope::RoomMembers, vec![], vec![]).unwrap();
        for _ in 0..6 {
            if e.process_next(&run, &mut |_d| {}).await.unwrap().is_none() {
                break;
            }
        }
    }
    messages_text(e, &run, &room).iter().for_each(|(who, t)| println!("{who}: {t}\n"));
}

/// Real pages as links: ordinary ones are read, and those that can't be say why. An agent answers about one.
#[tokio::test]
#[ignore = "needs a real model and the internet"]
async fn real_links() {
    let (Ok(url), Ok(model)) = (std::env::var("ROOMLAB_REAL_URL"), std::env::var("ROOMLAB_REAL_MODEL")) else { panic!("set ROOMLAB_REAL_URL and ROOMLAB_REAL_MODEL") };
    let env = engine();
    let e = &env.e;
    point_provider_at(e, &url, &model);
    e.update_settings(|s| (s.provider.timeout_secs, s.provider.thinking) = (90, ThinkingMode::Off)).unwrap();
    let run = e.new_run("links", None, SessionType::Sandbox, 1).unwrap();
    let room = e.create_open_chat(&run, "lab").unwrap();
    e.set_web_access(true).unwrap();
    let mut first = None;
    for l in ["https://www.rust-lang.org/learn", "https://example.com/", "https://www.gutenberg.org/files/11/11-h/11-h.htm", "https://github.com/tauri-apps/tauri", "https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf", "https://example.com/not-there-at-all", "http://localhost:1234/v1/models"] {
        let start = std::time::Instant::now();
        match e.read_link(&run, &room, l).await {
            Ok(r) => {
                println!("READ {l} ({:.1} s): “{}”, {} characters, cut {}", start.elapsed().as_secs_f32(), r.title, r.chars, r.cut);
                first.get_or_insert(r.id);
            }
            Err(why) => println!("NOT READ {l}: {why}"),
        }
    }
    e.post_human(&run, &room, "@Agent-X https://www.rust-lang.org/learn - what does this page suggest a beginner starts with?", AudienceScope::RoomMembers, vec![], vec![first.unwrap()]).unwrap();
    e.process_next(&run, &mut |_d| {}).await.unwrap();
    messages_text(e, &run, &room).iter().for_each(|(who, t)| println!("{who}: {t}\n"));
}

/// The chat in which Gemma 4 E4B didn't know how to ask Scout, played again with the same requests.
#[tokio::test]
#[ignore = "needs a real model and the internet"]
async fn the_chat_that_went_wrong() {
    let (Ok(url), Ok(model)) = (std::env::var("ROOMLAB_REAL_URL"), std::env::var("ROOMLAB_REAL_MODEL")) else { panic!("set ROOMLAB_REAL_URL and ROOMLAB_REAL_MODEL") };
    let env = engine();
    let e = &env.e;
    point_provider_at(e, &url, &model);
    e.update_settings(|s| (s.provider.timeout_secs, s.provider.thinking) = (120, if std::env::var("THINK").is_ok() { ThinkingMode::On } else { ThinkingMode::Off })).unwrap();
    e.update_settings(|s| s.provider.reasoning_allowance_tokens = 8000).unwrap();
    let run = e.new_run("scout", None, SessionType::Sandbox, 1).unwrap();
    let room = e.create_open_chat(&run, "lab").unwrap();
    e.set_scout(&run, &room, std::env::var("NOSCOUT").is_err()).unwrap();
    e.set_web_access(true).unwrap();
    let default = "I think 'delightful absurdity' is intentional cognitive friction: a roadblock that leads to breakthroughs. What do you think?|i've just added a feature i want you to help me test, the Scout agent is a dedicated web search agent that you can query with \"@scout\" and it will search wikipedia for knowledge and relay what it finds back to the room|can you agents test the scout feature so I can see if it works when you ask it to search something for you?|@scout what is cognitive friction and how does it relate to creative problem-solving or learning?|@scout can you look up anisotropic filtering";
    for q in std::env::var("ROOMLAB_REAL_CHAT").unwrap_or(default.into()).split('|') {
        println!("\n== {q}");
        e.post_human(&run, &room, q, AudienceScope::RoomMembers, vec![], vec![]).unwrap();
        let start = std::time::Instant::now();
        for _ in 0..std::env::var("TURNS").ok().and_then(|t| t.parse().ok()).unwrap_or(4) {
            let from = messages_text(e, &run, &room).len();
            let Some(r) = e.process_next(&run, &mut |_d| {}).await.unwrap() else { break };
            println!("[{:.1} s] {} {}", start.elapsed().as_secs_f32(), r.agent_id, r.detail);
            for (who, t) in messages_text(e, &run, &room).split_off(from) {
                println!("  {who}: {t}");
            }
            let id: Option<String> = e.read(|c| Ok(c.query_row("SELECT message_id FROM messages WHERE run_id=?1 AND author_id=?2 ORDER BY seq DESC LIMIT 1", [&run, &r.agent_id], |r| r.get(0)).ok())).unwrap();
            if let Some(x) = id.filter(|_| messages_text(e, &run, &room).len() > from).and_then(|id| e.reply_receipt(&run, &id).unwrap().receipt) {
                x.looked_up.iter().for_each(|l| println!("      {} {}: {}", l.kind, l.what, l.result));
                x.sent.iter().skip(1).for_each(|s| println!("      + {}", s.why));
            }
        }
        e.tx(|c| Ok(c.execute("UPDATE jobs SET status='CANCELLED' WHERE run_id=?1 AND status='QUEUED'", [&run])?)).unwrap();
    }
}

/// After a chat like the person's, it goes quiet a few times. What do they look up, and what comes of it?
#[tokio::test]
#[ignore = "needs a real model and the internet"]
async fn quiet_moments() {
    let (Ok(url), Ok(model)) = (std::env::var("ROOMLAB_REAL_URL"), std::env::var("ROOMLAB_REAL_MODEL")) else { panic!("set ROOMLAB_REAL_URL and ROOMLAB_REAL_MODEL") };
    let env = engine();
    let e = &env.e;
    point_provider_at(e, &url, &model);
    e.update_settings(|s| (s.provider.timeout_secs, s.provider.thinking, s.provider.reasoning_allowance_tokens) = (120, ThinkingMode::Off, 8000)).unwrap();
    let run = e.new_run("quiet", None, SessionType::Sandbox, 1).unwrap();
    let room = e.create_open_chat(&run, "lab").unwrap();
    e.set_scout(&run, &room, true).unwrap();
    e.set_web_access(true).unwrap();
    change_room(e, &run, &room, |s| s.talk_length = TalkLength::UntilPaused);
    let start = std::time::Instant::now();
    let secs: u64 = std::env::var("SECS").ok().and_then(|t| t.parse().ok()).unwrap_or(100);
    let mut shown = 0;
    let mut turns = 0;
    for t in std::env::var("ROOMLAB_REAL_CHAT").unwrap_or("It's weird to think that you're running on silicon and electricity on my desk. If I pull the plug, does this conversation leave any trace?".into()).split('|') {
        e.post_human(&run, &room, t, AudienceScope::RoomMembers, vec![], vec![]).unwrap();
        while start.elapsed().as_secs() < secs {
            let r = e.process_next(&run, &mut |_d| {}).await.unwrap();
            let all = messages_text(e, &run, &room);
            for (who, t) in &all[shown..] {
                println!("  [{:.0} s] {who}: {t}", start.elapsed().as_secs_f32());
            }
            shown = all.len();
            turns += 1;
            // Only the first answer, then straight to the quiet moments.
            if r.is_none() || turns == 1 {
                e.tx(|c| Ok(c.execute("UPDATE jobs SET status='CANCELLED' WHERE run_id=?1 AND status='QUEUED'", [&run])?)).unwrap();
                if !e.offer_opener(&run, roomlab_core::ids::now_ms() + 46_000).unwrap() {
                    break;
                }
                println!("-- quiet");
            }
        }
    }
}

/// Which rows of a real table would Scout read? The pages are kept in ROOMLAB_PAGES, so that trying out needs no new requests.
#[tokio::test]
#[ignore = "needs the internet"]
async fn real_tables() {
    let w = roomlab_core::web::Web::default();
    let keep = std::path::PathBuf::from(std::env::var("ROOMLAB_PAGES").expect("a folder for the pages"));
    for (title, asked) in [
        ("List of tallest buildings", "what are the five tallest buildings in the world and how high are they?"),
        ("List of tallest buildings", "how tall is the Shanghai Tower?"),
        ("List of large language models", "which large language models came out in December 2026?"),
        ("List of large language models", "what are the latest models and how many parameters do they have?"),
        ("List of large language models", "how many parameters does GPT-3 have?"),
    ] {
        let file = keep.join(format!("{title}.txt"));
        if !file.exists() {
            let (a, t) = (w.wikipedia_article(title).await.unwrap(), w.wikipedia_tables(title).await.unwrap());
            std::fs::write(&file, format!("{}\n\n== Tables ==\n{}", a.text, t.text)).unwrap();
        }
        let text = std::fs::read_to_string(&file).unwrap();
        let b = roomlab_core::scout::Brief { asks: vec![asked.into()], today: "Friday, 1 January 2027".into(), ..Default::default() };
        let p = b.read(&text, 5000);
        println!("\n== {asked} ({} of {} characters)", p.chars().count(), text.chars().count());
        p.lines().for_each(|l| println!("  {}", l.chars().take(170).collect::<String>()));
    }
}

/// A copy of somebody's data (ROOMLAB_COPY), in which the notebooks had stopped: do they catch up?
#[tokio::test]
#[ignore = "needs a real model and a copy of a data folder"]
async fn notebooks_catch_up() {
    let (Ok(url), Ok(model), Ok(copy)) = (std::env::var("ROOMLAB_REAL_URL"), std::env::var("ROOMLAB_REAL_MODEL"), std::env::var("ROOMLAB_COPY")) else { panic!("set ROOMLAB_REAL_URL, ROOMLAB_REAL_MODEL and ROOMLAB_COPY") };
    let e = roomlab_core::Engine::open_temp(std::path::Path::new(&copy)).unwrap();
    point_provider_at(&e, &url, &model);
    let run: String = e.read(|c| Ok(c.query_row("SELECT run_id FROM jobs ORDER BY enqueued_wall_ms DESC LIMIT 1", [], |r| r.get(0))?)).unwrap();
    let last: i64 = count(&e, "SELECT MAX(MAX(enqueued_wall_ms, COALESCE(finished_wall_ms,0))) FROM jobs WHERE run_id=?1", &run);
    let start = std::time::Instant::now();
    while let Some(r) = e.review_memory(&run, last + 6 * 60_000, 0).await.unwrap() {
        println!("[{:.0} s] {} {} in {}", start.elapsed().as_secs_f32(), r.agent_id, r.detail, r.room_id);
    }
    println!("done after {:.0} s", start.elapsed().as_secs_f32());
}

/// Agents left talking among themselves: who speaks, who listens, and in which order.
#[tokio::test]
#[ignore = "needs a real model"]
async fn who_talks_and_who_listens() {
    let (Ok(url), Ok(model)) = (std::env::var("ROOMLAB_REAL_URL"), std::env::var("ROOMLAB_REAL_MODEL")) else { panic!("set ROOMLAB_REAL_URL and ROOMLAB_REAL_MODEL") };
    let env = engine();
    let e = &env.e;
    point_provider_at(e, &url, &model);
    e.update_settings(|s| (s.provider.timeout_secs, s.provider.thinking) = (120, ThinkingMode::Off)).unwrap();
    let run = e.new_run("order", None, SessionType::Sandbox, std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1)).unwrap();
    let room = e.create_open_chat(&run, "lab").unwrap();
    change_room(e, &run, &room, |s| (s.talk_length, s.memory_card) = (TalkLength::UntilPaused, false));
    let q = std::env::var("ROOMLAB_REAL_CHAT").unwrap_or("what makes a place feel like home? talk among yourselves for a bit, i'm making coffee".into());
    e.post_human(&run, &room, &q, AudienceScope::RoomMembers, vec![], vec![]).unwrap();
    let start = std::time::Instant::now();
    let secs = std::env::var("SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(55);
    let mut order = String::new();
    while start.elapsed().as_secs() < secs {
        let from = messages_text(e, &run, &room).len();
        let Some(r) = e.process_next(&run, &mut |_d| {}).await.unwrap() else {
            order.push('|');
            if !e.offer_opener(&run, roomlab_core::ids::now_ms() + 91_000).unwrap() {
                break;
            }
            continue;
        };
        let said = messages_text(e, &run, &room).split_off(from);
        let c = r.agent_id.chars().last().unwrap_or('?');
        order.push(if said.is_empty() { c } else { c.to_ascii_uppercase() });
        println!("[{:.0} s] {} {}", start.elapsed().as_secs_f32(), r.agent_id, said.first().map_or("…listens", |s| s.1.as_str()).replace('\n', " "));
    }
    println!("order (small = listened): {order}");
}
