# Features

Every emuforge core has the
[base](https://github.com/emuforge/harness/blob/main/guides/commandments.md#the-base)
and emulates the console's hardware that games use. Anything beyond that is an
[extra](https://github.com/emuforge/harness/blob/main/guides/commandments.md#extras).

## The base

| Feature | State | Notes |
|---|---|---|
| Standalone app (`forge-app`) | done | Launches `.ngp`, `.ngc`, `.npc`, and `.zip` directly; window, 48 kHz audio, gamepads, keyboard, `forge-menu` overlay. |
| Standard CLI flags | done | `--fullscreen`, `--state`, `--data-dir`, `--log`, `--version`, `--help`, `--frames`, `--screenshot-at`, `--screenshot-dir`. |
| Shared button mapping | done | Standard emuforge layout for thumbstick (D-pad), A, B, and Option; remappable in menu and front ends. |
| Picture & audio controls | done | Aspect ratio, integer scaling, VSync, FPS counter, screenshots, volume via `forge-app`. |
| Saves & savestates | done | Non-destructive JEDEC Flash save overlays (`NGPF`), 10 versioned `forge-state` savestate slots with thumbnails. |
| Rewind & fast forward | planned | Waiting on forge's shared stepped-core rewind; fast forward via `forge-app`. |
| Libretro & WebAssembly cores | done | `apps/ngpemu-libretro` and `apps/ngpemu-wasm` adapters over `ngpemu::CORE`. |
| Compatibility lab | done | `apps/ngpemu-lab` on `forge-sweep` (`identify`, `steady`, `sweep`, `summary`, `pack`) with 113 retail releases. |
| 3D / widescreen / rumble / disc drive | not for this console | 2D 160×152 handheld with cartridge Flash ROM and no rumble motor. |

## Console hardware

| Hardware | State | Notes |
|---|---|---|
| Toshiba TLCS-900/H main CPU (6.144 MHz) | done | Full 8/16/32-bit ISA, 4 register banks, clock gear divider (`$0080`), power modes. |
| TMP95C061F timers, microDMA & interrupts | done | 8/16-bit timers `T0`–`T3`, `TO3` -> Z80 `/INT`, 4 microDMA channels, interrupt priority controller, watchdog. |
| Zilog Z80 sound CPU (3.072 MHz) | done | `forge-z80` with 4 KiB shared RAM (`$7000–$7FFF`), IRQ/NMI, comm latch (`$00BC`). |
| Toshiba T6W28 stereo PSG & dual DACs | done | Dual-SN76489 stereo tone/noise channels plus left/right direct DACs (`$00A2`/`$00A3`). |
| K1GE monochrome display (NGP) | done | 160×152, 8 grayscale shades, 2 scroll planes, 64 sprites with chaining, windowing, 4 selectable palettes. |
| K2GE color display (NGPC) | done | 160×152, 12-bit RGB (4,096 colors), K1GE backward-compat mode. |
| Cartridge Flash ROM & saves | done | CS0 (`$200000–$3FFFFF`) and CS1 (`$800000–$9FFFFF`) up to 32 Mbit; JEDEC Flash sector erase/program. |
| Real-time clock (RTC) | done | Deterministic BCD clock/calendar registers (`$0091–$0097`). |
| Built-in NGP/NGPC BIOS replacement | done | Reset hand-off, Flash descriptors (`$6C58–$6C5B`), system font, system variables (`$6F80–$6FFF`), and `SWI 1` / `$FFFE00..$FFFE6B` `VECT_*` calls; no proprietary BIOS required. |
| Controls & settings | done | 8-way thumbstick, A, B, Option; Console Model (Auto / NGPC / NGP), System Language (English / Japanese), Monochrome Palette (Grayscale / Red / Green / Blue). |
| Serial link cable (`SIO0`/`SIO1`) | planned | Clean no-partner stubs today; two-console link and Dreamcast link planned for a later milestone. |
