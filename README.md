# NES emulator

A Nintendo Entertainment System emulator in Rust, for the North American (NTSC) console.

**Status:** in development. Games run in a window with keyboard controls, sound and battery saves.
See the [plan](docs/PLAN.md) for the phases, how each one is verified, and what is out of
scope, and the [compatibility list](docs/COMPATIBILITY.md) for programs that were tried.

## Running

You need [Rust](https://rustup.rs).

```
cargo run --release -p nes-app -- game.nes
```

On Debian or Ubuntu, install `libasound2-dev` before building.
On Windows you can also drop a `.nes` file on the window to start it.

| PC | NES |
|---|---|
| Arrow keys | Control pad |
| X | A |
| Z or Y | B |
| Enter | Start |
| Right Shift or Backspace | Select |

| PC | Effect |
|---|---|
| P | Pause or go on |
| F11 | Sound off or on |
| F12 | Press the reset button |
| Alt+W | Full speed, or back to normal (left Alt) |
| Alt+Enter | Fullscreen on or off (left Alt, only on Windows) |

What a game saves in its cartridge goes into `game.sav` next to `game.nes`, every few seconds and when you
close the window. The format is the plain one that other emulators use too.

These cartridge types work: NROM, MMC1, UNROM, CNROM and AxROM (mappers 0, 1, 2, 3 and 7).

## Layout

| Path | Contents |
|---|---|
| `crates/nes-app` | The emulator in a window |
| `crates/nes-core` | The chips, cartridges and machine, with no window, audio or file code |
| `crates/nes-files` | Loading ROMs, battery saves, saving pictures and sound |
| `crates/nes-headless` | Command-line runner for tests and debugging |
| `docs` | Project documentation |
| `scripts` | Development scripts |
| `test-data` | The downloaded test suites; Git ignores it |

## Development

This also needs Git. The first command downloads the test suites, about 1.2 GB:

```
powershell -ExecutionPolicy Bypass -File scripts/fetch-test-data.ps1
cargo test --workspace
```

To see what a program does, print the registers before each instruction:

```
cargo run -p nes-headless -- --trace --cycles 1000 game.nes
```

To press Start after two seconds and save the picture one second later:

```
cargo run -p nes-headless -- game.nes --frames 120 --buttons S --frames 5 --buttons - --frames 60 --screenshot game.png
```

Add `--wav game.wav` to record the sound.

Run it with an unknown option, such as `--help`, to list them all.

## Games

Game ROMs aren't included. Use homebrew, or dumps of cartridges you own.

## Licence

Free to use, change and share under the [MIT licence](LICENSE).
