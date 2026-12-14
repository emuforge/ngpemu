# K1GE and K2GE Display Processor

The original Neo Geo Pocket uses the monochrome **K1GE** display controller (8 grayscale shades),
while the Neo Geo Pocket Color upgrades to the backward-compatible **K2GE** (12-bit `0x0BGR` RGB
palette, 4,096 colors, up to 146 colors per scanline).

Implemented in `crates/ngpemu-core/src/kge.rs`.

## Timing and geometry

- **Visible resolution:** `160 x 152` pixels.
- **Scanlines:** `199` per frame (`0..=151` visible, `152..=198` VBlank), `515` TLCS-900/H master
  cycles per scanline (`102,485` cycles/frame, `59.9502 Hz` at 6.144 MHz).
- **Interrupts:** `$8000` bit 7 enables VBlank (`INT4`) at scanline 152; bit 6 enables HBlank,
  and each visible scanline pulses `TI0` (Timer 0 external clock) for raster effects.

## Memory and register map (`$008000..=$00BFFF`)

| Address range | Purpose |
|---|---|
| `$8000` | Display interrupt control: bit 7 = VBlank IRQ (`INT4`) enable, bit 6 = HBlank enable |
| `$8002..=$8005` | Display window origin and size (`WBA.H`, `WBA.V`, `WSI.H`, `WSI.V`) |
| `$8008..=$8009` | Current raster position (`RAS.H`, `RAS.V`) |
| `$8010` | Status register: bit 7 = character-over flag, bit 6 = VBlank active |
| `$8012` | 2D control: bit 7 = negative/invert display, bits `2..0` = out-of-window color index |
| `$8020..=$8021` | Global sprite position offset (`PO.H`, `PO.V`) |
| `$8030` | Scroll priority (`PF`: bit 7 selects Scroll 1 vs Scroll 2 in front) |
| `$8032..=$8035` | Scroll Plane 1 (`S1SO.H`, `S1SO.V`) and Scroll Plane 2 (`S2SO.H`, `S2SO.V`) offsets |
| `$8100..=$8118` | K1GE monochrome palettes (`$8100..$8117`) and K2GE background color control (`$8118`, bit 7 enable + color index) |
| `$8200..=$83FF` | K2GE 12-bit `0x0BGR` palettes: sprites (`$8200..$827F`), Scroll 1 (`$8280..$82FF`), Scroll 2 (`$8300..$837F`), background (`$83E0..$83EF`), window (`$83F0..$83FF`) |
| `$87E2` | Compatibility mode select: bit 7 = `0` (K2GE color) or `1` (K1GE monochrome mode) |
| `$8800..=$88FF` | 64 sprite attribute entries (4 bytes each: tile, flags/chain/priority/flip, X, Y) |
| `$8C00..=$8C3F` | K2GE sprite 4-bit palette indices (`0..15`, one byte per sprite) |
| `$9000..=$97FF` | Scroll Plane 1 tilemap (`32 x 32` 16-bit entries: tile index, H/V flip, palette) |
| `$9800..=$9FFF` | Scroll Plane 2 tilemap (`32 x 32` 16-bit entries) |
| `$A000..=$BFFF` | 512 character tiles (2bpp, 16 bytes per `8 x 8` tile; `$A000..$AFFF` preloaded with built-in BIOS font) |

## Walkthrough: rendering one visible scanline

1. At the end of each visible scanline (`0..=151`), `Kge` latches the display window
   (`WBA.H..WBA.H+WSI.H`, `WBA.V..WBA.V+WSI.V`) and fills out-of-window pixels with the window
   border color.
2. Inside the window, pixels initialize to the K2GE background color (when `$8118` bit 7 is set)
   or monochrome background shade 0.
3. Active sprites are evaluated from the cached 64-sprite table (rebuilt lazily only when `$8800..`
   or `$8C00..` is modified), resolving relative H/V chaining (`H.chain`/`V.chain`) and adding the
   global offset (`$8020..$8021`). Lower sprite indices take precedence over higher indices.
4. Pixels composite in hardware priority order:
   - Priority 1 sprites (behind both scroll planes).
   - Back scroll plane (Scroll 2 when `$8030` bit 7 is clear, Scroll 1 when set).
   - Priority 2 sprites (between the two scroll planes).
   - Front scroll plane.
   - Priority 3 sprites (in front of both scroll planes).
5. In K1GE monochrome mode (`$87E2` bit 7 = 1 or monochrome hardware), 3-bit shade indices map
   through the active 8-shade palette (`Grayscale`, `Red`, `Green`, `Blue`, `Amber`, or `Olive`).
   In `apps/ngpemu`, the optional `forge-extra-lcd` pass can apply NGPC color correction, a
   reflective dark filter, and frame blending to the RGBA output.

## Sources and known simplifications

- Public NGP/NGPC community documentation (K1GE / K2GE register and tilemap specifications).
- Scanlines are rendered once per line at HBlank rather than mid-scanline dot-by-dot.
