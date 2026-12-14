# Features

ngpemu implements the
[base](https://github.com/emuforge/harness/blob/main/guides/commandments.md#the-base) shared by
emuforge emulators alongside SNK Neo Geo Pocket and Neo Geo Pocket Color hardware emulation.
**State** is *done*, *started*, *planned*, or *not for this console* with the reason.

## The base

| Feature | State |
|---|---|
| Standalone app, `--control`, `--core`, dual-export libretro + `forge-c` (`emuforge.h`) | done |
| Zero-import WebAssembly core (`apps/ngpemu-wasm`) | done |
| Boot directly from cartridge image (`.ngp`, `.ngc`, `.npc`, `.zip`) without proprietary BIOS | done |
| Shared `forge-app` menu overlay: pause, savestates, controls, settings, reset, quit | done |
| Window, fullscreen, aspect ratio (`160:152`), integer scaling, VSync, FPS display, screenshots | done |
| Audio output (48 kHz Stereo or Mono) and volume control | done |
| Hot-plugged gamepad and keyboard support with remappable controls | done |
| Console saves (non-destructive 4 KiB `NGPF` JEDEC NOR Flash overlays) | done |
| Ten savestate slots with thumbnails, `--state` boot, and 12 KiB system RAM inspection hook | done |
| Settings persisted between runs and applied live where hardware allows | done ([Using ngpemu](using.md#settings)) |
| Rewind and fast forward | done |
| 3D picture options, widescreen, rumble, disc drive, CPU back end | not for this console: 2D `160x152` cartridge handheld with no rumble motor |

## The console's hardware

| Hardware | State |
|---|---|
| Toshiba TLCS-900/H main CPU (6.144 MHz): 8/16/32-bit ISA, 4 register banks, clock gear (`$0080`) | done |
| TMP95C061F timers `T0` to `T3` (`TI0` HBlank, `TO3`/`TFF3` -> Z80 `/INT`), 4 microDMA channels, interrupt priority controller | done |
| Zilog Z80 sound CPU (3.072 MHz via `forge-z80`), 4 KiB shared RAM (`$7000..$7FFF`), IRQ/NMI, comm latch (`$00BC`) | done |
| Toshiba T6W28 stereo PSG (3 tone channels, 15-bit LFSR noise, L/R attenuation) and dual 8-bit direct PCM DACs | done |
| K1GE monochrome display (`160x152`, 8 shades, 2 scroll planes, 64 sprites, 6 selectable palettes) | done |
| K2GE color display (`160x152`, 12-bit `0x0BGR` color, 4,096 colors, K1GE backward-compat mode) | done |
| Cartridge Flash ROM (`CS0` `$200000..$3FFFFF`, `CS1` `$800000..$9FFFFF`, up to 32 Mbit) and JEDEC NOR Flash erase/program | done |
| Real-time clock (deterministic BCD calendar `$0091..$0097`) | done |
| Built-in NGP/NGPC BIOS replacement (boot hand-off, Flash descriptors, 8x8 ASCII + kana font, `SWI 1` / `$FFFE00..$FFFE6B` `VECT_*`) | done |
| Controls and system settings (`Console Model`, `System Language`, `Monochrome Palette`, `Audio Output`) | done |
| Serial link cable (`SIO0`/`SIO1`) and Dreamcast link | planned (clean no-partner stubs today) |

## Extras

[Extras](https://github.com/emuforge/harness/blob/main/guides/commandments.md#extras) are optional
crates outside the pure core, built by default in `apps/ngpemu` behind the removable `lcd` Cargo
feature:

| Extra | Cargo feature | State |
|---|---|---|
| `LCD Color Correction` (`Off`, `Neo Geo Pocket Color`), `Dark Filter` (`Off`, `10%` to `50%`), and `Frame Blending` (`Off`, `Simple (50:50)`, `Smart`, `LCD Ghosting`) via `forge-extra-lcd` | `lcd` | done (zero-cost pass-through when `Off`) |
| Custom shaders, cheats | none | planned |
