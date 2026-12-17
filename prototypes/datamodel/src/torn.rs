use crate::model::check;
use crate::rng::Rng;
use crate::store::{payload, scratch, verify_log, LogStore};
use std::fs::{self, OpenOptions};
use std::path::Path;

const ENTRIES: u64 = 200;
const TRIALS: usize = 100;
const TAIL: u64 = 4096;

pub struct Config {
    pub label: &'static str,
    pub suffix: &'static str,
    pub close_first: bool,
    pub tail_only: bool,
    pub zero_pad: bool,
    pub must_survive: bool,
}

#[derive(Default)]
struct Outcome {
    open_failed: usize,
    corrupt: usize,
    integrity_failed: usize,
    append_failed: usize,
    lost: Vec<u64>,
    sample: Option<String>,
}

pub fn run<S: LogStore>(kind: &str, base: &str, configs: &[Config]) {
    println!("\n-- torn write test, {kind}: {ENTRIES} entries, file cut at a random offset, {TRIALS} trials per row");
    println!("  {:<44} {:>5} {:>8} {:>7} {:>9} {:>9}   {}", "case", "ok", "no open", "corrupt", "no append", "with loss", "entries lost (min / median / max)");
    let mut rng = Rng::new(5);
    let mut damaged = 0;
    let mut samples = Vec::new();
    for config in configs {
        let master = build::<S>(kind, base, config.close_first);
        let outcome = trials::<S>(&master, base, config, &mut rng);
        let ok = TRIALS - outcome.open_failed - outcome.corrupt - outcome.integrity_failed - outcome.append_failed;
        let mut lost = outcome.lost.clone();
        lost.sort();
        let spread = if lost.is_empty() {
            "-".to_string()
        } else {
            format!("{} / {} / {}", lost[0], lost[lost.len() / 2], lost[lost.len() - 1])
        };
        println!(
            "  {:<44} {:>5} {:>8} {:>7} {:>9} {:>9}   {}",
            config.label,
            ok,
            outcome.open_failed,
            outcome.corrupt + outcome.integrity_failed,
            outcome.append_failed,
            outcome.lost.iter().filter(|n| **n > 0).count(),
            spread
        );
        if let Some(sample) = &outcome.sample {
            samples.push(format!("{}: {sample}", config.label));
        }
        if config.must_survive {
            damaged += outcome.open_failed + outcome.corrupt + outcome.integrity_failed + outcome.append_failed;
        }
    }
    for sample in samples {
        println!("  first error, {sample}");
    }
    check("every trial of the rows that model a crash opened, held an intact prefix, and could append again", damaged == 0);
}

fn build<S: LogStore>(kind: &str, base: &str, close_first: bool) -> std::path::PathBuf {
    let source = scratch(&format!("torn-source-{kind}-{close_first}"));
    let mut store = S::open(&source.join(base)).unwrap();
    for seq in 1..=ENTRIES {
        store.append(&payload(seq)).unwrap();
    }
    let master = scratch(&format!("torn-master-{kind}-{close_first}"));
    if close_first {
        drop(store);
        copy_files(&source, &master, base);
    } else {
        copy_files(&source, &master, base);
        drop(store);
    }
    master
}

fn copy_files(from: &Path, to: &Path, base: &str) {
    for entry in fs::read_dir(from).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        if name.starts_with(base) && !name.ends_with("-shm") {
            fs::copy(from.join(&name), to.join(&name)).unwrap();
        }
    }
}

fn trials<S: LogStore>(master: &Path, base: &str, config: &Config, rng: &mut Rng) -> Outcome {
    let mut outcome = Outcome::default();
    for trial in 0..TRIALS {
        let dir = scratch(&format!("torn-trial-{trial}"));
        copy_files(master, &dir, base);
        let target = dir.join(format!("{base}{}", config.suffix));
        let length = fs::metadata(&target).unwrap().len();
        let window = if config.tail_only { TAIL.min(length) } else { length };
        let cut = length - 1 - rng.below(window);
        let file = OpenOptions::new().write(true).open(&target).unwrap();
        file.set_len(cut).unwrap();
        if config.zero_pad {
            file.set_len(length).unwrap();
        }
        drop(file);
        let mut store = match S::open(&dir.join(base)) {
            Ok(store) => store,
            Err(error) => {
                outcome.open_failed += 1;
                outcome.sample.get_or_insert(error.to_string());
                continue;
            }
        };
        let entries = match store.read_after(0) {
            Ok(entries) => entries,
            Err(error) => {
                outcome.corrupt += 1;
                outcome.sample.get_or_insert(error.to_string());
                continue;
            }
        };
        if let Err(error) = verify_log(&entries) {
            outcome.corrupt += 1;
            outcome.sample.get_or_insert(error);
            continue;
        }
        if let Err(error) = store.check() {
            outcome.integrity_failed += 1;
            outcome.sample.get_or_insert(error.to_string());
            continue;
        }
        let recovered = entries.len() as u64;
        outcome.lost.push(ENTRIES - recovered);
        let appended = store.append(&payload(recovered + 1));
        drop(store);
        let again = S::open(&dir.join(base)).and_then(|mut s| s.read_after(0));
        let fine = appended.is_ok_and(|seq| seq == recovered + 1)
            && again.is_ok_and(|all| all.len() as u64 == recovered + 1 && verify_log(&all).is_ok());
        if !fine {
            outcome.append_failed += 1;
        }
    }
    outcome
}
