//! Speed and quality with thinking on and off, on a real model. Not part of the normal test run:
//!   ROOMLAB_REAL_BASE_URL=http://127.0.0.1:1234/v1 ROOMLAB_REAL_MODEL=<id> [ROOMLAB_REPEATS=2]
//!   cargo test -p roomlab-core --test compare_thinking -- --ignored --nocapture --test-threads 1
//! Each question goes to a fresh agent in a fresh room, through RoomLab's normal prompt. Times run from
//! sending the question to the delivered answer. Only delivered answers count, never finished turns.
//! Grading is by matching words, so replies marked CHECK need a person to read them.
mod common;

use std::time::Instant;

use common::*;
use roomlab_core::contracts::*;
use roomlab_core::runner::DraftUpdate;
use roomlab_core::Engine;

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
    ("Which day has the tallest bar, and what do all five bars add up to?", Some("chart.png"), &[&["thursday"], &["76"]]),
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

fn median(v: &[i64]) -> i64 {
    let mut v = v.to_vec();
    v.sort();
    match v.len() {
        0 => -1,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2,
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Grade {
    Right,
    Wrong,
    /// Contains the answer, but also something that could contradict it.
    Check,
}

/// Other answers someone might give; seeing one next to the right answer needs a person.
const RIVALS: &[&str] = &[
    "not", "isn't", "north", "south", "west", "bo", "cy", "di", "monday", "tuesday", "wednesday", "friday", "saturday", "sunday", "two", "three", "four", "five", "eight",
];

fn grade(q: &str, reply: &str, want: &[&[&str]]) -> Grade {
    let (q, low) = (q.to_lowercase(), reply.to_lowercase());
    // Whole words only: "16" doesn't contain the answer "6".
    let has = |text: &str, w: &str| {
        text.match_indices(w).any(|(i, _)| {
            let before = text[..i].chars().next_back();
            let mut after = text[i + w.len()..].chars();
            let (a, b) = (after.next(), after.next());
            !before.is_some_and(|c| c.is_alphanumeric()) && !a.is_some_and(char::is_alphanumeric) && !(a == Some('.') && b.is_some_and(|c| c.is_ascii_digit()))
        })
    };
    if !want.iter().all(|any| any.iter().any(|w| has(&low, w))) {
        return Grade::Wrong;
    }
    let accepted = |w: &str| want.iter().any(|any| any.iter().any(|a| has(a, w)));
    let rival_word = RIVALS.iter().any(|w| has(&low, w) && !accepted(w) && !(has(&q, w) && w.parse::<i64>().is_ok()));
    let numbers = low.split(|c: char| !c.is_ascii_digit() && c != '.').map(|n| n.trim_matches('.')).filter(|n| !n.is_empty());
    let rival_number = numbers.into_iter().any(|n| !accepted(n) && !has(&q, n) && !want.iter().any(|any| any.iter().any(|a| a.contains(n))));
    if rival_word || rival_number { Grade::Check } else { Grade::Right }
}

#[test]
fn grading_reads_whole_answers() {
    let six: &[&[&str]] = &[&["6", "six"]];
    let (q439, r) = ("What is 17 times 23, plus 48?", "How many times does the letter r appear?");
    let ann = "Ann is older than Bo. Cy is younger than Bo. Di is older than Ann. Who is second oldest?";
    for (q, reply, want, grade_wanted) in [
        (q439, "It's 439.", &[&["439"][..]][..], Grade::Right),
        (q439, "It is not 439.", &[&["439"]], Grade::Check),
        (q439, "4390", &[&["439"]], Grade::Wrong),
        (r, "It appears 16 times.", six, Grade::Wrong),
        (r, "Six times.", six, Grade::Right),
        (r, "5 times, or maybe 6.", six, Grade::Check),
        (ann, "Ann is oldest, so Di is second.", &[&["ann"]], Grade::Check),
        (ann, "Ann.", &[&["ann"]], Grade::Right),
        (ann, "Di is second.", &[&["ann"]], Grade::Wrong),
        ("Which way?", "You face west, not east.", &[&["east"]], Grade::Check),
        ("When does it end?", "It ends at 4:25 pm.", &[&["4:25"]], Grade::Right),
        ("How much?", "The ball costs $0.05.", &[&["0.05"]], Grade::Right),
        (r, "(no reply)", six, Grade::Wrong),
        // Real replies from Gemma, judged by hand. The first one was once marked wrong by a faulty answer key.
        (QUESTIONS[10].0, "Thursday is the tallest (23), and the total sum is 76.", QUESTIONS[10].2, Grade::Check),
        (QUESTIONS[10].0, "Thursday has the tallest bar, and they add up to 76.", QUESTIONS[10].2, Grade::Right),
        (QUESTIONS[11].0, "There are 6 red circles.", QUESTIONS[11].2, Grade::Wrong),
        (QUESTIONS[12].0, "One muffin costs approximately 2.95.", QUESTIONS[12].2, Grade::Right),
        (QUESTIONS[13].0, "Red, green, blue, yellow, and purple.", QUESTIONS[13].2, Grade::Right),
    ] {
        assert_eq!(grade(q, reply, want), grade_wanted, "{reply}");
    }
    assert_eq!((median(&[3, 1, 2]), median(&[4, 1, 2, 3]), median(&[])), (2, 2, -1));
}

/// Agents whose answer to `question` everyone in the room received.
fn answered(e: &Engine, run: &str, question: &MessageRecord) -> Vec<String> {
    e.read(|c| {
        let mut st = c.prepare(
            "SELECT DISTINCT m.author_id FROM messages m JOIN events e ON e.run_id=m.run_id AND e.event_id=m.source_event_id
             WHERE m.run_id=?1 AND m.author_kind='AGENT' AND m.visibility='ROOM_MEMBERS' AND EXISTS (SELECT 1 FROM json_each(e.parent_event_ids_json) p WHERE p.value=?2)",
        )?;
        let v = st.query_map([run, &question.source_event_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(v)
    })
    .unwrap()
}

#[tokio::test]
#[ignore]
async fn speed_and_quality() {
    let repeats: usize = std::env::var("ROOMLAB_REPEATS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    // Optional: only questions containing this text.
    let only = std::env::var("ROOMLAB_ONLY").ok();
    let asked: Vec<&Q> = QUESTIONS.iter().filter(|q| only.as_ref().is_none_or(|o| q.0.contains(o.as_str()))).collect();
    assert!(!asked.is_empty(), "no question matches");
    // [off, on][text, pictures]
    let mut grades = [[vec![], vec![]], [vec![], vec![]]];
    let mut times = [[vec![], vec![]], [vec![], vec![]]];
    let mut modes = [ThinkingMode::Off, ThinkingMode::On];
    for round in 0..repeats {
        for (n, (q, pic, want)) in asked.iter().enumerate() {
            // Take turns going first, so neither mode always gets the warmed-up server.
            modes.sort_by_key(|m| (*m == ThinkingMode::On) == ((round + n) % 2 == 0));
            for thinking in modes {
                let (env, run, room) = setup(&[("ada", "Ada")], thinking, 1);
                let atts = pic.map(|p| {
                    let bytes = std::fs::read(format!("{}/tests/fixtures/{p}", env!("CARGO_MANIFEST_DIR"))).unwrap();
                    env.e.tx(|c| roomlab_core::attachments::store(c, &env.e.paths.attachments, &run, &room, "human_01", "picture.png", &bytes)).unwrap().id
                });
                let t = Instant::now();
                env.e.post_human(&run, &room, &format!("@Ada {q}"), AudienceScope::RoomMembers, vec![], atts.into_iter().collect()).unwrap();
                drain(&env.e, &run).await;
                let ms = t.elapsed().as_millis() as i64;
                // A server that is down says nothing about the model. Stop, so its silence isn't counted.
                assert_eq!(count(&env.e, "SELECT COUNT(*) FROM events WHERE run_id=?1 AND event_type='INFERENCE_FAILED'", &run), 0, "the model server failed; this run is not valid");
                let reply = env.e.read(|c| roomlab_core::comms::list_messages(c, &run, &room, None, 50)).unwrap().into_iter().find(|m| m.record.author_id == "ada");
                let (m, k) = ((thinking == ThinkingMode::On) as usize, pic.is_some() as usize);
                let text = reply.as_ref().map(|r| r.record.text.replace('\n', " "));
                let g = text.as_ref().map(|t| grade(q, t, want));
                grades[m][k].push(g);
                if g.is_some() {
                    times[m][k].push(ms);
                } else {
                    // Say why, so a refused or silent turn isn't mistaken for a wrong answer.
                    env.e.read(|c| {
                        let mut st = c.prepare("SELECT event_type || ' ' || payload_json FROM events WHERE run_id=?1 AND event_type IN ('ACTION_REJECTED','ACTION_EXECUTED','JOB_FINISHED','INFERENCE_FAILED') ORDER BY seq")?;
                        let v = st.query_map([&run], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
                        v.iter().for_each(|e| println!("      {}", e.chars().take(700).collect::<String>()));
                        Ok(())
                    }).unwrap();
                }
                let used = reply.and_then(|r| r.made).map(|m| m.thinking);
                println!("{thinking:?} (used {used:?}) {} {ms:>6} ms  {q}  =>  {}", g.map(|g| format!("{g:?}").to_uppercase()).unwrap_or("NO REPLY".into()), text.unwrap_or_default());
            }
        }
    }
    for (m, mode) in ["Off", "On"].iter().enumerate() {
        for (k, kind) in ["text", "pictures"].iter().enumerate() {
            let g = &grades[m][k];
            let n = |w: Option<Grade>| g.iter().filter(|x| **x == w).count();
            println!(
                "== thinking {mode}, {kind}: {} asked, {} right, {} to check by hand, {} wrong, {} without a reply; median {} ms, slowest {} ms",
                g.len(), n(Some(Grade::Right)), n(Some(Grade::Check)), n(Some(Grade::Wrong)), n(None), median(&times[m][k]), times[m][k].iter().max().unwrap_or(&-1)
            );
        }
    }
}

#[tokio::test]
#[ignore]
async fn several_agents() {
    let names = [("ada", "Ada"), ("bo", "Bo"), ("cy", "Cy"), ("di", "Di")];
    let repeats: usize = std::env::var("ROOMLAB_REPEATS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    let mut missing = 0;
    for thinking in [ThinkingMode::Off, ThinkingMode::On] {
        for parallel in [1, 2, 4] {
            let mut times = vec![];
            for _ in 0..repeats {
                let (env, run, room) = setup(&names, thinking, parallel);
                let q = env.e.post_human(&run, &room, "@Ada @Bo @Cy @Di in two sentences: what makes a good teammate?", AudienceScope::RoomMembers, vec![], vec![]).unwrap().record;
                let t = Instant::now();
                let work = |n: u32| {
                    let (e, run, q) = (&env.e, &run, &q);
                    async move {
                        let mut sink = |_: DraftUpdate| {};
                        let mut last = 0;
                        // Agents may answer each other afterwards. Stop once everyone has answered the
                        // question, or nobody is going to any more.
                        while answered(e, run, q).len() < 4 {
                            let before = answered(e, run, q).len();
                            match e.process_model(n, run, &mut sink).await.unwrap() {
                                Some(r) => assert_ne!(r.outcome, "FAILED", "{}", r.detail),
                                None if count(e, "SELECT COUNT(*) FROM jobs WHERE run_id=?1 AND status IN ('QUEUED','RUNNING') AND priority<=1", run) == 0 => break,
                                None => tokio::time::sleep(std::time::Duration::from_millis(5)).await,
                            }
                            if answered(e, run, q).len() > before {
                                last = t.elapsed().as_millis() as i64;
                            }
                        }
                        last
                    }
                };
                let (a, b, c, d) = tokio::join!(work(0), work(1), work(2), work(3));
                let who = answered(&env.e, &run, &q);
                if who.len() == 4 {
                    times.push(a.max(b).max(c).max(d));
                } else {
                    missing += 1;
                    println!("   INVALID SAMPLE: only {who:?} answered");
                }
            }
            println!("== thinking {thinking:?}, {parallel} at once: all four answered in {times:?} ms, median {}", median(&times));
        }
    }
    assert_eq!(missing, 0, "samples where someone didn't answer don't count");
}
