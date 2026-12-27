//! blargg's mixer tests play a sound and its exact opposite between two beeps, so that a correct
//! mixer gives near silence there.

use nes_core::cartridge::Cartridge;
use nes_core::machine::Machine;

const RATE: usize = 48_000;

fn listen(rom: &str, frames: u32) -> Vec<f32> {
    let path = format!(
        "{}/../../test-data/nes-test-roms/{rom}",
        env!("CARGO_MANIFEST_DIR")
    );
    let file = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("{path}: {e}\nRun scripts/fetch-test-data.ps1 first."));
    let mut machine = Machine::new(Cartridge::from_bytes(&file).unwrap());
    machine.set_sample_rate(RATE as f64);
    for _ in 0..frames {
        machine.run_frame();
    }
    machine.take_samples()
}

fn loudness(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

#[test]
fn opposite_sounds_cancel_out() {
    for channel in ["square", "triangle", "dmc"] {
        let samples = listen(&format!("apu_mixer/{channel}.nes"), 600);
        let parts: Vec<f32> = samples
            .as_chunks::<{ RATE / 10 }>()
            .0
            .iter()
            .map(|part| loudness(part))
            .collect();
        let beep = parts.iter().copied().fold(0.0, f32::max);
        let start = parts.iter().position(|&p| p > beep * 0.9).unwrap();
        // The beep lasts less than 0.5 seconds, and the test sound several seconds.
        let test = &parts[start + 5..start + 35];
        let loudest = test.iter().copied().fold(0.0, f32::max);
        println!("{channel}: beep {beep}, then at most {loudest}");
        assert!(beep > 0.03, "{channel}: no beep");
        assert!(loudest > 0.0, "{channel}: no test sound");
        assert!(loudest < beep * 0.05, "{channel}: {loudest} after {beep}");
    }
}

#[test]
fn the_same_run_gives_the_same_sound() {
    let run = || listen("apu_mixer/noise.nes", 300);
    let samples = run();
    assert!(loudness(&samples) > 0.0);
    assert!(samples == run());
}
