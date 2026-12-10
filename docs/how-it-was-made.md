# How it was made

`ngpemu` is our own implementation in Rust under MPL-2.0, written from public SNK Neo Geo Pocket
and Toshiba TLCS-900/H hardware documentation and tests rather than ported from another emulator.
See [ATTRIBUTION.md](../ATTRIBUTION.md) and
[from scratch](https://github.com/emuforge/harness/blob/main/guides/from-scratch.md) for the source
rules and credits.

## Decisions and work

| Decision or task | Who |
|---|---|
| Scope (Neo Geo Pocket monochrome and Neo Geo Pocket Color; serial link deferred to roadmap) | Owner |
| Implementation approach (from scratch) and license (MPL-2.0) | Owner |
| Logo choice (Proposal A: Platinum Blue NGPC handheld silhouette with `np` icon) | Owner |
| Compatibility database scope (licensed retail NGP and NGPC releases only) | Owner |
| Hardware survey, implementation, documentation, and verification | Agents, reviewed by owner |

## How it was built

1. **Survey and logo proposals:** Surveyed Neo Geo Pocket / Color emulators, licenses, public
   hardware documentation (Toshiba TLCS-900/H & TMP95C061F data sheets, K1GE/K2GE/T6W28/BIOS ABI
   references), CPU test vectors (`SingleStepTests/tlcs900h`, MIT), and TAS movie coverage. Drew
   four original logo proposals inspired by the Platinum Blue Neo Geo Pocket Color with `np` for
   the icon; the owner chose Proposal A (`ngpemu-text.svg`, `ngpemu-icon.svg`, `ngpemu-mark.svg`).
2. **Scaffold and license:** Initialized `ngpemu` and `ngpemu-compatibility` under MPL-2.0 with
   from-scratch source rules, logo, and initial documentation committed before any emulator code.

## What this can and cannot show

No Neo Geo Pocket hardware with a flash cartridge or debug interface was available during
development, so hardware rules rest on public documentation, unit tests, `SingleStepTests/tlcs900h`,
and headless verification against retail cartridges.
