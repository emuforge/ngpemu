# ngpemu: rules for agents and humans

ngpemu is an SNK Neo Geo Pocket and Neo Geo Pocket Color emulator in Rust, written from public
hardware documentation and tests as part of [emuforge](https://emuforge.org). Start from the
[harness](https://github.com/emuforge/harness): it has
[the ten commandments](https://github.com/emuforge/harness/blob/main/guides/commandments.md)
that every core keeps, the
[spec](https://github.com/emuforge/harness/blob/main/guides/spec.md) every emulator meets, the
[rules](https://github.com/emuforge/harness/blob/main/guides/rules.md), how an emulator is written
[from scratch](https://github.com/emuforge/harness/blob/main/guides/from-scratch.md), how a
console's own program is
[replaced](https://github.com/emuforge/harness/blob/main/guides/firmware.md), and how
[cores and front ends](https://github.com/emuforge/harness/blob/main/guides/frontends.md) work
together. They all hold here. MUST, SHOULD and MAY are used as in RFC 2119.

- **From-scratch source rules (MUST):** Never read or copy the source code of any Neo Geo Pocket or
  Neo Geo Pocket Color emulator (including ares, Mednafen, Beetle NeoPop, NeoPop, RACE, MAME,
  Koyote, or BizHawk's NGP core), nor any HDL/FPGA core, nor leaked documents, nor SNK's internal
  BIOS ROMs or disassemblies of them. Every rule rests on public hardware documentation (Toshiba
  TLCS-900/H and TMP95C061F data sheets, Zilog Z80 documentation, public K1GE/K2GE/T6W28/Flash/BIOS
  ABI references), public test suites (`SingleStepTests/tlcs900h`), and what games do from outside.
  Pass these limits to every subagent.
- **Scope:** SNK Neo Geo Pocket (monochrome, K1GE) and Neo Geo Pocket Color (K2GE) cartridges
  (`.ngp`, `.ngc`, `.npc`, and `.zip`). Serial link cable / Dreamcast link is a planned later
  milestone.
- Keep all of `docs/` (`overview.md`, `README.md`, `using.md`, `status.md`, `features.md`,
  `development.md`, `releasing.md`, `releases.md`, `architecture.md`, `performance.md`,
  `savestates.md`, `how-it-was-made.md`, and `hw/*.md`) and `ROADMAP.md` in sync with code changes
  in the same piece of work (no HTML, no em dashes, no per-game compatibility counts, verified with
  `forge-docs check .`). Always update `docs/releases.md` on `main` before cutting a version tag
  ([documentation](https://github.com/emuforge/harness/blob/main/guides/documentation.md)).
- `ATTRIBUTION.md` credits every public document and test suite this rests on.

## Code

- Every crate has `#![forbid(unsafe_code)]` (except crates that require FFI or Android entry
  points, named here: `apps/ngpemu`, `apps/ngpemu-libretro`, and `apps/ngpemu-wasm`, using
  `forge`'s standard wrapping).
- `crates/ngpemu-core` is a pure library core with no front-end, window, audio device, gamepad,
  clock, random, filesystem, or thread dependencies. Several cores can run at once, and games can
  be unloaded and reloaded cleanly.
- One binary for each platform (`standalone`, `--core`, C API, libretro, plus WebAssembly) using
  `forge`'s standard wrapping (`forge-app`, `forge-libretro`, `forge-wasm`).
- Savestates use `forge-state` with versioned sections and backward-compatible readers. Every
  section layout has a test.
- Emulate the hardware. Never recognise a game to treat it specially.
- **Built-in BIOS replacement:** No external SNK BIOS file is ever needed, shipped, or used in
  tests. Our own replacement initializes hardware hand-off state and implements the public BIOS
  system calls from public documentation and observed cartridge behavior. The original BIOS can be
  watched only at its boundary from a developer's own console dump behind the optional `firmware`
  feature of `ngpemu-dev` (`forge-firmware`), never in the app, lab, or standard build.
- No guessed behavior without saying so: every hardware rule comments its public source, and any
  guess is marked as a guess in code and in `docs/status.md`.
- `//!` on every module and `///` on every public item.

## Tests

- Named as a sentence that must be true. Every fix comes with a test that fails without it. No test
  is weakened to make a check pass.
- Tests that need a person's own game pass with a printed note when the game is not present.

## Working

- Commit each milestone as it is built (scaffold/license/logo, CPU/bus, hardware subsystems with
  their `docs/hw/` pages, BIOS replacement/savestates, apps/lab/packages/CI, playtest fixes, and
  each optimization pass) once its tests pass. Never squash these milestones.
- `tools/check.sh` (format, clippy, tests, bins, licenses, markdown) MUST pass before every push.
  Say which checks ran and which did not.
- No AI attribution lines in commits. No comparison with other emulator projects.
