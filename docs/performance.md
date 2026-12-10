# Performance

Headless single-core frame timing of `ngpemu-core` measured via `ngpemu-dev run <rom> 600`
(`--release` build, 600 frames = ~10 emulated seconds per title). The Neo Geo Pocket / Color frame
budget at `59.95 Hz` is `16,680 µs`.

## Optimization Pass (`c173b78`)

Four zero-behavior-change optimizations were applied to the hot loop:

1. **Tile-by-tile KGE scanline renderer (`kge.rs`):** decodes each scroll-plane tilemap entry,
   flip flags, tile row word, and palette base once per 8-pixel tile instead of once per pixel, and
   skips all-zero (transparent) tile/sprite rows in a single check.
2. **Fast-path KGE/timer/IRQ checks (`kge.rs`, `timers.rs`):** inline scanline-threshold guard,
   fast prescaler `t1_ticks == 0` early return in `tick_timers`, and single bitwise OR across the
   12 interrupt enable registers before scanning `IrqSource::ALL`.
3. **16/32-bit bus fast paths (`cart.rs`, `console.rs`):** direct `read16`/`read32` and
   `write16`/`write32` fast paths for CS0 ROM (`ReadArray` mode) and main Work RAM, placing the
   hottest memory regions first in `read8`/`write8`.
4. **Cold-path audio sample emission (`audio.rs`):** inline fast path for `T6w28::tick` and
   `Audio::tick` with `#[cold]` helpers for the 96 kHz PSG step and 48 kHz sample mixer.

## Measurements and Equivalence Verification

Every title below produced **bit-for-bit identical** picture (`pic`), audio (`snd`), and main RAM
(`ram`) hashes before and after optimization, and passed `ngpemu-dev reload <rom> 300`:

| Title | Mode | Before (`µs/frame`) | After (`µs/frame`) | Speedup | Effective FPS | Hash check (`pic` / `snd` / `ram`) |
|---|---|---:|---:|---:|---:|---|
| *Sonic The Hedgehog - Pocket Adventure* | NGPC | 933.8 | 751.2 | 1.24× | ~1,331 | Identical (`1b5dcc8dbcf094f7` / `b5a7f5c212d61f89` / `c780362ec9a3486a`) |
| *Metal Slug - 2nd Mission* | NGPC | 926.4 | 722.6 | 1.28× | ~1,384 | Identical (`87db6295ac38d132` / `b3146bf938d1637c` / `172ffb537d01548d`) |
| *SNK vs. Capcom - The Match of the Millennium* | NGPC | 973.9 | 803.3 | 1.21× | ~1,245 | Identical (`26d3c64a39aaaf5f` / `2bfb8743a2802466` / `58c1f3a7ceb0e681`) |
| *King of Fighters R-1* | NGP | 978.0 | 837.0 | 1.17× | ~1,195 | Identical (`24180ec1686f315c` / `b85b4daa98697d4b` / `f8db58ca8545c36c`) |

All four representative titles run at **20×–23× real time** (`<5%` of one CPU core at 60 Hz).
