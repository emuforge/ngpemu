# Releases

Versioned release notes for ngpemu. Per-game test results live in the
[compatibility database](https://emuforge.org/emulators/ngpemu/compatibility/), never in release
notes.

## 0.1.2

Shared `forge` runtime upgrade bringing the standalone mini-frontend pause menu, cross-platform
savestate handling, Android performance hints, and `wasmemu` WebAssembly runtime integration.

- **Shared mini-frontend pause menu:** standalone builds on desktop and mobile now use `forge-app`'s
  in-game pause overlay with 16-language localization (matching OS locale automatically), DPI-aware
  landscape and portrait layouts, savestate slot cards with thumbnails, and mouse, keyboard,
  gamepad, and touch navigation.
- **Cross-platform savestates:** `forge-state` and `forge-app` now support section peek/skip and
  `EMUFORG` auto-unpack for seamless savestate sharing across standalone, `emuforge` frontend,
  `emuserver`, and `wasmemu`.
- **Android performance hints:** enables `forge-app`'s Android ADPF `APerformanceHint` frame-pacing
  hints.
- **WebAssembly and `wasmemu`:** integrates `forge`'s shared `emuforge-worker.mjs` runtime, 180 ms
  audio ring-buffer latency cap, `soundRate` reporting on every audio packet, `wasmemu-ui.wasm`
  overlay support, and automatic publishing to `wasmemu.emuforge.org`'s `stable` channel.
- **Developer CLI and docs:** `ngpemu-dev --help` now exits cleanly with status 0, `tools/check.sh`
  runs the `bins` verification step, and documentation covers the full emuforge ecosystem
  (`emuforge` frontend, `emuserver`, and `wasmemu`).

## 0.1.1

The same emulation as 0.1.0, with the newer shared app and core interface from `forge`.

- **Smaller downloads:** the Linux programs, libraries and AppImages have no debug information. CI keeps
  it apart, for reading crash reports.
- **Every button has a default key,** also one that a gamepad does not have.
- **For front ends:** core interface 0.3. A page is told the exact shape of the picture, so a game in a
  browser looks as it does in the app.
- **The app** looks at gamepads less often while there is none, which uses less of the processor.

## 0.1.0 - Alpha baseline

First alpha baseline release of ngpemu, an SNK Neo Geo Pocket (monochrome) and Neo Geo Pocket
Color emulator core written from public hardware documentation and tests in pure Rust under
MPL-2.0.

### Supported consoles and formats

- **SNK Neo Geo Pocket (K1GE monochrome) and Neo Geo Pocket Color (K2GE color):** `.ngp`, `.ngc`,
  `.npc`, and `.zip` cartridge images up to 32 Mbit (CS0 + CS1), with Toshiba/AMD JEDEC NOR Flash
  save support stored as non-destructive 4 KiB `NGPF` overlays.
- **Built-in BIOS replacement:** No external SNK BIOS ROM is needed; ngpemu initializes cartridge
  hand-off state, Flash chip descriptors, RTC defaults, interrupt trampolines, and `SWI 1` /
  `$FFFE00..$FFFE6B` system calls with an original 8x8 ASCII and Japanese kana system font.

### Published platforms and packaging

- **Linux:** x86-64 and arm64, both glibc 2.28+ and Alpine/musl (`AppImage`, `.tar.gz`,
  `ngpemu-lab`, and dual-export libretro / `forge-c` archives).
- **macOS:** universal (`arm64` + `x86_64`) `.app` bundle and universal libretro / `forge-c` core.
- **iOS:** arm64 `.ipa` for sideloading and `ngpemu_core.framework` (`forge-c`).
- **Windows:** portable x86-64 `.zip` (static MSVC CRT) and standalone libretro / `forge-c` core.
- **Android:** signed arm64 `.apk` and libretro / `forge-c` core.
- **WebAssembly:** zero-import `wasm32` bundle (`ngpemu.wasm`, `ngpemu.json`, `emuforge-wasm.mjs`,
  `emuforge-wasm.d.ts`).

### Hardware and core highlights

- Toshiba TLCS-900/H 6.144 MHz CPU with full 8/16/32-bit ISA, four register banks, and software
  clock gear divider (`$0080`).
- TMP95C061F timers `T0` to `T3` (with `TI0` HBlank clock and `TO3` / `TFF3` driving Z80 `/INT`),
  4 microDMA channels, interrupt priority controller, and deterministic BCD RTC.
- K1GE/K2GE `160x152` scanline renderer (2 scroll planes, 64 sprites with H/V chaining, display
  window, 12-bit K2GE color, and 6 selectable monochrome palettes).
- Zilog Z80 (`forge-z80`, 3.072 MHz) with 4 KiB shared RAM, Toshiba T6W28 stereo PSG (15-bit LFSR
  noise, independent L/R attenuation), dual 8-bit direct PCM DACs, and 48 kHz stereo (or Mono)
  output with lazy Z80/audio catch-up.
- Versioned `forge-state` savestates (`CPU `, `MEM `, `KGE `, `AUDI`, `TIMR`, `CART`) with atomic
  clone-and-validate loading, ten savestate slots with thumbnails, and three optimization passes.
- Core settings (`Console Model`, `System Language`, `Monochrome Palette`, `Audio Output`) plus
  default-built `forge-extra-lcd` options (`LCD Color Correction`, `Dark Filter`, `Frame Blending`).

### Known limitations

- Serial link cable (`SIO0`/`SIO1`) and Dreamcast link are not yet implemented; `VECT_COM*` calls
  return clean no-partner / empty-buffer status.
- Cartridges boot directly into their entry point rather than showing a BIOS startup animation or
  built-in calendar/settings menu.
- Per-instruction TLCS-900/H cycle counts approximate the Toshiba timing table without modeling
  prefetch queue stalls or external bus waitstates, and KGE renders per scanline rather than
  dot-by-dot.
- Full corpus integration of `SingleStepTests/tlcs900h` is tracked as follow-up work.

### Links

- [Using ngpemu](using.md) | [Status](status.md) | [Features](features.md) |
  [Architecture](architecture.md) | [Savestates](savestates.md) | [Releasing](releasing.md) |
  [Attribution](../ATTRIBUTION.md)
- [Compatibility database](https://emuforge.org/emulators/ngpemu/compatibility/)

## 0.0.1

Early development tag (`647e3eb`) introducing dual-exported `forge-c` v0.2 (`emuforge_*`) alongside
`retro_*` in `ngpemu-libretro`, embedded Neo Geo Pocket controller SVG/layout assets, and
cartridge header identification.
