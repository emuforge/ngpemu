# K1GE and K2GE Display Processor

The original Neo Geo Pocket uses the monochrome **K1GE** display controller (8 grayscale shades),
while the Neo Geo Pocket Color upgrades to the backward-compatible **K2GE** (12-bit `0x0BGR` RGB
palette, 4,096 colors, up to 146 colors per scanline).

Implemented in `crates/ngpemu-core/src/kge.rs`.

## Timing and Geometry

- **Visible resolution:** `160 × 152` pixels.
- **Scanlines:** `199` per frame (`0..=151` visible, `152..=198` VBlank), `515` TLCS-900/H clock
  cycles per scanline (`102,485` cycles/frame, ~59.95 Hz at 6.144 MHz).
- **Interrupts:** `$8000` bit 7 enables VBlank (`INT4`) at scanline 152; bit 6 enables HBlank,
  and each visible scanline pulses `TI0` (Timer 0 external clock) for raster effects.

## Layers and Memory Map (`$008000..=$00BFFF`)

- **Display window (`$8002..=$8005`):** Crops the active image to `(WBA.H, WBA.V, WSI.H, WSI.V)`,
  filling out-of-window pixels with the out-of-window color (`$8012` bits `2..0` / `$83F0..=$83FF`).
- **Scroll Planes 1 & 2 (`$9000..=$97FF`, `$9800..=$9FFF`):** Two `32 × 32` tilemaps with
  per-plane scroll offsets (`$8032..=$8035`), H/V flip, 9-bit tile index (`512` 2bpp tiles in
  `$A000..=$BFFF`), and front/back priority toggle (`$8030` bit 7).
- **Sprites (`$8800..=$88FF` + `$8C00..=$8C3F`):** 64 `8 × 8` sprites with global offset
  (`$8020..=$8021`), relative H/V chaining, H/V flip, 3 visible priority levels (behind both planes,
  between planes, in front of both planes), and lower-index-first precedence.
- **Mode selection (`$87E2`):** Bit 7 selects K2GE color mode (`0`) or K1GE monochrome
  compatibility mode (`1`), rendered through selectable 8-shade palettes (`Grayscale`, `Red`,
  `Green`, `Blue`).

## Known Simplifications

- Scanlines are rendered once per line at HBlank rather than mid-scanline dot-by-dot.
