# Compatibility

Programs that were run in the emulator and looked at by a person or by Claude. The project's
owner tried the first version and said it seems to work great, but didn't mention the sound.
"Runs" means that it starts and shows the right pictures; "played" means that somebody also played it.

| Program | Mapper | Result |
|---|---|---|
| Thwaite | 0 | Runs, menus and the first dialogue work with the keyboard |
| Concentration Room | 0 | Runs |
| Pulsar | 1 (MMC1) | Runs |
| RGB121 | 1 (MMC1) | Runs |
| Years Behind, by Retrocoders | 1 (MMC1) | Says that it needs a PAL console, which we don't emulate |
| 240p Test Suite | 2 (UNROM) | Runs |
| PCM demo with graphics | 2 (UNROM) | Runs |
| Tanespot | 3 (CNROM) | Runs |
| Quantum Disco Brothers, by wAMMA | 3 (CNROM) | Runs |
| CMC 80s | 3 (CNROM) | Runs |
| Blade Buster, by HLC | 4 (MMC3) | Runs; the menu and the first half minute of the game look right |
| DropOff 7 | 4 (MMC3) | Runs |
| MMC3 big CHR RAM test | 4 (MMC3) | Runs |
| High Hopes, by Aspekt | 4 (MMC3) | Stays black: it is made for PAL consoles, which we don't emulate |
| `rastesam4` | 4 (MMC3) | Shows moving colour bars; we don't know if they look as they should |
| `window2_ntsc`, a text box demo | 0 | Runs, but with marks at the left edge of the box. It switches the picture on just as the next line's first tile is fetched, so a console may show them too; we don't know |
| BxROM/AxROM Function Tester | 7 (AxROM) | All banks and nametables work |

Still missing: a complete game for each of mappers 1, 2, 3, 4 and 7, played for a while.
