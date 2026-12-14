# Architecture

How ngpemu is structured, how its processors and chips keep time, what runs in every frame, how
subsystems interact, and what the core exposes to front ends.

## Workspace layout

| Crate / App | Layer | Purpose |
|---|---|---|
| `crates/ngpemu-core` | Machine | Pure-Rust, `#![forbid(unsafe_code)]` hardware core: TLCS-900/H CPU (`cpu.rs`), K1GE/K2GE display (`kge.rs`), Z80 (`forge-z80`) + T6W28 + dual DAC audio (`audio.rs`), TMP95C061F timers/microDMA/IRQ/RTC (`timers.rs`), cartridge & JEDEC NOR Flash (`cart.rs`), built-in BIOS replacement (`bios.rs`), versioned savestates (`state.rs`), and console loop (`console.rs`) |
| `apps/ngpemu` | Front end | Standalone desktop/mobile app (`forge-app`), `--control`, `--core`, core settings, default-built `forge-extra-lcd` options (`lcd` feature), automatic `NGPF` Flash save persistence, and `CORE` static export |
| `apps/ngpemu-libretro` | Core ABI | Dual-export `cdylib` (`forge-libretro` `retro_*` + `forge-c` v0.2 `emuforge_*`) with embedded NGP controller SVG/layout, icon, and cartridge header identification |
| `apps/ngpemu-wasm` | Web | Zero-import `wasm32-unknown-unknown` core (`forge-wasm` over `ngpemu::CORE`) |
| `apps/ngpemu-lab` | QA | Compatibility lab (`forge-sweep`) with the retail NGP/NGPC release catalog (`games.tsv`) |
| `apps/ngpemu-dev` | Dev | Headless developer CLI (`run`, `core`, `verify`, `reload`, `shot`, `wav`, `diag`, `trace`) plus optional `--features firmware` (`--firmware PATH`) real-BIOS boundary testing |

## Clocks and timing

The TLCS-900/H master clock (`6.144 MHz`) drives every subsystem in the handheld:

| Clock domain | Divider | Frequency | Per scanline | Per frame (199 lines) | Role |
|---|---|---|---|---|---|
| Master clock | 1 | 6.144 MHz | 515 cycles | 102,485 cycles | Shared SoC timebase (`~59.9502 Hz` frame rate) |
| TLCS-900/H CPU | `/1`, `/2`, `/4`, `/8`, `/16` | 6.144 MHz to 384 kHz | Variable | Variable | Software clock gear (`$0080`); scales instruction duration |
| K1GE / K2GE video | 1 | 6.144 MHz | 515 cycles | 199 lines (`0..151` visible, `152..198` VBlank) | `160x152` LCD, HBlank pulses `TI0`, VBlank raises `INT4` at line 152 |
| TMP95C061F timers (`T0..T3`) | `/128`, `/512`, `/2048`, `/32768`, or `TI0` | 48 kHz to 187.5 Hz | Prescaled | Prescaled | 8/16-bit timers; `TO3` / `TFF3` toggles Z80 `/INT` (~245 Hz typical) |
| Zilog Z80 (`forge-z80`) | / 2 | 3.072 MHz | 257.5 T-states | 51,242.5 T-states | Dedicated sound CPU sharing 4 KiB RAM (`$7000..$7FFF`) |
| T6W28 stereo PSG | / 32 (Z80 / 16) | 192.000 kHz | 16.09 ticks | 3,202.66 ticks | Half-wave tone dividers and 15-bit LFSR noise |
| Host audio output | / 128 | 48.000 kHz | ~4.02 samples | ~800.66 samples | Interleaved stereo `i16` mixing T6W28 PSG + dual 8-bit direct DACs |

## Frame execution order

`NeoGeoPocket::run_frame(input)` advances exactly `102,485` master cycles (`199` scanlines):

1. **Input latch:** Writes controller bits to `periph.input` and mirrors them into BIOS shadow
   `$006F82` (`hw.ram[0x2F82]`), then clears the frame audio buffer.
2. **Event-driven CPU/timer loop:** While `remaining > 0`:
   - Computes the next deterministic event boundary `budget = remaining.min(to_scanline).min(to_timer)`.
   - **HALT fast-forward:** When the CPU is halted, no IRQ is pending, and `INT5` is masked,
     advances in exact `4 * div` master-cycle chunks directly to `budget`.
   - **Batched execution (`div == 1`):** When no IRQ is pending and `INT5` is masked, runs
     TLCS-900/H instructions back-to-back up to `budget`, breaking early (`batch_break`) if an
     instruction writes to timer/IRQ/clock-gear SFRs or invokes a BIOS call.
   - **Single-instruction step:** When `div > 1`, `INT5` is unmasked, or an IRQ is deliverable,
     steps one instruction and commits events immediately.
