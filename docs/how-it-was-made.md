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
| Hardware survey, implementation, documentation, optimization, and verification | Agents, reviewed by owner |

## How it was built

1. **Survey and logo proposals:** Surveyed Neo Geo Pocket / Color emulators, licenses, and public
   hardware documentation (Toshiba TLCS-900/H & TMP95C061F data sheets, K1GE/K2GE/T6W28/BIOS ABI
   references). Drew four original logo proposals inspired by the Platinum Blue Neo Geo Pocket
   Color with `np` for the icon; the owner chose Proposal A (`ngpemu-text.svg`, `ngpemu-icon.svg`,
   `ngpemu-mark.svg`).
2. **Scaffold and license (`c6255c4`):** Initialized `ngpemu` and `ngpemu-compatibility` under
   MPL-2.0 with from-scratch source rules, logo, and baseline documentation before any emulator
   code.
3. **TLCS-900/H CPU (`74d5a23`):** Implemented the 8/16/32-bit Toshiba TLCS-900/H core from the
   Toshiba data sheet with unit tests covering register banks, addressing modes, ALU/flags,
   multiply/divide, DAA, block transfers, and interrupt frames.
4. **Hardware subsystems (`c3f65d9`):** Built the cartridge/JEDEC NOR Flash chip and `NGPF` sparse
   save overlay (`cart.rs`), K1GE/K2GE 160×152 scanline renderer (`kge.rs`), Z80 (`forge-z80`) +
   Toshiba T6W28 stereo PSG + dual PCM DAC audio (`audio.rs`), and TMP95C061F timers/microDMA/IRQ/
   RTC (`timers.rs`).
5. **Built-in BIOS replacement, savestates, and workspace apps (`5777df2`, `4a0a785`):** Created an
   original 64 KiB HLE BIOS replacement (including original 8×8 ASCII font, `$FFFE00` vector table,
   and `$FFF100` interrupt trampolines), versioned `forge-state` savestates, and all five workspace
   apps (`ngpemu`, `ngpemu-libretro`, `ngpemu-wasm`, `ngpemu-lab`, `ngpemu-dev`).
6. **Retail library bring-up (`f2f8df6`, `89ce207`, `f7139ea`, `1c246f2`, `e52b84e`):** Tested
   against the owner's retail NGP and NGPC cartridges, uncovering and fixing six subtle hardware
   and BIOS-ABI bugs (each paired with regression unit tests):
   - Aligned all 27 BIOS vectors (`0x00..=0x1A`, `$FFFE00..=$FFFE6B`) after noticing Flash erase
     calls were off by one index.
   - Corrected `LDCF`/`ANDCF`/`ORCF`/`XORCF`/`STCF` immediate vs register `A` secondary opcodes and
     byte `MUL`/`MULS`/`DIV`/`DIVS` destination register codes (`1=WA, 3=BC, 5=DE, 7=HL`,
     `0/2/4/6=QWA..QHL`).
   - Wired Timer 3 overflow (`TO3`) to Z80 `/INT` (`IM 1`, `$0038`) and fixed `$00B8` (sound chip)
     vs `$00B9` (Z80 run/reset), waking ~50 sound-driver-synchronized titles.
   - Returned `COM_BUF_EMPTY` (`0x01`) from `VECT_COMGETDATA` (`0x14`) and `VECT_COMGETBUFDATA`
     (`0x1A`) so games draining the serial receive queue do not spin forever.
   - Initialized `XIX` to the cartridge entry point at BIOS hand-off so uninitialized `(XIX+)`
     tilemap clears (observed in *Puyo Pop*) do not overwrite `$0000..$00FF` SFRs.
   - Populated BIOS Flash chip descriptors (`$6C58..$6C5B`: CS0/CS1 capacity and Toshiba type) so
     SNK Flash-library games (*Sonic Pocket Adventure*, *Big Bang Pro Wrestling*) pass save checks.
7. **Compatibility lab and optimization (`e0dbaec`, `c173b78`):** Built the 113-release retail
   catalog (`apps/ngpemu-lab/games.tsv`), verified determinism and savestate reload fidelity via
   `ngpemu-lab steady`, swept all 113 retail releases, and optimized KGE scanlines, bus fast paths,
   timer/IRQ checks, and audio ticking with 100% identical frame/audio/RAM hashes
   ([Performance](performance.md)).

## What this can and cannot show

No Neo Geo Pocket hardware with a flash cartridge or debug interface was available during
development, so hardware rules rest on public documentation, unit tests, and headless verification
against retail cartridges. `ngpemu-dev` includes an optional `--features firmware` build for a
developer with their own console dump to compare BIOS calls at the boundary.
