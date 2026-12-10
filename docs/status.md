# Status

What works today, and what does not. [Roadmap](../ROADMAP.md) says what comes next. What games do
on `ngpemu` belongs in its compatibility database on `emuforge.org`, and never here.

## The console

| Subsystem | State | Details |
|---|---|---|
| Toshiba TLCS-900/H CPU | done | Full 8/16/32-bit ISA, 4 register banks, extended/post-inc/pre-dec/indexed addressing, bit/block/multiply/divide/DAA instructions, clock gear (`$0080`), interrupts. |
| Memory, cartridges & Flash saves | done | 24-bit bus, CS0/CS1 ROM mapping up to 4 MiB, Toshiba/AMD JEDEC NOR Flash erase/program state machine, non-destructive 4 KiB `NGPF` save overlay. |
| Timers, microDMA, interrupts & RTC | done | TMP95C061F timers `T0`–`T3` with `TI0` HBlank clock, `TO3` -> Z80 `/INT`, 4 microDMA channels, interrupt priority controller, deterministic BCD RTC. |
| Display (K1GE / K2GE) | done | 160×152 scanline renderer, 2 scroll planes, 64 sprites with H/V chaining, display window, 12-bit K2GE color + 4 selectable K1GE monochrome palettes. |
| Audio (Z80 + T6W28 + DACs) | done | `forge-z80` at 3.072 MHz, 4 KiB shared RAM, stereo T6W28 PSG, dual direct 8-bit PCM DACs, 48 kHz stereo mixer. |
| Built-in BIOS replacement | done | Direct cartridge boot hand-off (including K2GE background color defaults), Flash chip descriptors (`$6C58..$6C5B`), system variables (`$6F80..$6FFF`), original 8×8 ASCII and Japanese kana font (`0x00..=0xFF`), interrupt trampolines, and `SWI 1` / `$FFFE00..$FFFE6B` system calls. |
| Savestates | done | Versioned `forge-state` (`NGPSTATE` v1) covering full CPU, RAM, KGE, timers/DMA/RTC, Z80/T6W28 audio, and Flash state/overlay with corruption checks and `steady` verification. |
| Serial / link port | planned | Stubbed cleanly as no link partner present (`VECT_COMGETDATA` returns `COM_BUF_EMPTY`); two-console and Dreamcast link deferred to a later milestone. |

## The app

- **Standalone (`apps/ngpemu`):** built on `forge-app` with `.ngp`/`.ngc`/`.npc`/`.zip` loading,
  48 kHz audio, keyboard/gamepad controls, `forge-menu` overlay, model/language/monochrome-palette
  settings, and automatic battery save persistence.
- **Libretro (`apps/ngpemu-libretro`):** `forge-libretro` dynamic library core over `ngpemu::CORE`.
- **WebAssembly (`apps/ngpemu-wasm`):** `forge-wasm` browser target over `ngpemu::CORE`.
- **Compatibility lab (`apps/ngpemu-lab`):** `forge-sweep` harness with the 113-release retail
  NGP/NGPC catalog (`games.tsv`), supporting `identify`, `steady`, `sweep`, `summary`, and `pack`.
- **Developer CLI (`apps/ngpemu-dev`):** headless `run`, `core`, `verify`, `reload`, `shot`, `wav`,
  `diag`, and `trace` commands, plus optional `--features firmware` for real-BIOS boundary testing.

## Commandments not kept yet

[What every core has to have](https://github.com/emuforge/harness/blob/main/guides/commandments.md),
and what is still missing here:

| Commandment | Missing |
|---|---|
| 1 (The base) | Rewind waits on forge's shared stepped-core rewind; standalone GUI has not yet been driven interactively on a display by a human player. |
| 6 (Speed) | No automated CI speed-regression threshold yet (baseline measurements are in [Performance](performance.md)). |

## Known gaps and guesses

- **No hardware debug interface:** Because no physical Neo Geo Pocket with a flash cart or debug
  interface was available, exact TLCS-900/H per-instruction cycle counts (beyond approximate
  data-sheet timings), KGE mid-scanline register latch timing, and minor BIOS power-management
  vectors (`VECT_ALARMSET`, `VECT_FLASHPROTECT`) rest on public documentation and headless
  verification against retail cartridges rather than logic-analyzer traces.
- **BIOS startup menu skipped:** Cartridges boot directly into their entry point rather than
  displaying the Neo Geo Pocket Color boot animation or built-in calendar/settings menu.
- **Serial link (`SIO0`/`SIO1`):** `VECT_COM*` calls return clean no-partner / empty-buffer status;
  active link-cable play and Dreamcast transfer are not yet implemented.
- **CPU test suite:** Core instructions are covered by unit tests and verified across the retail
  library; importing and running the full `SingleStepTests/tlcs900h` corpus is tracked as follow-up
  work.
