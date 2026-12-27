//! Runs the test programs in `roms.txt` and compares the failures with `roms-failing.txt`. Both
//! new failures and listed programs that have started to pass are errors, so the list stays true.

use nes_core::cartridge::Cartridge;
use nes_core::machine::Machine;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

/// The result in cartridge RAM: a code, and a text for people. `None` until there is one.
fn status(machine: &Machine) -> Option<(u8, String)> {
    let byte = |addr| machine.peek(addr).unwrap_or(0);
    if [0x6001, 0x6002, 0x6003].map(byte) != [0xDE, 0xB0, 0x61] {
        return None;
    }
    let text = (0x6004..0x8000).map(byte).take_while(|&b| b != 0);
    let text: Vec<u8> = text.collect();
    Some((byte(0x6000), String::from_utf8_lossy(&text).into_owned()))
}

fn run(line: &str) -> Result<(), String> {
    let fields: Vec<&str> = line.split(',').collect();
    let [file, kind, limit] = fields[..] else {
        panic!("bad line in roms.txt: {line}");
    };
    let path = format!(
        "{}/../../test-data/nes-test-roms/{file}",
        env!("CARGO_MANIFEST_DIR")
    );
    let rom = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("{path}: {e}\nRun scripts/fetch-test-data.ps1 first."));
    let mut machine = Machine::new(Cartridge::from_bytes(&rom).map_err(|e| e.to_string())?);
    let limit: u32 = limit.parse().unwrap();

    let mut reset_in = None;
    for _ in 0..limit {
        machine.run_frame();
        if let Some(expected) = kind.strip_prefix("text:") {
            if machine.screen_text().contains(expected) {
                return Ok(());
            }
            continue;
        }
        assert_eq!(kind, "status");
        match status(&machine) {
            Some((0, _)) => return Ok(()),
            // The program wants the reset button, but not at once.
            Some((0x81, _)) => match reset_in {
                None => reset_in = Some(10),
                Some(0) => {
                    machine.reset();
                    reset_in = None;
                    machine.run_frame();
                }
                Some(frames) => reset_in = Some(frames - 1),
            },
            // Still running.
            Some((0x80.., _)) | None => {}
            Some((code, text)) => return Err(format!("code {code}: {text}")),
        }
    }
    let text = status(&machine).map_or_else(|| machine.screen_text(), |(_, text)| text);
    Err(format!("no pass within {limit} frames: {text}"))
}

#[test]
fn listed_programs() {
    let programs: Vec<&str> = lines(include_str!("roms.txt")).collect();
    let known: BTreeSet<&str> = lines(include_str!("roms-failing.txt")).collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let failures: Vec<(&str, String)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut failures = Vec::new();
                    while let Some(line) = programs.get(next.fetch_add(1, Ordering::Relaxed)) {
                        if let Err(reason) = run(line) {
                            failures.push((line.split(',').next().unwrap(), reason));
                        }
                    }
                    failures
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });

    println!(
        "{} of {} pass",
        programs.len() - failures.len(),
        programs.len()
    );
    let mut report = String::new();
    for (file, reason) in &failures {
        if !known.contains(file) {
            let words: Vec<&str> = reason.split_whitespace().collect();
            report += &format!("\nFAILS: {file}: {}", words.join(" "));
        }
    }
    for file in known {
        if !failures.iter().any(|(failed, _)| *failed == file) {
            report += &format!("\nPASSES or isn't listed in roms.txt: {file}");
        }
    }
    assert!(report.is_empty(), "{report}");
}
