# NES emulator plan

Each phase ends with a check that must pass before the next one starts.

## Goal

Play the well-known NTSC library with correct graphics, sound and saves, in a desktop window.

**Not in the first version:** PAL and Dendy consoles, Famicom Disk System, expansion audio, light gun
and other special controllers, network play, a browser version. The core has no window or file code,
so a browser version stays possible.

## Design

- **Machine:** NTSC NES with the 2A03G CPU (about 1.79 MHz) and 2C02G PPU (341 dots x 262 lines, about
  60.1 frames per second). These are the chips that AccuracyCoin, our strictest test, expects.
- **Timing:** the CPU is stepped one clock cycle at a time, and each cycle runs three PPU dots and one
  APU step. Nothing "catches up" later, since many games depend on exact CPU/PPU timing.
- **Deterministic:** the same ROM and input always give the same frames and sound.
- **One owner:** a machine struct owns the chips and passes the bus into the CPU, as in `c64-emulator`.
- **Mappers:** an enum. Each mapper holds only its registers and works out a layout from them: which
  banks, RAM and nametables the console sees. Mappers also see each PPU address, because MMC3 counts
  scanlines from it.

| Crate | Contents |
|---|---|
| `nes-core` | Chips, cartridges and machine; no window, audio or file code |
| `nes-app` | The emulator in a window: video, sound, input |
| `nes-headless` | Command-line runner: run N frames, press buttons, dump memory, trace, picture or sound |

File code (loading ROMs, battery saves, PNG, WAV) is in a fourth crate, `nes-files`, shared by the last
two.

`nes-app` runs the game and its sound on a separate thread. Windows sometimes takes 0.2 seconds to draw the
window, and with a single thread that made about seven gaps in the sound each minute. The thread has a higher
priority on Windows. Without that, a computer that was busy with other work made about 35.

### Reused from `c64-emulator`

We copy code rather than share a crate, so that neither project can break the other.

| Part | Changes needed |
|---|---|
| CPU core (about 1,000 lines) | Remove decimal arithmetic from ADC, SBC and ARR; the D flag itself stays. While RDY holds the CPU, repeat the read each cycle: the C64 version makes no access then, but on the NES these repeats have side effects on `$2002`, `$2007` and `$4016` |
| SingleStepTests harness | Use the `nes6502` data |
| Resampler | Check quality at the 2A03's clock rate |
| Window, sound, save states, test download script | Adapt |

## Phases

| # | Build | Done when | Status |
|---|---|---|---|
| 0 | Workspace, headless runner, test download script, GitHub Actions | `cargo test`, `clippy` and `fmt` checks run locally | done |
| 1 | CPU, RAM, iNES and NES 2.0 headers, mapper 0 | SingleStepTests `nes6502` passes for every opcode, or exceptions are documented; `nestest` matches all 8,991 lines of its log, except the PPU column | done |
| 2 | PPU registers, VBlank and NMI, backgrounds, scrolling, sprites, OAM DMA, controllers | PPU column of `nestest` matches; `ppu_vbl_nmi`, sprite hit and sprite overflow tests pass | done |
| 3 | Window, keyboard input, frame pacing, mappers 1, 2, 3 and 7, battery saves | `instr_test-v5` passes; homebrew games for these mappers are playable | done, except that no complete game for mappers 1, 2, 3 and 7 was played yet |
| 4 | APU: pulse, triangle, noise, DMC, mixer, frame counter and IRQs, sound output | `apu_test`, `blargg_apu` and `cpu_interrupts_v2` pass; pitch is measured from rendered sound; a listening check | done, except the listening check |
| 5 | Mapper 4 (MMC3) with scanline IRQ, gamepad, save states | `mmc3_test_2` passes for the common chip revision; a restored state continues exactly like the original run | done, except that no real gamepad was tried yet |
| 6 | Accuracy: DMC DMA conflicts, open bus, OAM corruption, more mappers by demand | AccuracyCoin's pass count rises without regressions | AccuracyCoin: done, 147 of 147. More mappers: when a game needs one |

Phases 0-5 are the first version. Phase 6 is open-ended.

## Testing

### Layers

1. **Unit tests** in each module: address decoding, mapper banking, scroll register writes, envelopes,
   bad ROM headers.
2. **CPU suites:** SingleStepTests checks registers, memory and the bus on every cycle. `nestest` checks
   whole-program flow and timing.
3. **Test ROMs:** run without a window. Newer ones report through memory: `$DE $B0 $61` at `$6001`
   marks the result at `$6000` as valid, where `$80` is running, `$81` asks for a reset, 0 is a pass and
   anything else a failure. Text starts at `$6004`. Older ones only draw their result, so for those we
   look for the word on the screen.
4. **Pictures:** selected frames compared with approved ones. A person looks at each picture before it
   is approved; a new picture isn't correct just because our emulator drew it.
5. **Sound:** pitch and level measured from rendered sound.
6. **Determinism:** two runs with the same input, and a run through a save state, give the same frame
   and sound hashes.
7. **Robustness:** damaged and truncated ROM files give an error, never a crash.

### Rules

- `crates/nes-core/tests/roms.txt` lists every test ROM with how to read its result; `roms-failing.txt`
  next to it lists known failures. A new failure breaks the build, and so does a listed failure that starts to pass, so the list
  stays true.
- Every test ROM has a cycle limit, so a hang counts as a failure.
- If test data is missing, tests fail with a message to run the download script. They never pass silently.
- A bug found in a game gets a small test that shows it before the fix.
- GitHub Actions runs everything on each push, with test data cached.

