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
  original ASCII and Japanese kana system fonts so players supply only their own games
  ([BIOS](hw/bios.md)).
- **Unified K1GE and K2GE core:** runs both monochrome Neo Geo Pocket and Neo Geo Pocket Color
  cartridges with automatic hardware selection, manual model override, and selectable monochrome
  palettes.
- **Fast deterministic core:** runs at 285 to 372 us/frame (about 45x to 59x real time on an AMD
  Ryzen 9 5950X, 1.47x to 1.65x faster than our earlier Pass 2 build with bit-for-bit identical
  picture, audio, and RAM hashes) through event-driven CPU/timer batching, direct memory fast paths,
  and a KGE active-sprite cache. These figures measure headless stepped execution without display
  presentation or audio-device output ([Performance](performance.md)).
- **Standard emuforge modes:** stepped deterministic core, versioned savestates, non-destructive
  JEDEC Flash save overlays, standalone app, libretro core, WebAssembly core, compatibility lab,
  and headless developer CLI.
