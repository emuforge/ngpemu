# Status

What works today, and what does not. [Roadmap](../ROADMAP.md) says what comes next. What games do
on ngpemu belongs in the
[compatibility database](https://emuforge.org/emulators/ngpemu/compatibility/), never here.

## The console

| Subsystem | Crate | State |
|---|---|---|
| Toshiba TLCS-900/H CPU | `crates/ngpemu-core` (`cpu.rs`) | Done: full 8/16/32-bit ISA, 4 register banks, extended/post-inc/pre-dec/indexed addressing, bit/block/multiply/divide/DAA instructions, clock gear (`$0080`), interrupts |
| Memory, cartridges, and Flash saves | `crates/ngpemu-core` (`cart.rs`) | Done: 24-bit bus, CS0/CS1 ROM mapping up to 4 MiB, Toshiba/AMD JEDEC NOR Flash erase/program state machine, non-destructive 4 KiB `NGPF` save overlay |
| Timers, microDMA, interrupts, and RTC | `crates/ngpemu-core` (`timers.rs`) | Done: TMP95C061F timers `T0` to `T3` with `TI0` HBlank clock, `TO3`/`TFF3` -> Z80 `/INT`, 4 microDMA channels, interrupt priority controller, deterministic BCD RTC |
| Display (K1GE / K2GE) | `crates/ngpemu-core` (`kge.rs`) | Done: `160x152` scanline renderer, 2 scroll planes, 64 sprites with H/V chaining, display window, 12-bit K2GE color + 6 selectable K1GE monochrome palettes |
| Audio (Z80 + T6W28 + DACs) | `crates/ngpemu-core` (`audio.rs`) + `forge-z80` | Done: 3.072 MHz Z80, 4 KiB shared RAM, stereo T6W28 PSG (15-bit LFSR noise), dual 8-bit direct PCM DACs, 48 kHz stereo/mono mixer with lazy catch-up |
| Built-in BIOS replacement | `crates/ngpemu-core` (`bios.rs`) | Done: direct cartridge boot hand-off (including K2GE background color defaults), Flash chip descriptors (`$6C58..$6C5B`), system variables (`$6F80..$6FFF`), original 8x8 ASCII and Japanese kana font (`0x00..=0xFF`), interrupt trampolines, and `SWI 1` / `$FFFE00..$FFFE6B` system calls |
| Savestates and determinism | `crates/ngpemu-core` (`state.rs`) | Done: versioned `forge-state` (`CPU `, `MEM `, `KGE `, `AUDI`, `TIMR`, `CART`) with atomic clone-and-validate loading and `steady` verification ([Savestates](savestates.md)) |
| Serial / link port | `crates/ngpemu-core` (`bios.rs`) | Planned: stubbed cleanly as no link partner present (`VECT_COMGETDATA` returns `COM_BUF_EMPTY`); two-console and Dreamcast link deferred to a later milestone |

## The app

- **Standalone (`apps/ngpemu`):** Desktop and mobile app over `forge-app` for Linux (x86-64 and
  arm64, glibc and musl), macOS (universal), iOS (arm64), Windows (x86-64), and Android (arm64);
  `.ngp`/`.ngc`/`.npc`/`.zip` loading, 48 kHz audio, keyboard/gamepad controls, menu overlay, core
  settings (`Console Model`, `System Language`, `Monochrome Palette`, `Audio Output`), default-built
  `forge-extra-lcd` options (`LCD Color Correction`, `Dark Filter`, `Frame Blending`), automatic
  `NGPF` Flash save persistence, ten savestate slots, `--control`, and `--core`.
- **Libretro and `forge-c` (`apps/ngpemu-libretro`):** Dual-export `cdylib` exposing both `retro_*`
  (`forge-libretro`) and `emuforge_*` (`forge-c`) over `ngpemu::CORE`, with embedded NGP
  controller SVG/layout, icon, and cartridge header identification.
- **WebAssembly (`apps/ngpemu-wasm`):** Zero-import `wasm32-unknown-unknown` core via `forge-wasm`
  over `ngpemu::CORE`, published automatically to `wasmemu.emuforge.org`.
- **Compatibility lab (`apps/ngpemu-lab`):** `forge-sweep` harness with the retail NGP/NGPC
  catalog (`games.tsv`), supporting `identify`, `steady`, `sweep`, `summary`, and `pack`.
- **Developer CLI (`apps/ngpemu-dev`):** Headless `run`, `core`, `verify`, `reload`, `shot`, `wav`,
  `diag`, `state`, and `trace` commands, plus optional `--features firmware` (`--firmware PATH`) for
  real-BIOS boundary testing.

## Commandments not kept yet

[What every core has to have](https://github.com/emuforge/harness/blob/main/guides/commandments.md),
and what is still missing here:

| Commandment | Missing |
|---|---|
| 8 (A standard build and speed) | No automated CI speed-regression threshold yet (baseline measurements are in [Performance](performance.md)). |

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
