# NES emulator

A Nintendo Entertainment System emulator in Rust, for the North American (NTSC) console.

**Status:** in development. The CPU, picture and controllers work for simple cartridges (mapper 0), but
there is no window or sound yet. Games can only be run from the command line. See the [plan](docs/PLAN.md) for the phases, how each one is verified, and
what is out of scope.

## Layout

| Path | Contents |
|---|---|
| `crates/nes-core` | The chips, cartridges and machine, with no window, audio or file code |
| `crates/nes-files` | Loading ROMs and saving pictures |
| `crates/nes-headless` | Command-line runner for tests and debugging |
| `docs` | Project documentation |
| `scripts` | Development scripts |
| `test-data` | The downloaded test suites; Git ignores it |

## Development

You need [Rust](https://rustup.rs) and Git. The first command downloads the test suites, about 1.2 GB:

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

Run it with an unknown option, such as `--help`, to list them all.

## Games

Game ROMs aren't included. Use homebrew, or dumps of cartridges you own.

## Licence

Free to use, change and share under the [MIT licence](LICENSE).
