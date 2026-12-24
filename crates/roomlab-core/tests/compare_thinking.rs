//! Speed and quality with thinking on and off, on a real model. Not part of the normal test run:
//!   ROOMLAB_REAL_BASE_URL=http://127.0.0.1:1234/v1 ROOMLAB_REAL_MODEL=<id> [ROOMLAB_REPEATS=2]
//!   cargo test -p roomlab-core --test compare_thinking -- --ignored --nocapture --test-threads 1
//! Each question goes to a fresh agent in a fresh room, through RoomLab's normal prompt.
mod common;

use std::time::Instant;

use common::*;
use roomlab_core::contracts::*;
use roomlab_core::runner::DraftUpdate;

/// Question, picture, and what a right answer must contain: all groups, any option within a group.
type Q = (&'static str, Option<&'static str>, &'static [&'static [&'static str]]);

const QUESTIONS: &[Q] = &[
    ("What is 17 times 23, plus 48?", None, &[&["439"]]),
    ("A bat and a ball cost $1.10 together. The bat costs $1 more than the ball. How much is the ball?", None, &[&["0.05", "5 cents", "five cents", "5¢"]]),
    ("5 machines make 5 widgets in 5 minutes. How long do 100 machines need for 100 widgets?", None, &[&["5 minutes", "five minutes"]]),
    ("Sally has 3 brothers. Each brother has 2 sisters. How many sisters does Sally have?", None, &[&["one sister", "1 sister", "has one", "has 1", "just one", "only one"]]),
    ("How many times does the letter r appear in \"strawberry raspberry\"?", None, &[&["6", "six"]]),
    ("I face north, turn right, turn right again, then turn left. Which way am I facing?", None, &[&["east"]]),
    ("A meeting starts at 2:50 pm and lasts 95 minutes. When does it end?", None, &[&["4:25"]]),
    ("Spell the word \"planet\" backwards.", None, &[&["tenalp", "t-e-n-a-l-p"]]),
    ("Ann is older than Bo. Cy is younger than Bo. Di is older than Ann. Who is second oldest?", None, &[&["ann"]]),
    ("Today is Tuesday. What day of the week is it 100 days from now?", None, &[&["thursday"]]),
    ("Which day has the tallest bar, and what do all five bars add up to?", Some("chart.png"), &[&["thu"], &["76"]]),
    ("How many red circles are there?", Some("dots.png"), &[&["7", "seven"]]),
    ("Going by this receipt, what does one muffin cost?", Some("receipt.png"), &[&["2.95"]]),
    ("List the colours of the stripes from left to right.", Some("stripes.png"), &[&["red, green, blue, yellow, purple", "red, green, blue, yellow, and purple", "red, green, blue, yellow, violet", "red, green, blue, yellow, and violet"]]),
];

fn setup(names: &[(&str, &str)], thinking: ThinkingMode, parallel: u32) -> (TestEnv, String, String) {
    let (Ok(base), Ok(model)) = (std::env::var("ROOMLAB_REAL_BASE_URL"), std::env::var("ROOMLAB_REAL_MODEL")) else {
        panic!("BLOCKED: set ROOMLAB_REAL_BASE_URL and ROOMLAB_REAL_MODEL");
    };
    let env = engine();
    let (run, room) = sandbox(&env);
    env.e.tx(|c| {
        for a in ["lumen", "moth", "sable"] {
            roomlab_core::room::remove_member(c, &run, &room, a)?;
        }
        Ok(())
    }).unwrap();
    for (id, name) in names {
        add_model_agent(&env.e, &run, &room, id, name);
    }
    point_provider_at(&env.e, &base, &model);
    env.e.update_settings(|s| {
        s.provider.timeout_secs = 300;
        s.provider.reasoning_allowance_tokens = 1500;
        s.provider.thinking = thinking;
        s.provider.parallel_replies = parallel;
    }).unwrap();
    (env, run, room)
}

fn median(v: &mut [i64]) -> i64 {
    v.sort();
    v.get(v.len() / 2).copied().unwrap_or(-1)
}

#[tokio::test]
#[ignore]
async fn speed_and_quality() {
    let repeats: usize = std::env::var("ROOMLAB_REPEATS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    // Optional: only questions containing this text.
    let only = std::env::var("ROOMLAB_ONLY").ok();
    for thinking in [ThinkingMode::Off, ThinkingMode::On] {
        let (mut right, mut ms, mut hidden) = ([0; 2], [vec![], vec![]], 0);
        for (q, pic, want) in QUESTIONS.iter().filter(|q| only.as_ref().is_none_or(|o| q.0.contains(o.as_str()))) {
            for _ in 0..repeats {
                let (env, run, room) = setup(&[("ada", "Ada")], thinking, 1);
                let atts = pic.map(|p| {
                    let bytes = std::fs::read(format!("{}/tests/fixtures/{p}", env!("CARGO_MANIFEST_DIR"))).unwrap();
                    env.e.tx(|c| roomlab_core::attachments::store(c, &env.e.paths.attachments, &run, &room, "human_01", "picture.png", &bytes)).unwrap().id
                });
                env.e.post_human(&run, &room, &format!("@Ada {q}"), AudienceScope::RoomMembers, vec![], atts.into_iter().collect()).unwrap();
                drain(&env.e, &run).await;
                let reply = env.e.read(|c| roomlab_core::comms::list_messages(c, &run, &room, None, 50)).unwrap().into_iter().find(|m| m.record.author_id == "ada");
                let text = reply.as_ref().map(|m| m.record.text.clone()).unwrap_or_else(|| "(no reply)".into());
                let made = reply.and_then(|m| m.made);
                let low = text.to_lowercase();
                let ok = want.iter().all(|any| any.iter().any(|w| low.contains(w)));
                let k = pic.is_some() as usize;
                right[k] += ok as i32;
                ms[k].extend(made.as_ref().map(|m| m.ms));
                hidden += made.as_ref().and_then(|m| m.thinking_tokens).unwrap_or(0);
                if text == "(no reply)" {
                    // Say why, so a refused or silent turn isn't mistaken for a wrong answer.
                    env.e.read(|c| {
                        let mut st = c.prepare("SELECT event_type || ' ' || payload_json FROM events WHERE run_id=?1 AND event_type IN ('ACTION_REJECTED','ACTION_EXECUTED','JOB_FINISHED','INFERENCE_FAILED') ORDER BY seq DESC LIMIT 8")?;
                        let mut v = st.query_map([&run], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
                        v.reverse();
                        v.iter().for_each(|e| println!("      {}", e.chars().take(700).collect::<String>()));
                        Ok(())
                    }).unwrap();
                }
                println!("{thinking:?} {} {:>6} ms  {q}  =>  {}", if ok { "right" } else { "WRONG" }, made.map(|m| m.ms).unwrap_or(-1), text.replace('\n', " "));
            }
        }
        for (k, name) in ["text", "pictures"].iter().enumerate() {
            let n = QUESTIONS.iter().filter(|q| q.1.is_some() as usize == k).count() * repeats;
            println!("== thinking {thinking:?}, {name}: {}/{n} right, median {} ms, slowest {} ms", right[k], median(&mut ms[k].clone()), ms[k].iter().max().unwrap_or(&-1));
        }
        println!("== thinking {thinking:?}: {hidden} thinking tokens reported");
    }
}

#[tokio::test]
#[ignore]
async fn several_agents() {
    let names = [("ada", "Ada"), ("bo", "Bo"), ("cy", "Cy"), ("di", "Di")];
    for thinking in [ThinkingMode::Off, ThinkingMode::On] {
        for parallel in [1, 2, 3, 4] {
            let (env, run, room) = setup(&names, thinking, parallel);
            env.e.post_human(&run, &room, "@Ada @Bo @Cy @Di in two sentences: what makes a good teammate?", AudienceScope::RoomMembers, vec![], vec![]).unwrap();
            let t = Instant::now();
            let work = |n: u32| {
                let (e, run) = (&env.e, &run);
                async move {
                    let mut sink = |_: DraftUpdate| {};
                    let mut last = 0;
                    // Agents may answer each other; time the first four replies only.
                    while let Some(r) = e.process_model(n, run, &mut sink).await.unwrap() {
                        assert_ne!(r.outcome, "FAILED", "{}", r.detail);
                        last = t.elapsed().as_millis();
                        if count(e, "SELECT COUNT(DISTINCT agent_id) FROM jobs WHERE run_id=?1 AND status IN ('DONE','RUNNING')", run) >= 4 {
                            break;
                        }
                    }
                    last
                }
            };
            let (a, b, c, d) = tokio::join!(work(0), work(1), work(2), work(3));
            println!("== thinking {thinking:?}, {parallel} at once: four replies in {} ms", a.max(b).max(c).max(d));
        }
    }
}
