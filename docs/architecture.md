# Architecture

How `ngpemu` is structured, how its processors and chips keep time, and what the core exposes to
every front end.

## Workspace Layout

| Crate | Purpose |
|---|---|
| `crates/ngpemu-core` | Pure-Rust, zero-unsafe hardware core: TLCS-900/H CPU (`cpu.rs`), K1GE/K2GE display (`kge.rs`), Z80 + T6W28 + dual DAC audio (`audio.rs`), TMP95C061F timers/microDMA/IRQ/RTC (`timers.rs`), cartridge & JEDEC NOR Flash (`cart.rs`), built-in HLE BIOS replacement (`bios.rs`), versioned savestates (`state.rs`), and console loop (`console.rs`). |
| `apps/ngpemu` | Standalone desktop app built on `forge-app` (windowing, audio output, keyboard/gamepad input, `forge-menu` overlay, model/language/monochrome-palette settings, and non-destructive Flash save persistence). Also exports `ngpemu::CORE` (`forge_core::Core`). |
| `apps/ngpemu-libretro` | Libretro adapter wrapping `ngpemu::CORE` via `forge-libretro`. |
| `apps/ngpemu-wasm` | WebAssembly browser core wrapping `ngpemu::CORE` via `forge-wasm`. |
| `apps/ngpemu-lab` | Compatibility lab built on `forge-sweep` with the retail NGP/NGPC release catalog (`games.tsv`). |
| `apps/ngpemu-dev` | Headless developer CLI for bring-up, benchmarking, determinism/reload checks, screenshots, WAV capture, instruction tracing, and optional real-BIOS boundary comparison (`--features firmware`). |

## Clocks and Frame Timing

The TLCS-900/H master clock (`6.144 MHz`) drives the entire console:

- **One frame:** `199` scanlines × `515` master cycles = `102,485` master cycles (`~59.9502 Hz`).
- **CPU clock gear (`$0080`):** scales TLCS-900/H instruction duration by `1×`, `2×`, `4×`, `8×`,
  or `16×` relative to the master clock.
- **K1GE / K2GE (`kge.rs`):** advances by `step` master cycles per CPU instruction. At the end of
  each visible scanline (`0..152`), renders the 160-pixel line into the internal `0x0BGR`
  framebuffer and pulses `TI0` (HBlank). Entering scanline `152` sets VBlank and raises `INT4`
  when `$8000` bit 7 is set.
- **TMP95C061F timers (`timers.rs`):** advance from the shared master prescaler (`T1 = /128`,
  `T4 = /512`, `T16 = /2048`, `T256 = /32768`) plus KGE HBlank pulses (`TI0` -> Timer 0). Timer 3
  overflows (`TO3`) assert `/INT` on the Z80 sound CPU.
- **Z80 + T6W28 + mixer (`audio.rs`):** runs `forge-z80` at half the master clock (`3.072 MHz`),
  clocks the T6W28 stereo PSG half-wave counters at `192 kHz` (`3.072 MHz / 16`), and mixes PSG +
  dual 8-bit direct DACs into interleaved `48,000 Hz` stereo `i16` samples (`128` master cycles per
  output sample).

## Inter-Component Communication

| Pair | Interface |
|---|---|
| TLCS-900/H <-> Memory | 24-bit bus (`$0000..$00FF` SFRs, `$4000..$6FFF` 12 KiB main RAM, `$7000..$7FFF` 4 KiB shared Z80 RAM, `$8000..$BFFF` 16 KiB KGE VRAM/registers, `$200000..$3FFFFF` CS0 Flash, `$800000..$9FFFFF` CS1 Flash, `$FF0000..$FFFFFF` 64 KiB BIOS). |
| TLCS-900/H <-> Z80 | 4 KiB shared RAM (`$7000..$7FFF` / Z80 `$0000..$0FFF`), comm latch (`$00BC` / Z80 `$8000`), power/reset (`$00B8` sound chip, `$00B9` Z80), NMI trigger (`$00BA`), Z80 -> main `INT5` (`$C000` or Z80 `OUT`), and Timer 3 `TO3` -> Z80 `/INT`. |
| KGE / Timers <-> MicroDMA | Hardware interrupts matching armed start vectors (`$007C..$007F`) trigger single microDMA transfers (`DMAS/DMAD/DMAC/DMAM` CPU control registers) and consume the triggering IRQ; counter completion raises `INTTC0..3`. |
| Cartridge <-> Built-in BIOS | Cartridges invoke system services via `SWI 1` (`RW3` = vector index `0x00..=0x1A`) or indirect `CALL ($FFFE00 + index * 4)`. Hardware interrupts enter BIOS trampolines (`$FFF100..$FFF13C`) that mirror `$00B0` -> `$006F82` on VBlank and dispatch to user vectors in `$006FB8..$006FFC`. |

## Pictures, Sound, Saves, and Savestates

- **Picture:** `160 × 152` 12-bit `0x0BGR` internal framebuffer converted to RGBA8888 (for front
  ends) or RGB888 (for screenshots/lab).
- **Sound:** `~800` interleaved stereo `i16` sample frames per video frame at `48,000 Hz`.
- **Battery saves:** Sparse 4 KiB modified-page `NGPF` overlay against the immutable ROM image so
  game files are never mutated.
- **Savestates:** Versioned `forge-state` binary blob (`NGPSTATE`, version 1) storing CPU, RAM,
  KGE, peripherals/RTC, Z80/T6W28 audio, BIOS counters, Flash chip state and dirty pages, and the
  cartridge SHA-1 binding.
