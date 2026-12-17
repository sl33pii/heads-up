mod bench;
mod crash;
mod item;
mod jsonl_store;
mod log_model;
mod model;
mod rng;
mod scenarios;
mod sqlite_store;
mod state_model;
mod store;
mod torn;

use jsonl_store::JsonlStore;
use sqlite_store::SqliteStore;
use std::path::Path;

const KILLS: usize = 250;

fn torn_cases(kind: &str) -> Vec<torn::Config> {
    let case = |label, suffix, close_first, tail_only, zero_pad, must_survive| torn::Config {
        label,
        suffix,
        close_first,
        tail_only,
        zero_pad,
        must_survive,
    };
    match kind {
        "jsonl" => vec![
            case("cut inside the last 4 KB", "", false, true, false, true),
            case("cut inside the last 4 KB, zeros after", "", false, true, true, true),
            case("cut anywhere", "", false, false, false, true),
        ],
        _ => vec![
            case("-wal cut inside the last 4 KB", "-wal", false, true, false, true),
            case("-wal cut inside the last 4 KB, zeros after", "-wal", false, true, true, true),
            case("-wal cut anywhere", "-wal", false, false, false, true),
            case("db cut inside the last 4 KB (after close)", "", true, true, false, false),
            case("db cut anywhere (after close)", "", true, false, false, false),
        ],
    }
}

fn storage(which: &str) {
    if which == "crash" || which == "storage" || which == "all" {
        crash::run::<JsonlStore>("jsonl", KILLS);
        crash::run::<SqliteStore>("sqlite", KILLS);
    }
    if which == "torn" || which == "storage" || which == "all" {
        torn::run::<JsonlStore>("jsonl", "log.jsonl", &torn_cases("jsonl"));
        torn::run::<SqliteStore>("sqlite", "log.db", &torn_cases("sqlite"));
    }
    if which == "latency" || which == "storage" || which == "all" {
        println!("\n-- latency and reads, 10000 entries");
        bench::floor();
        bench::run::<JsonlStore>("jsonl", "log.jsonl");
        bench::run::<SqliteStore>("sqlite", "log.db");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let which = args.get(1).map(String::as_str).unwrap_or("all");
    match which {
        "crash-child" => {
            let path = Path::new(&args[3]);
            if args[2] == "jsonl" {
                crash::child::<JsonlStore>(path)
            } else {
                crash::child::<SqliteStore>(path)
            }
        }
        "offline" | "conflict" | "duplicates" | "reply" => scenarios::run_all(which),
        "replaces" => scenarios::replaces(),
        "decisions" => scenarios::decisions(),
        "crash" | "torn" | "latency" | "storage" => storage(which),
        "models" => {
            scenarios::run_all("all");
            scenarios::replaces();
            scenarios::decisions();
        }
        "all" => {
            scenarios::run_all("all");
            scenarios::replaces();
            scenarios::decisions();
            storage("all");
        }
        other => {
            eprintln!("unknown scenario {other}");
            std::process::exit(2);
        }
    }
    let failures = model::FAILURES.load(std::sync::atomic::Ordering::SeqCst);
    println!("\nfailed checks: {failures}");
    std::process::exit(if failures == 0 { 0 } else { 1 });
}
