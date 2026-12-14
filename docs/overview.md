# SNK Neo Geo Pocket and Neo Geo Pocket Color games, with built-in BIOS

ngpemu plays SNK Neo Geo Pocket (monochrome) and Neo Geo Pocket Color cartridges straight from
`.ngp`, `.ngc`, `.npc`, or `.zip` files. **There is no proprietary SNK BIOS ROM to supply:**
ngpemu includes its own built-in BIOS replacement handling boot hand-off, Flash saving, clock gear,
and original ASCII and Japanese kana fonts, so **your own game is the only file it needs**.

Builds are published for Linux (x86-64 and arm64, glibc and musl), macOS (universal), iOS (arm64),
Windows (x86-64), Android (arm64), libretro / `forge-c`, and WebAssembly. [Status](status.md) says
what is implemented and where the known gaps are.

## Where it comes from

ngpemu is our own implementation in pure Rust under MPL-2.0, written from public Toshiba
TLCS-900/H, TMP95C061F, Zilog Z80, and SNK Neo Geo Pocket hardware documentation and tests rather
than ported from another emulator. [How it was made](how-it-was-made.md) and
[Attribution](../ATTRIBUTION.md) list every source used.

## What we added

- **Built-in NGP/NGPC BIOS replacement:** Initializes system hand-off state, Flash chip
  descriptors, RTC defaults, interrupt trampolines, and `SWI 1` / `$FFFE00+` system calls with an
  original 8x8 ASCII and Japanese kana system font ([Built-in BIOS](hw/bios.md)).
- **Unified K1GE and K2GE core:** Runs both monochrome Neo Geo Pocket and Neo Geo Pocket Color
  cartridges with automatic hardware selection, manual model override, live English/Japanese system
  language, and six selectable monochrome palettes (`Grayscale`, `Red`, `Green`, `Blue`, `Amber`,
  `Olive`).
- **Fast deterministic core:** Runs at 285 to 372 us/frame (about 45x to 59x real time on an AMD
  Ryzen 9 5950X, 1.47x to 1.65x faster than our earlier Pass 2 build with bit-for-bit identical
  picture, audio, and RAM hashes) via event-driven CPU/timer batching, lazy Z80/audio catch-up,
  and a KGE active-sprite cache. These figures measure headless stepped execution without display
  presentation or audio-device output ([Performance](performance.md)).
- **Default-built LCD extras and non-destructive Flash saves:** Optional `forge-extra-lcd` color
  correction, reflective dark filter, and frame blending (`lcd` feature), plus sparse 4 KiB `NGPF`
  JEDEC NOR Flash save overlays that never modify player ROM files ([Using ngpemu](using.md)).
