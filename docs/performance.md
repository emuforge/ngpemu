# Performance

Headless single-core frame timing of `ngpemu-core` measured via `ngpemu-dev run <rom> 600`
(`--release` build, 600 frames = ~10 emulated seconds per title). The Neo Geo Pocket / Color frame
budget at `59.95 Hz` is `16,680 µs`.

## Pass 1 (`c173b78`)

Four zero-behavior-change optimizations to the hot loop:

1. **Tile-by-tile KGE scanline renderer (`kge.rs`):** decodes each scroll-plane tilemap entry,
   flip flags, tile row word, and palette base once per 8-pixel tile instead of once per pixel, and
   skips all-zero (transparent) tile/sprite rows in a single check.
2. **Fast-path KGE/timer/IRQ checks (`kge.rs`, `timers.rs`):** inline scanline-threshold guard,
   fast prescaler `t1_ticks == 0` early return in `tick_timers`, and fast check before scanning
   `IrqSource::ALL`.
3. **16/32-bit bus fast paths (`cart.rs`, `console.rs`):** direct `read16`/`read32` and
   `write16`/`write32` fast paths for CS0 ROM (`ReadArray` mode) and main Work RAM, placing the
   hottest memory regions first in `read8`/`write8`.
4. **Cold-path audio sample emission (`audio.rs`):** inline fast path for `T6w28::tick` and
   `Audio::tick` with `#[cold]` helpers for PSG stepping and sample mixing.

## Pass 2 (Lazy Z80/Audio Catch-Up & Cached Fast Paths)

Profiling 2,000 frames of *Sonic The Hedgehog - Pocket Adventure* with `perf record -e cycles:u`
showed `forge_z80::Cpu::run` (`21.3%`) and `run_frame` per-instruction audio/IRQ overhead (`19.2%`)
dominating frame time. Pass 2 added:

1. **Exact lazy Z80/audio catch-up (`console.rs`, `audio.rs`):** accumulates `pending_audio_cycles`
   across scanlines and flushes immediately before any shared Z80 RAM (`$7000..$7FFF`), audio SFR
   (`$A2/$A3/$B8/$B9/$BA/$BC`), `$0071` (`INTE45`), Timer 3 `TO3` edge, microDMA, savestate,
   scanline boundary, or unmasked `INT5`. Inside `Z80BusView::write`, `$4000`/`$4001` writes catch
   up the T6W28 PSG and 48 kHz mixer to the exact Z80 T-state `at`, stepping the PSG at every
   individual 48 kHz sample boundary (`128` master cycles).
2. **Cached timer/IRQ/Flash/window fast paths (`timers.rs`, `cart.rs`, `kge.rs`):** cached
   `any_pending_irq` flag and `clock_div` divider in `Peripherals`, cached power-of-two `mask` and
   single-branch `ReadArray` fast path in `FlashChip::read8`, and direct `copy_from_slice` for
   unclipped non-inverted KGE scanlines.

On 2,000 frames of *Sonic*, total user CPU cycles dropped from **7.15B → 5.04B (-29.6%)**, with
`forge_z80::Cpu::run` dropping from `21.3%` to `9.5%`.

## Measurements and Verification

All titles below produced **bit-for-bit identical** picture (`pic`) and main RAM (`ram`) hashes
before vs after Pass 2 (with exact Z80-T-state PSG synchronization), and passed
`ngpemu-lab steady --seconds 10`:

| Title | Mode | Initial (`µs/frame`) | After Pass 1 (`µs/frame`) | After Pass 2 (`µs/frame`) | Total Speedup | Effective FPS |
|---|---|---:|---:|---:|---:|---:|
| *Sonic The Hedgehog - Pocket Adventure* | NGPC | 933.8 | 670.3 | **493.4** | 1.89× | ~2,027 |
| *Metal Slug - 1st Mission* | NGPC | — | 604.2 | **440.1** | 1.37× (vs Pass 1) | ~2,272 |
| *Metal Slug - 2nd Mission* | NGPC | 926.4 | 642.6 | **449.8** | 2.06× | ~2,223 |
| *King of Fighters R-1* | NGP | 978.0 | 693.9 | **494.5** | 1.98× | ~2,022 |

All four representative titles run at **34×–38× real time** (`<3%` of one CPU core at 60 Hz).
