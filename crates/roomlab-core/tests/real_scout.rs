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
    e.set_scout(&run, &room, true).unwrap();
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
            let id: Option<String> = e.read(|c| Ok(c.query_row("SELECT MAX(message_id) FROM messages WHERE run_id=?1 AND author_id='scout' AND seq=(SELECT MAX(seq) FROM messages WHERE run_id=?1 AND author_id='scout')", [&run], |r| r.get(0))?)).unwrap();
            if let (true, Some(id)) = (r.agent_id == "scout", id) {
                if let Some(x) = e.reply_receipt(&run, &id).unwrap().receipt {
                    x.looked_up.iter().for_each(|l| println!("      {} {}: {}", l.kind, l.what, l.result));
                }
            }
        }
        e.tx(|c| Ok(c.execute("UPDATE jobs SET status='CANCELLED' WHERE run_id=?1 AND status='QUEUED'", [&run])?)).unwrap();
    }
}
