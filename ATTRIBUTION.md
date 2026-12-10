# Attribution

**ngpemu is our own implementation, written from public documentation and tests,** and not a port
of another emulator. Our code is MPL-2.0 (`COPYING`). It is not called a clean room: AI agents
write it with a person, and what they learned in their training cannot be ruled out.
[How it was made](docs/how-it-was-made.md) says how, and
[the harness](https://github.com/emuforge/harness/blob/main/guides/from-scratch.md) has the general
rules.

It rests on the research of many people. They have no part in ngpemu: please report its problems
here, and not to them. If somebody is missing or something is wrong, please say so: that comes
first.

## The people whose research it rests on

- **Toshiba Corporation**, for the public TLCS-900/H CPU architecture manual, instruction set
  reference, and TMP95C061F microcontroller data sheet (timers, microDMA, interrupt controller,
  bus/memory map, and peripheral registers).
- **Zilog, Inc.**, for the public Z80 CPU user manual.
- **Texas Instruments** and **Toshiba**, for the public SN76489 programmable sound generator data
  sheet and public community notes on the Toshiba T6W28 stereo PSG and dual DAC extension.
- **The Neo Geo Pocket homebrew and preservation community** (including Flavor, Judge_, Koyote,
  Thor, Loic Petit, and contributors to public NGP/NGPC technical notes), for public documentation
  of the K1GE and K2GE display controllers, cartridge header format, JEDEC NOR Flash save commands,
  real-time clock registers, Z80 sound communication registers, and BIOS system call ABI.
- **SingleStepTests (`SingleStepTests/tlcs900h`, MIT)**, by Tom Harte and contributors, for
  single-instruction TLCS-900/H verification test cases (run from outside this repository when
  `$CHIP_TESTS` is set).

## Built-in BIOS replacement

ngpemu's built-in NGP/NGPC BIOS replacement is written from public hardware documentation, observed
behavior of games calling the BIOS interface from outside, and verified training-derived hypotheses
where games confirm them. No SNK BIOS ROM was ever disassembled or copied, and no original BIOS
bytes are in this repository.

## Not used

- The source code of any Neo Geo Pocket / Color emulator (including ares, Mednafen, Beetle NeoPop,
  NeoPop, RACE, MAME, Koyote, and BizHawk's NGP core), in any language or form, and any HDL/FPGA
  core.
- SNK's internal Neo Geo Pocket or Neo Geo Pocket Color BIOS ROMs or any disassembly of them.
- Leaked or confidential documents or SDKs.

## Crates that it is built with

`cargo deny check` checks that the license of each dependency is allowed (`deny.toml`).

| Crate | By | License | Used for |
|---|---|---|---|
| [forge](https://github.com/emuforge/forge) (`forge-z80`, `forge-state`, `forge-app`, `forge-libretro`, `forge-wasm`, `forge-sweep`, `forge-firmware`) | emuforge | MPL-2.0 (`forge-libretro` includes libretro types from `libretro.h`, MIT) | Z80 sound CPU, savestates, standalone app, libretro core, WebAssembly core, compatibility lab, and optional dev-only firmware boundary watcher |

This software is based in part on the work of the Independent JPEG Group (through the
`jpeg-encoder` crate, which writes screenshots).
