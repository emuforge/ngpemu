# ngpemu

ngpemu is an SNK Neo Geo Pocket (monochrome) and Neo Geo Pocket Color emulator core written from
public hardware documentation and tests in pure Rust. It includes its own open-source built-in
BIOS replacement, so your own cartridge file is the only file required.

These pages are built from the `docs/` folder of [the repository](https://github.com/emuforge/ngpemu)
at `main`. Per-game test results live in the
[compatibility database](https://emuforge.org/emulators/ngpemu/compatibility/), never in these pages.

## Ecosystem

ngpemu runs standalone and across the broader [emuforge](https://emuforge.org) ecosystem:

- **[emuforge frontend](https://emuforge.org/frontend/):** one multi-system app for Linux, macOS,
  Windows, Android, and iOS that downloads SHA-256-verified `forge-c` cores on demand and shares
  Flash saves and savestates with standalone builds.
- **[emuserver](https://emuforge.org/server/):** self-hosted server for your own game library with
  in-browser play, server streaming, cross-device save sync, and pairing with the emuforge app.
- **[wasmemu](https://emuforge.org/web/):** embeddable WebAssembly player (`<emuforge-player>`,
  `wasmemu-pack`) serving ngpemu's `stable` and `nightly` browser cores at `wasmemu.emuforge.org`.

## Using and building

- **[Using ngpemu](using.md)**: running cartridges, controls, menu settings, Flash saves, and
  platform notes.
- **[Status](status.md)**: implemented hardware subsystems and apps, commandments status, and known
  gaps.
- **[Features](features.md)**: emuforge base features, Neo Geo Pocket / Color hardware coverage,
  and default-built LCD extras.
- **[Development](development.md)**: building, `tools/check.sh`, `ngpemu-dev`, `ngpemu-lab`, and
  optional `--features firmware` boundary comparison.
- **[Releasing](releasing.md)**: CI workflows, published artifacts per platform, provenance
  attestations, and local release builds.
- **[Releases](releases.md)**: versioned release notes for stable tags.

## Design

- **[Architecture](architecture.md)**: crates, clocks, event-driven frame stepping, lazy Z80/audio
  catch-up, and inter-component interfaces.
- **[Performance](performance.md)**: core benchmarks, profiling, and bit-for-bit verified
  optimizations.
- **[Savestates](savestates.md)**: `forge-state` container format, versioned section table, and
  atomic validation rules.
- **[How it was made](how-it-was-made.md)**: owner decisions, agent work, public sources, and
  verification caveats.

## Hardware and formats

- **[The hardware](hw/README.md)**: system block diagram linking the Toshiba TLCS-900/H CPU,
  cartridges and JEDEC NOR Flash, K1GE/K2GE display processor, Z80/T6W28/DAC audio subsystem,
  TMP95C061F timers/microDMA/RTC peripherals, and the built-in BIOS replacement.

ngpemu is licensed under the Mozilla Public License 2.0 (`COPYING`). Full credits and sources are
in [Attribution](../ATTRIBUTION.md). No game, BIOS, or other console ROM data is included.
