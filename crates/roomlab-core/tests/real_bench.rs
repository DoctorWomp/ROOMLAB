//! Runs the test bench against a real local model. Not part of the normal suite:
//! BENCH_MODEL=<id> BENCH_SET=MEMORY BENCH_OUT=<dir> cargo test --release --test real_bench -- --ignored --nocapture
//! Optional: BENCH_URL, BENCH_SETTING, BENCH_OTHER, BENCH_AGENTS, BENCH_REPEATS, BENCH_THINKING, BENCH_PARALLEL.
use roomlab_core::bench::{self, Plan};
use roomlab_core::contracts::*;
use roomlab_core::settings::DataPaths;
use std::sync::atomic::AtomicBool;

fn var(k: &str, otherwise: &str) -> String {
    std::env::var(k).unwrap_or(otherwise.into())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real model"]
async fn measure() {
    let model = std::env::var("BENCH_MODEL").expect("BENCH_MODEL");
    let out = std::path::PathBuf::from(var("BENCH_OUT", "."));
    let provider: ProviderConfig = {
        let mut p = roomlab_core::settings::Settings::default().provider;
        p.provider_kind = ProviderKind::LocalConnected;
        p.base_url = var("BENCH_URL", "http://127.0.0.1:1234/v1");
        p.model_id = Some(model);
        p.thinking = if var("BENCH_THINKING", "OFF") == "ON" { ThinkingMode::On } else { ThinkingMode::Off };
        p.parallel_replies = var("BENCH_PARALLEL", "1").parse().unwrap();
        p
    };
    let plan: Plan = serde_json::from_value(serde_json::json!({
        "set": var("BENCH_SET", "MEMORY"), "setting": var("BENCH_SETTING", "NONE"), "agents": var("BENCH_AGENTS", "1").parse::<usize>().unwrap(),
        "repeats": var("BENCH_REPEATS", "1").parse::<usize>().unwrap(), "other_model": std::env::var("BENCH_OTHER").ok(),
    }))
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let paths = DataPaths::at(dir.path(), false, None).unwrap();
    let began = std::time::Instant::now();
    let s = bench::plan(&paths, plan, &provider, true).unwrap();
    let id = s.id.clone();
    let s = bench::run(&paths, s, provider, None, &AtomicBool::new(false), &|n| println!("{n} rooms after {} s", began.elapsed().as_secs())).await.unwrap();
    println!("{} of {} rooms in {} s, {:?} {:?}", s.trials.len(), s.total, began.elapsed().as_secs(), s.status, s.why);
    let s = bench::reveal(&paths, &id, None).unwrap();
    std::fs::write(out.join(format!("{}-{}.md", s.plan.set, id)), bench::report(&s).unwrap()).unwrap();
    println!("{}", bench::report(&s).unwrap());
}
