# Toshiba TLCS-900/H CPU

The Neo Geo Pocket and Neo Geo Pocket Color use a custom Toshiba ASIC built around the
**TLCS-900/H** 16/32-bit CISC core (closely related to the `TMP95C061F`), clocked at **6.144 MHz**
with a software-controlled clock gear divider (`$0080`: `/1`, `/2`, `/4`, `/8`, `/16`).

Implemented in `crates/ngpemu-core/src/cpu.rs` from the public Toshiba TLCS-900/H CPU Architecture
Manual and TMP95C061F data sheet.

## Registers and Status

- **Four register banks** (`0..=3`, selected by `SR` bits `10..8` `RFP`), each holding four 32-bit
  general-purpose registers (`XWA`, `XBC`, `XDE`, `XHL`) addressable as 32-bit, 16-bit (`WA`/`QWA`),
  or 8-bit (`W`, `A`, `B`, `C`, `D`, `E`, `H`, `L`).
- **Four dedicated 32-bit registers** (`XIX`, `XIY`, `XIZ`, `XSP`), independent of `RFP`.
- **24-bit Program Counter** (`PC`, masked to `0x00FF_FFFF` for the 16 MiB address bus).
- **16-bit Status Register (`SR`)**: `SYSM` (bit 15, fixed 1 in MAX mode), `IFF[2:0]` (bits 14..12,
  interrupt mask level `0..=7`), `MAX` (bit 11, fixed 1), `RFP[1:0]` (bits 9..8), and flags `F`
  (`S`, `Z`, `H`, `V`, `N`, `C`) with alternate flags register `F'` (`EX F, F'`).
- **Interrupt nesting counter (`INTNEST`, control register `0x3C`)**: incremented when an interrupt
  is accepted and decremented by `RETI`.

## Instruction Set Coverage

- Primary opcodes `0x00..=0xFF`, including `PUSH`/`POP`, `CALL`/`CALR`/`RET`/`RETD`/`RETI`,
  `JR`/`JRL`, `EI`/`DI`, `HALT`, `INCF`/`DECF`/`LDF`, `LDX`, and `SWI 0..7`.
- Register-prefixed secondary opcodes (`0xC7..=0xCF`, `0xD7..=0xDF`, `0xE7..=0xEF`): ALU, `MUL`/
  `MULS`/`DIV`/`DIVS`, `DAA`, `EXTZ`/`EXTS`, `PAA`, `MIRR`, `MULA`, `BS1F`/`BS1B`, `LINK`/`UNLK`,
  `DJNZ`, `MINC1/2/4`, `MDEC1/2/4`, `SCC`, `LDC`, bit/carry operations, and variable shifts/rotates.
- Source-memory secondary opcodes (`0x80..=0xAF`, `0xC0..=0xC5`, `0xD0..=0xD5`, `0xE0..=0xE5`):
  register-indirect, displacement, indexed (`R32+R8`, `R32+R16`), pre-decrement `(-R32)`,
  post-increment `(R32+)`, block transfers (`LDI`/`LDIR`/`LDD`/`LDDR`), block compares
  (`CPI`/`CPIR`/`CPD`/`CPDR`), and `RLD`/`RRD`.
- Destination-memory secondary opcodes (`0xB0..=0xBF`, `0xF0..=0xF5`): loads, `LDA`, `POP`,
  memory bit/carry operations, conditional `JP cc`/`CALL cc`, and `RET cc` (`0xB0 0xF0..=0xFF`).

## Known Simplifications

- Per-instruction cycle counts approximate the Toshiba TLCS-900/H timing table without modeling
  internal instruction prefetch queue stalls or 8/16-bit external bus waitstates.
