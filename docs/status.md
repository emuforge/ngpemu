# Status

What works today, and what does not. [Roadmap](../ROADMAP.md) says what comes next. What games do
on `ngpemu` belongs in its compatibility database on `emuforge.org`, and never here.

## The console

| Subsystem | State | Details |
|---|---|---|
| Toshiba TLCS-900/H CPU | planned | Scaffold only; CPU implementation comes next. |
| Memory, cartridges & Flash saves | planned | 24-bit bus, CS0/CS1 ROM mapping, JEDEC NOR Flash save overlays. |
| Timers, microDMA, interrupts & RTC | planned | TMP95C061F timers `T0`–`T3`, microDMA, interrupt controller, BCD RTC. |
| Display (K1GE / K2GE) | planned | 160×152 scanline renderer for monochrome NGP and color NGPC modes. |
| Audio (Z80 + T6W28 + DACs) | planned | `forge-z80` sound CPU, stereo T6W28 PSG, and dual direct DACs at 48 kHz. |
| Built-in BIOS replacement | planned | Reset hand-off, system font, and `SWI 1` / `$FFFE00+` system calls. |
| Savestates | planned | Versioned `forge-state` sections. |
| Serial / link port | planned | Deferred to a later milestone. |

## The app

- Standalone (`apps/ngpemu`), libretro (`apps/ngpemu-libretro`), WebAssembly (`apps/ngpemu-wasm`),
  compatibility lab (`apps/ngpemu-lab`), and developer CLI (`apps/ngpemu-dev`) are planned.

## Commandments not kept yet

[What every core has to have](https://github.com/emuforge/harness/blob/main/guides/commandments.md),
and what is still missing here:

| Commandment | Missing |
|---|---|
| 1–9 | Initial scaffold only; core emulation, front ends, savestates, lab, and verification are in progress. |

## Known gaps and guesses

- None yet — implementation has not started.
