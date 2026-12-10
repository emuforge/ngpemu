# Roadmap

What comes next, in order. [Status](status.md) says where it is now, and
[Features](docs/features.md) lists everything the console and the base need.

## 1. Core hardware bring-up
- Complete Toshiba TLCS-900/H CPU core (`crates/ngpemu-core/src/cpu.rs`), verified with unit tests
  and `SingleStepTests/tlcs900h`.
- 24-bit memory bus, cartridge header parser, CS0/CS1 ROM mapping, and non-destructive JEDEC NOR
  Flash save persistence.
- TMP95C061F timers (`T0`–`T3`), 4-channel microDMA, interrupt controller, watchdog, and RTC.
- K1GE (monochrome) and K2GE (color) 160×152 scanline video renderer (2 scroll planes, 64 sprites
  with chaining, windowing, K1GE palettes).
- Z80 sound subsystem (`forge-z80`), Toshiba T6W28 stereo PSG, and dual direct DACs at 48 kHz.
- Built-in NGP/NGPC BIOS replacement (`VECT_*` system calls, system font, reset hand-off).
- Versioned `forge-state` savestates with layout and corruption tests.

## 2. Front ends, lab, and packaging
- Standalone app (`apps/ngpemu` via `forge-app`), libretro core (`apps/ngpemu-libretro`),
  WebAssembly core (`apps/ngpemu-wasm`), compatibility lab (`apps/ngpemu-lab` via `forge-sweep`),
  and developer CLI (`apps/ngpemu-dev`, including optional `firmware` feature with `forge-firmware`).
- Linux packaging, CI, and nightly release workflow.

## 3. Retail library verification and optimization
- Run `ngpemu-lab` across retail NGP and NGPC cartridges, diagnose and fix hardware/BIOS issues
  with regression tests.
- Profile and optimize hot loops with frame-exact verification (`docs/performance.md`).
- Complete hardware documentation (`docs/hw/*`), `docs/architecture.md`, and `docs/how-it-was-made.md`.

## 4. Later milestones
- Serial link cable emulation (`SIO0`/`SIO1`) for two-console multiplayer and Dreamcast link
  features.
- Rewind and fast forward once forge's shared stepped-core rewind lands.
- Automated CI speed-regression baseline.
