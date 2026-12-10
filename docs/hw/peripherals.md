# On-Chip Peripherals, Timers, MicroDMA, and RTC

The Neo Geo Pocket SoC integrates the `TMP95C061F` peripheral block in `$0000..=$00FF`.
Implemented in `crates/ngpemu-core/src/timers.rs`.

## Timers (`T0`–`T3`)

- Four 8-bit reloadable timers controlled by `TRUN` (`$0020`), `TREG0..3` (`$0022, $0023, $0026,
  $0027`), `T01MOD` (`$0024`), and `T23MOD` (`$0028`).
- Driven by the shared clock prescaler (`T1 = /128`, `T4 = /512`, `T16 = /2048`, `T256 = /32768`)
  or, for Timer 0 (`T01MOD[1:0] == 0`), by KGE HBlank (`TI0`), with optional `T0 -> T1` and
  `T2 -> T3` cascading for 16-bit intervals and per-scanline raster interrupts.
- Timer 3 overflow (`TO3`) also drives the Z80 sound CPU's `/INT` pin, clocking the audio driver
  independently of the TLCS-900/H `INTT3` interrupt priority.

## MicroDMA (`0`–`3`)

- Configured via `LDC` CPU control registers (`DMAS0..3` at `0x00..0x0C`, `DMAD0..3` at `0x10..0x1C`,
  `DMAC0..3` at `0x20..0x2C`, `DMAM0..3` at `0x22..0x2E`) and start vectors (`$007C..=$007F`).
- When a hardware interrupt matching an armed channel's start vector fires (commonly HBlank `0x10`
  for raster scroll/palette updates), microDMA performs one byte/word/long transfer, updates
  source/destination per `DMAM` mode bits, decrements `DMAC`, and raises `INTTC0..3` when the
  transfer count reaches zero.

## Interrupt Priority Controller (`$0070..=$007B`)

- Each interrupt source has a 3-bit priority level (`0` = disabled, `1..=6` = active priority) and
  a pending flip-flop bit. Writing `0` to the pending bit clears it.
- The CPU accepts the highest-priority pending interrupt with `level >= SR.IFF`.

## Real-Time Clock (`$0091..=$0097`) and Input (`$00B0`)

- **RTC:** Deterministic BCD calendar/clock starting at `2000-01-01 12:00:00` (Saturday) and
  advancing once per 60 emulated frames so runs stay reproducible across machines.
- **Input (`$00B0`):** Active-high 7-bit controller state (`Up`, `Down`, `Left`, `Right`, `A`, `B`,
  `Option`), plus power/battery status at `$00B1`.
