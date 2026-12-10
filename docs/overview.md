# SNK Neo Geo Pocket and Neo Geo Pocket Color games

ngpemu runs SNK Neo Geo Pocket (monochrome) and Neo Geo Pocket Color cartridges straight from
`.ngp`, `.ngc`, `.npc`, or `.zip` files with no external BIOS file required. [Status](status.md)
says what works today.

## Where it comes from

ngpemu is our own implementation in Rust under MPL-2.0, written from public SNK Neo Geo Pocket and
Toshiba TLCS-900/H hardware documentation and tests rather than ported from another emulator.
[How it was made](how-it-was-made.md) and [the credits](../ATTRIBUTION.md) list every source used.

## What we added

- **Built-in NGP/NGPC BIOS replacement:** initializes system state, settings, and RTC defaults and
  handles BIOS system calls (`SWI 1` / `$FFFE00+` vectors) including flash saving, clock gear, and
  system font setup so players supply only their own games.
- **Unified K1GE and K2GE core:** runs both monochrome Neo Geo Pocket and Neo Geo Pocket Color
  cartridges with automatic hardware selection, manual model override, and selectable monochrome
  palettes.
- **Standard emuforge modes:** stepped deterministic core, versioned savestates, non-destructive
  JEDEC Flash save overlays, standalone app, libretro core, WebAssembly core, compatibility lab,
  and headless developer CLI.
