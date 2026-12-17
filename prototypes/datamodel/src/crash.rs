use crate::model::check;
use crate::rng::Rng;
use crate::store::{payload, scratch, verify_log, LogStore};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

pub fn child<S: LogStore>(path: &Path) {
    let mut store = S::open(path).unwrap();
    loop {
        let seq = store.append(&payload(store.last_seq() + 1)).unwrap();
        println!("{seq}");
    }
}

pub fn run<S: LogStore>(kind: &str, kills: usize) {
    println!("\n-- crash test, {kind}: {kills} SIGKILLs of a child that appends as fast as it can");
    let dir = scratch(&format!("crash-{kind}"));
    let path = dir.join("log");
    let exe = std::env::current_exe().unwrap();
    let mut rng = Rng::new(99);
    let (mut acked_total, mut silent_runs, mut unacked_present) = (0u64, 0, 0u64);
    let (mut lost, mut corrupt, mut gaps, mut open_failed, mut check_failed) = (0, 0, 0, 0, 0);
    let (mut repairs, mut repaired_bytes) = (0, 0);
    let mut previous = 0u64;
    for _ in 0..kills {
        let mut process = Command::new(&exe)
            .args(["crash-child", kind])
            .arg(&path)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = process.stdout.take().unwrap();
        let reader = std::thread::spawn(move || {
            BufReader::new(output)
                .lines()
                .map(|line| line.unwrap().parse::<u64>().unwrap())
                .collect::<Vec<u64>>()
        });
        std::thread::sleep(Duration::from_micros(rng.between(2_000, 60_000)));
        process.kill().unwrap();
        process.wait().unwrap();
        let acked = reader.join().unwrap();
        let mut store = match S::open(&path) {
            Ok(store) => store,
            Err(_) => {
                open_failed += 1;
                break;
            }
        };
        if store.repaired_bytes() > 0 {
            repairs += 1;
            repaired_bytes += store.repaired_bytes();
        }
        let entries = store.read_after(0).unwrap();
        if verify_log(&entries).is_err() {
            if entries.iter().enumerate().any(|(i, e)| e.seq != i as u64 + 1) {
                gaps += 1;
            } else {
                corrupt += 1;
            }
        }
        let in_order = acked.iter().enumerate().all(|(i, seq)| *seq == previous + 1 + i as u64);
        if !in_order || acked.last().is_some_and(|last| *last > entries.len() as u64) {
            lost += 1;
        }
        if store.check().is_err() {
            check_failed += 1;
        }
        acked_total += acked.len() as u64;
        silent_runs += acked.is_empty() as u32;
        unacked_present += (entries.len() as u64).saturating_sub(previous + acked.len() as u64);
        previous = entries.len() as u64;
    }
    println!("  {acked_total} acknowledged entries in total, {previous} in the log at the end");
    println!("  runs killed before the first acknowledgement: {silent_runs}");
    println!("  entries present but never acknowledged (written, killed before the ack): {unacked_present}");
    println!("  torn tails found and cut off at reopen: {repairs} ({repaired_bytes} bytes)");
    check("every acknowledged entry was there after every kill", lost == 0);
    check("nothing half-written was returned", corrupt == 0);
    check("seq never had a gap", gaps == 0);
    check("the log always reopened", open_failed == 0 && check_failed == 0);
}