3. **`finish_step_events`:**
   - Advances KGE scanline timing (`check_scanline`): at the end of visible lines `0..151`, renders
     the 160-pixel row into the internal `0x0BGR` framebuffer and pulses `TI0` (firing Timer 0/1
     and any armed microDMA channel); at line `152`, enters VBlank and requests `INT4` if `$8000`
     bit 7 is set.
   - Ticks TMP95C061F timers (`T0..T3`) by `batch_timer_cycles`; Timer 3 falling edges on `TFF3`
     assert Z80 `/INT` (flushing lazy Z80/audio cycles first so the interrupt lands at the exact
     master cycle).
   - Evaluates the highest-priority pending interrupt against `SR.IFF`, dispatching through microDMA
     first if an armed channel matches the vector, or accepting the TLCS-900/H interrupt into the
     BIOS trampoline table (`$FFF100..$FFF13C`).
4. **End-of-frame flush:** Flushes any remaining `pending_audio_cycles` (`flush_audio`, catching up
   Z80, T6W28, and the 48 kHz mixer and handling any Z80-raised `INT5`), ticks the deterministic
   BCD RTC (`rtc.tick_frame()`), flushes the sparse `NGPF` Flash save cache, and increments
   `frames`.

## Subsystem interaction matrix

| Pair | Where they meet | Direction and synchronization |
|---|---|---|
| TLCS-900/H <-> Memory | 24-bit bus: `$0000..$00FF` SFRs, `$4000..$6FFF` 12 KiB RAM, `$7000..$7FFF` 4 KiB Z80 RAM, `$8000..$BFFF` 16 KiB KGE VRAM/regs, `$200000..$3FFFFF` CS0 Flash, `$800000..$9FFFFF` CS1 Flash, `$FF0000..$FFFFFF` 64 KiB BIOS | Direct fast-path reads/writes for RAM and CS0 Flash; slow-path accesses to Z80 RAM or audio SFRs flush lazy audio first |
| TLCS-900/H <-> Z80 | 4 KiB shared RAM (`$7000..$7FFF` / Z80 `$0000..$0FFF`), comm latch (`$00BC` / Z80 `$8000`), power/reset (`$00B8` sound chip, `$00B9` Z80), NMI (`$00BA`), Z80 `INT5` write (`$C000`) | Every main-CPU touch of `$7000..$7FFF` or `$0071/$00A2/$00A3/$00B8/$00B9/$00BA/$00BC` calls `flush_audio()` before reading or writing so both CPUs observe exact cycle order |
| Z80 <-> T6W28 PSG | Z80 `$4000` (noise/left attenuation) and `$4001` (tone dividers/right attenuation) | On every `$4000`/`$4001` write, `sync_psg_to(at)` catches T6W28 up to the exact Z80 T-state before applying the register write |
| KGE / Timers <-> MicroDMA | Start vectors `$007C..$007F` and CPU `LDC` registers (`DMAS`, `DMAD`, `DMAC`, `DMAM`) | Matching interrupts (commonly HBlank `0x10`) execute one byte/word/long transfer immediately, consume the trigger IRQ, and raise `INTTC0..3` when `DMAC` reaches zero |
| Timer 3 <-> Z80 | `TFF3` flip-flop on Timer 3 overflow (`TO3`) | Each falling edge (every two Timer 3 overflows) asserts Z80 `/INT` (`IM 1`, `$0038`) independently of TLCS-900/H `INTT3` mask |
| Cartridge <-> Built-in BIOS | `SWI 1` (`RW3` = vector `0x00..=0x1A`), indirect `CALL ($FFFE00 + index * 4)`, and hardware IRQ trampolines `$FFF100..$FFF13C` -> `$006FB8..$006FFC` | Intercepted cleanly in `bios.rs` when built-in BIOS is active; bypassed completely when `--firmware` loads a developer's own BIOS dump |

## Deferred work, caching, and invariants

- **Lazy Z80 and audio catch-up:** Master cycles accumulate in `pending_audio_cycles` and flush
  only on shared-RAM/audio-SFR/DAC touches, Timer 3 `TO3` Z80 `/INT` edges, `INT5` unmasked steps,
  or frame end. Because no other bus path can observe Z80 state, output is bit-for-bit identical to
  per-cycle ticking ([Performance](performance.md)).
- **KGE active-sprite cache:** Sprite attributes in `$8800..$88FF` / `$8C00..$8C3F` are cached
  with a dirty flag cleared only when VRAM sprite regions are written, avoiding redundant
  64-sprite chain resolution on every scanline.
- **Direct bus fast paths:** Reads and writes to main RAM (`$4000..$6FFF`) and idle CS0 Flash
  ROM (`$200000..$3FFFFF` when no JEDEC command is active) bypass generic dispatch.

## Front-end boundary and savestates

`apps/ngpemu` wraps `NeoGeoPocket` in `forge_app::standalone::Core` (`EMULATOR` + `Opens::Files`):

- `160x152` 12-bit `0x0BGR` framebuffer converted to RGBA8888 (optionally processed in-place by
  `forge-extra-lcd` frame blending, dark filter, and NGPC color correction) at `~59.9502 Hz`.
- Interleaved `48,000 Hz` stereo `i16` audio (optionally downmixed to Mono).
- Sparse 4 KiB `NGPF` Flash save overlay via `battery()`, 12 KiB main RAM via `system_ram()`, and
  atomic versioned `forge-state` savestates (`CPU `, `MEM `, `KGE `, `AUDI`, `TIMR`, `CART`). See
  [Savestates](savestates.md) for the exact format and section layout.
