# On-Chip Peripherals, Timers, MicroDMA, and RTC

The Neo Geo Pocket SoC integrates the `TMP95C061F` peripheral block in `$0000..=$00FF`.
Implemented in `crates/ngpemu-core/src/timers.rs`.

## Special Function Register map (`$0000..=$00FF`)

| Address | Register | Purpose |
|---|---|---|
| `$0020` | `TRUN` | Timer run control (bits `0..3` enable `T0..T3`; bit 7 enables prescaler) |
| `$0022`, `$0023` | `TREG0`, `TREG1` | 8-bit compare/reload registers for Timers 0 and 1 |
| `$0024` | `T01MOD` | Clock sources (`TI0` HBlank, `T1`, `T4`, `T16`) and `T0 -> T1` 16-bit cascade mode |
| `$0026`, `$0027` | `TREG2`, `TREG3` | 8-bit compare/reload registers for Timers 2 and 3 |
| `$0028` | `T23MOD` | Clock sources (`T1`, `T4`, `T16`, `T256`) and `T2 -> T3` 16-bit cascade mode |
| `$0029` | `TFFCR` | Timer 3 flip-flop (`TFF3`) control driving Z80 `/INT` |
| `$0070..=$007B` | `INTE*` | Interrupt priority levels (`0` disabled, `1..=6` active) and pending flip-flops |
| `$007C..=$007F` | `DMA0V..DMA3V` | MicroDMA start vectors for channels `0..3` |
| `$0080` | `SYSCR1` | CPU clock gear divider (`0`=/1, `1`=/2, `2`=/4, `3`=/8, `4`=/16) |
| `$0091..=$0097` | `RTC` | Deterministic BCD calendar/clock (`year`, `month`, `day`, `hour`, `minute`, `second`, `weekday`) |
| `$00A2`, `$00A3` | `DAC_R`, `DAC_L` | 8-bit unsigned direct PCM DAC outputs (right and left) |
| `$00B0` | `JOYPAD` | Active-high 7-bit controller state (`Up`, `Down`, `Left`, `Right`, `A`, `B`, `Option`) |
| `$00B1` | `POWER` | Power button / battery status register |
| `$00B8..=$00BC` | Sound / Z80 ctrl | `$B8` sound chip enable, `$B9` Z80 reset, `$BA` Z80 NMI, `$BC` shared comm latch |

## Timers (`T0` to `T3`) and prescaler

- Driven by the shared master prescaler (`T1 = /128`, `T4 = /512`, `T16 = /2048`, `T256 = /32768`)
  or, for Timer 0 (`T01MOD[1:0] == 0`), by KGE HBlank (`TI0`), with optional `T0 -> T1` and
  `T2 -> T3` cascading for 16-bit intervals and per-scanline raster interrupts.
- Timer 3 overflow (`TO3`) toggles `TFF3`; each falling edge asserts the Z80 sound CPU's `/INT`
  pin independently of the TLCS-900/H `INTT3` interrupt priority.

## MicroDMA (`0` to `3`) and interrupt priority controller

- Configured via `LDC` CPU control registers (`DMAS0..3` at `0x00..0x0C`, `DMAD0..3` at
  `0x10..0x1C`, `DMAC0..3` at `0x20..0x2C`, `DMAM0..3` at `0x22..0x2E`) and start vectors
  (`$007C..=$007F`).
- Each interrupt source in `$0070..=$007B` carries a 3-bit priority level (`0` disabled, `1..=6`
  active) and a pending bit (writing `0` clears it). The CPU accepts the highest-priority pending
  interrupt with `level >= SR.IFF`.

## Walkthrough: HBlank microDMA raster scrolling

1. During VBlank, a game loads a scanline scroll table address into `DMAS0`, points `DMAD0` at KGE
   `$8032` (`S1SO.H`), sets `DMAC0 = 152` and `DMAM0` to byte/increment-source mode, sets Timer 0
   to count `TI0` (every scanline, `TREG0 = 1`), and writes Timer 0's vector (`0x10`) to `DMA0V`
   (`$007C`).
2. At the end of each visible scanline (`0..=151`), `Kge::check_scanline` raises `hblank`, which
   calls `Peripherals::pulse_hblank()`.
3. Timer 0 matches `TREG0` and triggers `try_micro_dma(IrqSource::Timer0)`. Because channel 0's
   `start_vec` matches `0x10` and `DMAC0 > 0`, `Console` executes one memory transfer directly from
   `DMAS0` to `$8032`, updates `DMAS0` per `DMAM0`, decrements `DMAC0`, and consumes the Timer 0
   IRQ without interrupting the CPU.
4. When `DMAC0` reaches zero on line 151, microDMA raises `INTTC0` so the CPU knows the raster
   table has finished.

## Real-Time Clock (`$0091..=$0097`)

Deterministic BCD calendar/clock starting at `2000-01-01 12:00:00` (Saturday) and advancing once
per 60 emulated frames (`rtc.tick_frame()`) so runs stay reproducible across machines.

## Sources and known simplifications

- Toshiba *TMP95C061F Microcontroller Data Sheet*.
- Public NGP/NGPC community hardware notes (`$0080` clock gear, `$0091..$0097` RTC, `$00B0..$00BC`).
- Serial link (`SIO0`/`SIO1`) hardware registers are not yet active; BIOS `VECT_COM*` calls return
  clean no-partner status.
