# Built-in BIOS Replacement

Real Neo Geo Pocket and Neo Geo Pocket Color consoles run a 64 KiB internal BIOS ROM mapped at
`$FF0000..=$FFFFFF` that initializes hardware, exposes system variables in `$006F80..=$006FFF`,
provides an interrupt trampoline table into `$006FB8..=$006FFC`, and implements system calls via
`$FFFE00..=$FFFE6B` (`SWI 1` / indirect call through the vector table).

`ngpemu` requires **no external BIOS file**. No SNK BIOS bytes or disassemblies were used.
`crates/ngpemu-core/src/bios.rs` synthesizes our own 64 KiB replacement from public hardware
documentation and observed cartridge behavior.

## Reset Hand-off State

| Component | Initial value |
|---|---|
| CPU registers | `XSP = $006C00`, `SR = $8800` (`SYSM=1, MAX=1, IFF=0, RFP=0`), `PC` and `XIX` = cartridge header `$20001C` (setting `XIX` to the ROM entry prevents uninitialized `(XIX+)` clears in retail games such as *Puyo Pop* from overwriting the `$0000..$00FF` SFR block) |
| System RAM (`$006C58..=$006C5B`, `$006F80..=$006FFF`) | Flash chip descriptors `$6C58`/`$6C59` (CS0/CS1 capacity: `0`=none, `1`=4 Mbit, `2`=8 Mbit, `3`=16 Mbit) and `$6C5A`/`$6C5B` (`1`=Toshiba); battery voltage `$6F80 = $03FF`, controller shadow `$6F82 = 0`, user boot `$6F84 = 0`, language `$6F87` (`0` Japanese / `1` English), OS version `$6F91` and color flag `$6F95` (`$00` mono / `$10` color) |
| User vector table (`$006FB8..=$006FFC`) | All 18 entries initialized to a safe BIOS `RETI` stub (`$FFF200`) |
| KGE display | Default full-screen window (`160×152`), VBlank IRQ enabled (`$8000 = $80`), K2GE background color enabled (`$8118 = $80`) with white default `BG_PAL[0]` (`$83E0 = $0FFF`) on color hardware, `$87E2 = $00` (color) or `$80` (monochrome), original 8×8 ASCII and Japanese kana font uploaded to `$A000..$AFFF` |
| Interrupt controller | `INT4` (VBlank) enabled at priority level `4` |

## Supported BIOS Vectors (`$FFFE00..=$FFFE6B` and `SWI 1`)

- `0x00` (`VECT_SHUTDOWN`): halts the CPU.
- `0x01` (`VECT_CLOCKGEARSET`): writes `RB3 & 7` to clock gear register `$0080`.
- `0x02` (`VECT_RTCGET`): writes 7 packed BCD RTC bytes to `(XHL3)`.
- `0x03`: reserved / no-op.
- `0x04` (`VECT_INTLVSET`): sets interrupt priority `RB3` for source `RC3`.
- `0x05` (`VECT_SYSFONTSET`): uploads our original 8×8 ASCII and Japanese kana font (`0x00..=0xFF`,
  including hiragana and JIS X 0201 half-width katakana) into KGE tile RAM (`$A000..$AFFF`) with
  foreground `RA3 & 3` and background `(RA3 >> 4) & 3`.
- `0x06..=0x08` (`VECT_FLASHWRITE`, `VECT_FLASHALLERS`, `VECT_FLASHERS`): programs or erases Flash
  blocks on CS0/CS1 (`RA3` = chip, `RB3` = block, `RBC3` = 256-byte count, `XHL3` = source,
  `XDE3` = destination offset), returning `RA3 = 0` on success.
- `0x09..=0x0B` (`VECT_ALARMSET`, `VECT_ALARMDOWNSET`, `VECT_FLASHPROTECT`): acknowledged (`RA3 = 0`).
- `0x0E` (`VECT_GEMODESET`): updates K2GE/K1GE mode bit `$87E2` bit 7 from `RA3`.
- `0x10..=0x1A` (`VECT_COM*`): stubbed cleanly as no link partner present (`VECT_COMGETDATA`
  `0x14` and `VECT_COMGETBUFDATA` `0x1A` return `RA3 = 0x01` `COM_BUF_EMPTY`; status calls return
  `0x00` bytes queued) so cartridges draining the serial receive queue never loop forever.

## Interrupt Trampolines

Hardware interrupt vectors (`$FFFF0C..=$FFFF80`) target BIOS stubs at `$FFF100..=$FFF13C` that
dispatch to the game's installed RAM vectors (`$006FB8..=$006FFC`). The VBlank trampoline (`INT4`)
copies `$00B0` into `$006F82` before entering `($006FCC)` so cartridges reading either address
receive current controller input.

## Limitations

- The startup splash logo and built-in calendar/settings menu are skipped; cartridges boot directly
  into their entry point.
- Because no physical Neo Geo Pocket with a flash cart or debug interface was available during
  bring-up, BIOS behavior rests on public documentation and headless verification against retail
  cartridges. `ngpemu-dev` includes an optional `firmware` feature (`forge-firmware`) so a
  developer with their own console dump can compare calls at the boundary.
