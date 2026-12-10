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

On 2,000 frames of *Sonic*, total user CPU cycles dropped from **7.15B to 5.04B (-29.6%)**, with
`forge_z80::Cpu::run` dropping from `21.3%` to `9.5%`.

## Pass 3 (Event-Driven `run_frame`, Direct Bus/Register Fast Paths, and KGE Sprite Cache)

Profiling `efdf4c5` on 3,000 frames of *Sonic The Hedgehog - Pocket Adventure* and 2,000 frames of
*King of Fighters R-1* (monochrome K1GE) with `perf record -e cycles:u` showed `NeoGeoPocket::run_frame`
(`18.9%` / `20.7%`), `Kge::render_scanline` (`16.3%` / `20.5%`), and `<Hardware as Bus>::read8`
(`15.1%` / `14.8%`) dominating frame time. A key finding was that `Peripherals::any_pending_irq`
remained true on virtually every instruction because Timer 3 (`INTT3`) and Sound (`INT5`) latch their
pending bits even when their interrupt priority level is `0` (disabled), forcing `service_interrupts`
to scan all 12 IRQ sources on every CPU step.

Pass 3 added four zero-behavior-change optimizations:

1. **Event-driven inner CPU loop and exact timer prediction (`console.rs`, `timers.rs`, `kge.rs`):**
   tracks `max_pending_irq_level` (ignoring disabled pending bits), computes exact master cycles to
   the next internal-prescaler timer overflow via `Peripherals::cycles_until_timer_event()`
   (verified by a 500-case randomized unit test against 1-cycle stepping), runs `Tlcs900h::step` in
   a tight batch up to the earliest scanline/timer/frame boundary (breaking immediately on timer,
   IRQ, clock-gear, BIOS, or Sound-IRQ side effects while catching up `batch_timer_cycles` before
   any timer SFR write), and fast-forwards `HALT` in exact `4 * clock_div` steps.
2. **Inlined direct CS0 ROM / Work RAM bus fast paths and register helpers (`console.rs`, `cart.rs`,
   `cpu.rs`):** splits `Bus::read8/16/32` and `Bus::write8/16/32` into `#[inline(always)]` CS0/RAM
   fast paths using `FlashChip::fast_rom_slice()` and `#[cold] #[inline(never)]` slow paths,
   fetches 16/24/32-bit immediates directly via `read16`/`read32`, and accesses short 3-bit CPU
   registers directly in the active bank without extended-code dispatch.
3. **KGE active-sprite bitmask cache, per-tile palette preload, and mono LUT (`kge.rs`, `state.rs`):**
   lazily resolves H/V sprite chains into a 152-line `u64` visibility bitmask (invalidated on any
   write to `$8020`, `$8021`, `$8800..$88FF`, `$8C00..$8C3F`, reset, or savestate load), preloads
   each tile's 3-color palette once per tile instead of per pixel, uses an 8-entry compile-time
   monochrome shade LUT, and converts `write_rgba` through a compile-time 4,096-entry LUT.
4. **Dropped idea (removing scanline audio catch-up):** deferring `flush_audio()` past HBlank/VBlank
   boundaries cut another ~7% of cycles, but shifted `forge_z80::Cpu::run` instruction-boundary
   overshoot and altered `snd` hashes on all 6 test titles, so it was reverted to preserve
   bit-for-bit identical audio output.

On 2,000 headless `ngpemu-dev core` frames of *Sonic* on an AMD Ryzen 9 5950X, `perf stat` user
cycles dropped from **4.57B to 2.86B (-37.4%)** and user instructions dropped from **17.26B to
9.39B (-45.6%)** (`462.8` to `290.9 µs/frame`, ~3,437 FPS).

## Measurements and Verification

All 12 verified retail titles (color K2GE, monochrome K1GE, raster-split, fighting, action, puzzle,
and RPG) produced **bit-for-bit identical** `pc`, `sr`, picture (`pic`), sound (`snd`), and main
RAM (`ram`) hashes over 600 frames before (`efdf4c5`) vs after Pass 3, and 6 representative titles
passed `ngpemu-lab steady --seconds 10` (`--release`, AMD Ryzen 9 5950X):

| Title | Mode | Initial (`µs/frame`) | Pass 1 (`µs/frame`) | Pass 2 (`µs/frame`) | Pass 3 (`µs/frame`) | Total Speedup | Effective FPS |
|---|---|---:|---:|---:|---:|---:|---:|
| *Sonic The Hedgehog - Pocket Adventure* | NGPC | 933.8 | 670.3 | 493.4 | **323.0** | 2.89× | ~3,096 |
| *Metal Slug - 1st Mission* | NGPC | - | 604.2 | 440.1 | **303.1** | 1.99× (vs Pass 1) | ~3,299 |
| *Metal Slug - 2nd Mission* | NGPC | 926.4 | 642.6 | 449.8 | **293.9** | 3.15× | ~3,403 |
| *King of Fighters R-1* | NGP | 978.0 | 693.9 | 494.5 | **305.8** | 3.20× | ~3,270 |
| *SNK vs. Capcom - Match of the Millennium* | NGPC | - | - | 499.0 | **326.4** | 1.53× (vs Pass 2) | ~3,064 |
| *The King of Fighters - Battle de Paradise* | NGPC | - | - | 445.9 | **284.8** | 1.57× (vs Pass 2) | ~3,511 |

All measured titles run at **45× to 59× real time** (`<2.2%` of one CPU core at 60 Hz).
