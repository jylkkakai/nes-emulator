# NES emulator

A Nintendo Entertainment System emulator in Rust, for the North American (NTSC) console.

**Status:** in development. The CPU is complete and simple cartridges (mapper 0) load, but there is no
picture, sound or input yet. See the [plan](docs/PLAN.md) for the phases, how each one is verified, and
what is out of scope.

## Layout

| Path | Contents |
|---|---|
| `crates/nes-core` | The chips, cartridges and machine, with no window, audio or file code |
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

## Games

Game ROMs aren't included. Use homebrew, or dumps of cartridges you own.

## Licence

Free to use, change and share under the [MIT licence](LICENSE).
