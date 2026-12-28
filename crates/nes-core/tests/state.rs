//! Saved states.

use nes_core::cartridge::Cartridge;
use nes_core::machine::Machine;
use nes_core::state::StateError;

/// Programs that use the mappers, sound, interrupts and DMA. All have RAM in the cartridge or
/// change what they do over time.
const PROGRAMS: [&str; 9] = [
    "holy-mapperel/testroms/M1_P128K_C128K_W8K.nes",
    "holy-mapperel/testroms/M2_P128K_CR8K_V.nes",
    "holy-mapperel/testroms/M3_P32K_C32K_H.nes",
    "holy-mapperel/testroms/M4_P256K_C256K.nes",
    "holy-mapperel/testroms/M7_P128K_CR8K.nes",
    "nes-test-roms/apu_mixer/dmc.nes",
    "nes-test-roms/cpu_interrupts_v2/cpu_interrupts.nes",
    "nes-test-roms/mmc3_test_2/rom_singles/4-scanline_timing.nes",
    "nes-test-roms/sprdma_and_dmc_dma/sprdma_and_dmc_dma.nes",
];

fn start(rom: &str) -> Machine {
    let path = format!("{}/../../test-data/{rom}", env!("CARGO_MANIFEST_DIR"));
    let file = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("{path}: {e}\nRun scripts/fetch-test-data.ps1 first."));
    Machine::new(Cartridge::from_bytes(&file).unwrap())
}

fn run(machine: &mut Machine, cycles: u32) {
    (0..cycles).for_each(|_| machine.tick());
}

/// A program that does nothing, with battery RAM.
fn idle(prg_ram_shift: u8) -> Machine {
    let mut file = b"NES\x1A\x01\0\x02\x08\0\0\0\x07\0\0\0\0".to_vec();
    file[10] = prg_ram_shift << 4;
    file.resize(16 + 0x4000, 0xEA);
    Machine::new(Cartridge::from_bytes(&file).unwrap())
}

#[test]
fn a_loaded_state_continues_exactly() {
    std::thread::scope(|scope| {
        for (i, rom) in PROGRAMS.into_iter().enumerate() {
            scope.spawn(move || {
                let mut original = start(rom);
                let mut random = 0x2545_F491_u32 + i as u32;
                for round in 0..40 {
                    random ^= random << 13;
                    random ^= random >> 17;
                    random ^= random << 5;
                    // Mostly in the middle of an instruction, line and frame.
                    run(&mut original, random % 200_000);
                    original.set_buttons(0, random as u8);
                    let saved = original.save_state();
                    let mut other = start(rom);
                    run(&mut other, 1000);
                    other.load_state(&saved).unwrap();
                    assert!(other.save_state() == saved, "{rom}, round {round}: loading");
                    run(&mut original, 40_000);
                    run(&mut other, 40_000);
                    let same = other.save_state() == original.save_state();
                    assert!(same, "{rom}, round {round}: running");
                }
            });
        }
    });
}

/// Every single cycle around sprite and sample DMA.
#[test]
fn states_can_be_saved_in_any_cycle() {
    let mut machine = start("nes-test-roms/sprdma_and_dmc_dma/sprdma_and_dmc_dma.nes");
    let in_dma = |m: &Machine| m.cpu.at_instruction_start() && !m.at_instruction_start();
    run(&mut machine, 1_000_000);
    // Sample DMA is shorter than this, so it must be sprite DMA.
    let mut length = 0;
    while length < 20 {
        machine.tick();
        length = if in_dma(&machine) { length + 1 } else { 0 };
    }
    let mut copy = start("nes-test-roms/sprdma_and_dmc_dma/sprdma_and_dmc_dma.nes");
    let mut dma_cycles = 0;
    for cycle in 0..3000 {
        copy.load_state(&machine.save_state()).unwrap();
        run(&mut copy, 1);
        run(&mut machine, 1);
        assert!(copy.save_state() == machine.save_state(), "cycle {cycle}");
        dma_cycles += in_dma(&machine) as u32;
    }
    assert!(dma_cycles > 400, "only {dma_cycles} cycles of DMA");
}

/// Going back on the same machine gives the same pictures again, and sound goes on.
#[test]
fn back_in_time_with_sound() {
    let mut machine = start("nes-test-roms/apu_mixer/dmc.nes");
    machine.set_sample_rate(48_000.0);
    run(&mut machine, 2_000_000);
    let saved = machine.save_state();
    let play = |machine: &mut Machine| {
        machine.take_samples();
        (0..30).for_each(|_| machine.run_frame());
        (machine.save_state(), machine.take_samples().len())
    };
    let first = play(&mut machine);
    machine.load_state(&saved).unwrap();
    let second = play(&mut machine);
    assert!(first.0 == second.0);
    assert!(first.1.abs_diff(second.1) <= 1 && first.1 > 20_000);
}

#[test]
fn wrong_states_are_refused() {
    let mut machine = idle(7);
    let saved = machine.save_state();
    run(&mut machine, 5000);
    let before = machine.save_state();
    let mut refused = |data: &[u8], reason: StateError| {
        assert_eq!(machine.load_state(data), Err(reason));
        assert!(machine.save_state() == before);
    };
    refused(b"hello", StateError::NotAState);
    refused(&saved[..12], StateError::Damaged);
    refused(&saved[..saved.len() - 1], StateError::Damaged);
    let mut damaged = saved.clone();
    damaged[1000] ^= 1;
    refused(&damaged, StateError::Damaged);
    // Another ROM, and the same one with a different amount of RAM.
    let other = start("nes-test-roms/apu_mixer/dmc.nes").save_state();
    refused(&other, StateError::OtherGame);
    refused(&idle(8).save_state(), StateError::OtherGame);
}

/// The battery's RAM is part of the state, so its file must then be written again.
#[test]
fn loading_brings_back_battery_ram() {
    let mut machine = idle(7);
    machine.cartridge_mut().cpu_write(0x6000, 1, 0);
    let saved = machine.save_state();
    machine.cartridge_mut().cpu_write(0x6000, 2, 0);
    assert_eq!(machine.cartridge_mut().take_save().unwrap()[0], 2);
    machine.load_state(&saved).unwrap();
    assert_eq!(machine.cartridge_mut().take_save().unwrap()[0], 1);
    machine.load_state(&saved).unwrap();
    assert!(machine.cartridge_mut().take_save().is_none());
}

/// Old states would be misread if the layout changed without a new version number.
#[test]
fn the_layout_has_not_changed() {
    let size = start("nes-test-roms/mmc3_test_2/rom_singles/1-clocking.nes")
        .save_state()
        .len();
    assert_eq!(
        size, 76_378,
        "If the state of the machine changed, increase VERSION in state.rs, then update this size."
    );
}
