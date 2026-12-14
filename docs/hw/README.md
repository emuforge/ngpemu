# The hardware

How the SNK Neo Geo Pocket (monochrome) and Neo Geo Pocket Color hardware and cartridges work, and
how ngpemu emulates them in pure Rust. Each page documents what the code implements, its register
or memory map, step-by-step hardware flows, its public sources, and any known gaps or guesses.

## Hardware map

```text
                       6.144 MHz Master Clock
                                 |
       +-------------------------+-------------------------+
       |                         |                         |
  Clock Gear (/1..16)        Master (1:1)             Audio (/2 = 3.072 MHz)
       |                         |                         |
  +----+------------+     +------+-----------+      +------+--------------+
  |  TLCS-900/H CPU |<--->| K1GE / K2GE LCD  |      | Zilog Z80 (forge)   |
  |   16/32-bit     |     | 160x152, 16 KiB  |      | 4 KiB Shared RAM    |
  |   [hw/cpu.md]   |     |   [hw/kge.md]    |      | T6W28 Stereo PSG +  |
  +--+----+----+----+     +--------+---------+      | Dual 8-bit PCM DACs |
     |    |    |                   | TI0 (HBlank)   |   [hw/audio.md]     |
     |    |    |                   v                +----------+----------+
     |    |    |          +--------+---------+                 ^
     |    |    +--------->| TMP95C061F SFRs  |--- TO3/TFF3 ----+ (/INT)
     |    |               | T0-T3, uDMA, IRQ |
     |    |               | BCD RTC, Input   |
     |    |               |[hw/peripherals.md]
     |    |               +------------------+
     |    |
     |    +-----> CS0 ($200000) & CS1 ($800000) JEDEC NOR Flash [hw/cartridge.md]
     +----------> Built-in 64 KiB BIOS Replacement ($FF0000)    [hw/bios.md]
```

## Subsystems

- **[Toshiba TLCS-900/H CPU](cpu.md):** 6.144 MHz 16/32-bit CISC core, 4 register banks, full
  24-bit memory map, clock gear, and instruction coverage.
- **[Cartridges and JEDEC NOR Flash](cartridge.md):** CS0/CS1 ROM mapping up to 32 Mbit, header
  layout, Toshiba/AMD JEDEC erase/program state machine, and non-destructive 4 KiB `NGPF` save
  overlays.
- **[K1GE and K2GE Display Processor](kge.md):** `160x152` timing, `$8000..$BFFF` VRAM and
  register map, dual scroll planes, 64 sprites with chaining, windowing, 12-bit color, monochrome
  palettes, and scanline render walkthrough.
- **[Audio Subsystem (Z80, T6W28 PSG, and Dual DACs)](audio.md):** 3.072 MHz Z80 sound CPU,
  `$4000`/`$4001` T6W28 stereo PSG (15-bit LFSR noise), direct PCM DACs, `TO3`/`TFF3` timer tick,
  and TLCS-900/H <-> Z80 communication walkthrough.
- **[On-Chip Peripherals, Timers, MicroDMA, and RTC](peripherals.md):** `TMP95C061F` SFRs, timers
  `T0` to `T3`, 4 microDMA channels, interrupt priority controller, deterministic BCD RTC, and
  HBlank microDMA raster walkthrough.
- **[Built-in BIOS Replacement](bios.md):** Reset hand-off state, Flash chip descriptors, 8x8 ASCII
  and Japanese kana font, `SWI 1` / `$FFFE00..$FFFE6B` `VECT_*` system calls, and interrupt
  trampolines.
