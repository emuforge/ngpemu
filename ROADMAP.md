# Roadmap

What comes next, in order. [Status](docs/status.md) says where it is now, and
[Features](docs/features.md) lists everything the console and the base need.

## Completed

1. **Core hardware bring-up:** Toshiba TLCS-900/H CPU, 24-bit bus, CS0/CS1 ROM and JEDEC NOR Flash
   save overlays, TMP95C061F timers/microDMA/interrupts/RTC, K1GE/K2GE 160×152 scanline renderer,
   Z80 (`forge-z80`) + T6W28 stereo PSG + dual PCM DACs at 48 kHz, built-in BIOS replacement, and
   versioned `forge-state` savestates.
2. **Front ends, lab, and packaging:** Standalone app (`apps/ngpemu`), libretro core
   (`apps/ngpemu-libretro`), WebAssembly core (`apps/ngpemu-wasm`), compatibility lab
   (`apps/ngpemu-lab` with 113 retail releases), developer CLI (`apps/ngpemu-dev` with optional
   `firmware` feature), Linux desktop packaging, CI, and nightly release workflow.
3. **Retail library verification, optimization, and initial compatibility data:** Swept the full
   retail NGP/NGPC library, resolved CPU/audio/BIOS/Flash bring-up issues with regression tests,
   verified determinism and savestate reload fidelity (`steady`), completed three core optimization
   passes ([Performance](docs/performance.md)), and published the initial compatibility sweep to
   `ngpemu-compatibility`.

## Next

- **Interactive playtesting (`/play`):** Playtest retail titles in the standalone app to advance
  compatibility records past automated sweeps toward `playable`.
- **Full `SingleStepTests/tlcs900h` harness:** Run the full public TLCS-900/H instruction test
  corpus against `crates/ngpemu-core/src/cpu.rs` to tighten edge-case flags and cycle counts.
- **Serial link cable emulation (`SIO0`/`SIO1`):** Two-console multiplayer link and Dreamcast link
  transfer support.
- **Rewind and CI speed regression guard:** Wire forge's shared stepped-core rewind when available
  and add an automated CI speed-regression baseline.