### Finding hard bugs

Compare our CPU trace with a trace from Mesen, an accurate NES emulator, and look at the first
line that differs. Mesen is needed only for this.

### By hand, at the end of phases 3, 4 and 5

- Input feels immediate; scrolling is smooth.
- Sound has no clicks or drop-outs over ten minutes.
- Battery saves survive a restart.
- Each supported mapper has at least one game that plays, recorded in `docs/COMPATIBILITY.md`.

## Known CPU gaps

All 2,560,000 SingleStepTests cases pass, also when RDY holds the CPU at random. Not covered by them:

- SHA and TAS while RDY holds the CPU: carried over from the C64, not checked for the NES. AccuracyCoin
  does check SHX and SHY.
- ANE and LXA depend on a constant that varies between chips. For ANE we use 0xEE, as SingleStepTests
  does. For LXA we use 0xFF, which `instr_test-v5` expects from a real NES, so our SingleStepTests check
  has an exception for it.

## Known PPU gaps

Of the 125 programs in `roms.txt`, 123 pass. `power_up_palette` expects the random colours that its
author's own console had at power-on. `6-MMC3_alt` is explained under the mapper gaps.

All 147 tests in AccuracyCoin pass. Known simplifications:

- Switching the picture on in the middle of the screen can corrupt sprite memory on a real console,
  depending on how its clocks happen to line up. We only do this at the end of VBlank, where the timing is
  fixed. `sprite_overflow_tests/5.Emulator` relies on it not happening elsewhere. Writes to $2003 can do the
  same, and are left out too.
- When the CPU reads $2007 while the PPU fetches the picture, half of the results are unpredictable on the
  real chip. We always give the same ones.
- Sprite memory doesn't fade while the picture is off for long.
- After power-on, the PPU accepts writes at once. The real one ignores some of them for the first frame.
- The CPU and PPU clocks always start in the same position to each other. On a real console it varies.

## Known APU gaps

The sound tests in `roms.txt` all pass, and in `apu_mixer` opposite sounds cancel out as they should.

- A one-byte sample can end just as the channel wants its next byte. CPUs from about 1990 on then read a
  byte once more, and so do we, but the real one also plays it twice.
- When DMA reads a sample while the CPU is stopped at $4015, we play the register's value. What the real
  channel gets can't be measured on an unmodified console.

`dmc_tests` from the same collection isn't used: it only beeps, and it gave the same beep with a DMC that
was broken on purpose.

## Save states

A state holds the whole machine except the ROM, with a version number, a hash of the ROM and a checksum.
After a change to any type in it, increase `VERSION` in `state.rs`; a test compares the size to notice this.
Older states are then refused, not converted. `tests/state.rs` saves at random cycles, loads into a new
machine and compares both after another 40,000 cycles.

## Known mapper gaps

- **Bus conflicts** (mappers 2, 3 and 7) are only emulated if an NES 2.0 header asks for them with
  submapper 2. iNES files can't say, and most games work without.
- **MMC1:** all chips can switch their RAM off, which the first version couldn't. Boards that use CHR bits
  to protect the RAM, or 16 KiB of RAM together with CHR ROM, aren't distinguished.
- **MMC3:** there are two versions, which differ when the line counter starts from 0. We use the common one,
  as in Super Mario Bros. 3, unless an NES 2.0 header has submapper 4. So `5-MMC3` passes and `6-MMC3_alt`,
  which tests the other one, fails; with that submapper in its header it passes too. The rare MMC6 has the
  same mapper number but different RAM, and isn't supported.
- **iNES files** don't say how much RAM a cartridge has, so they get 8 KiB. The few games with more need an
  NES 2.0 header.

## Test data

`scripts/fetch-test-data.ps1` will download these to `test-data/`, which Git ignores, at fixed commits:

| Suite | Commit | Used for |
|---|---|---|
| [SingleStepTests/65x02](https://github.com/SingleStepTests/65x02), folder `nes6502/v1` | `2f6980a2` | CPU |
| [christopherpow/nes-test-roms](https://github.com/christopherpow/nes-test-roms) | `95d8f621` | `nestest`, CPU, PPU, APU, MMC3 |
| [100thCoin/AccuracyCoin](https://github.com/100thCoin/AccuracyCoin) | `725a87f0` | 147 further accuracy tests in one ROM |
| [pinobatch/holy-mapperel](https://github.com/pinobatch/holy-mapperel) | release `v0.02` | Bank switching, mirroring and cartridge RAM |

We don't commit them, because the licences of many of the individual ROMs are unclear. Commercial games are
never downloaded or committed.

## Risks

| Risk | What we do |
|---|---|
| PPU timing is the hardest part | Dot-by-dot from the start; VBlank and sprite tests before any games |
| MMC3 IRQs depend on exact PPU fetches | Do real fetches in phase 2, including the unused ones, so that phase 5 only counts them |
| DMC sample reads steal CPU cycles | Correct RDY behaviour in phase 1; the rest in phases 4 and 6 |
| Tests disagree, as MMC3 revisions do | Choose one chip revision and write down the exceptions |
| Sound and display run at different rates | A clock sets the pace, and the sound's sample rate follows the sound card by up to 0.5 %; the display shows the latest frame |

## Licence

[MIT](../LICENSE), a short licence that lets anyone use, change and share the code. The GitHub repository
will be public.

Dependencies must have licences that allow this too.
