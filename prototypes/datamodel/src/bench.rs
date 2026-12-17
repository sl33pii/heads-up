use crate::store::{payload, scratch, LogStore};
use std::fs::OpenOptions;
use std::io::Write;
use std::time::{Duration, Instant};

const APPENDS: u64 = 10_000;

fn micros(d: Duration) -> f64 {
    d.as_secs_f64() * 1e6
}

fn percentile(sorted: &[Duration], p: f64) -> f64 {
    micros(sorted[((sorted.len() as f64 * p) as usize).min(sorted.len() - 1)])
}

fn median_of(mut runs: Vec<Duration>) -> f64 {
    runs.sort();
    micros(runs[runs.len() / 2])
}

pub fn floor() {
    let dir = scratch("floor");
    let mut file = OpenOptions::new().create(true).append(true).open(dir.join("floor")).unwrap();
    let line = [b'x'; 300];
    let mut times = Vec::new();
    for _ in 0..2000 {
        let start = Instant::now();
        file.write_all(&line).unwrap();
        file.sync_data().unwrap();
        times.push(start.elapsed());
    }
    times.sort();
    println!(
        "  floor, 300 bytes appended to a bare file plus fdatasync, 2000 times: median {:.0} us, p99 {:.0} us",
        percentile(&times, 0.5),
        percentile(&times, 0.99)
    );
}

pub fn run<S: LogStore>(kind: &str, base: &str) {
    let dir = scratch(&format!("bench-{kind}"));
    let path = dir.join(base);
    let mut store = S::open(&path).unwrap();
    let mut times = Vec::with_capacity(APPENDS as usize);
    let start = Instant::now();
    for seq in 1..=APPENDS {
        let begin = Instant::now();
        store.append(&payload(seq)).unwrap();
        times.push(begin.elapsed());
    }
    let total = start.elapsed();
    times.sort();
    println!(
        "  {kind:<7} append (acknowledged after fsync), {APPENDS} entries: median {:.0} us, p99 {:.0} us, max {:.0} us, {:.0} appends/s",
        percentile(&times, 0.5),
        percentile(&times, 0.99),
        micros(*times.last().unwrap()),
        APPENDS as f64 / total.as_secs_f64()
    );
    let after_9000 = (0..15).map(|_| time(|| store.read_after(9000).unwrap().len())).collect();
    let all = (0..15).map(|_| time(|| store.read_after(0).unwrap().len())).collect();
    println!(
        "  {kind:<7} read after seq 9000 (1000 entries): median {:.0} us; read everything (10000 entries): median {:.0} us",
        median_of(after_9000),
        median_of(all)
    );
    drop(store);
    let reopen = (0..5).map(|_| time(|| S::open(&path).map(|s| s.last_seq()).unwrap())).collect();
    println!("  {kind:<7} reopen with {APPENDS} entries: median {:.0} us", median_of(reopen));
    let size: u64 = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).sum();
    println!("  {kind:<7} bytes on disk: {size} ({} per entry)", size / APPENDS);
}

fn time<T>(work: impl FnOnce() -> T) -> Duration {
    let start = Instant::now();
    let result = work();
    std::hint::black_box(result);
    start.elapsed()
}
