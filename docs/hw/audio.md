# Audio Subsystem (Z80, T6W28 PSG, and Dual DACs)

Sound on the Neo Geo Pocket and Neo Geo Pocket Color is driven by a dedicated **Zilog Z80** at
**3.072 MHz** (half the TLCS-900/H clock, implemented via `forge-z80`), a **Toshiba T6W28** stereo
programmable sound generator, and two 8-bit direct PCM DAC channels accessible from the main CPU.

Implemented in `crates/ngpemu-core/src/audio.rs`.

## Z80 memory map and communication

| Z80 address | Purpose |
|---|---|
| `$0000..=$0FFF` | 4 KiB shared sound RAM (mapped at `$007000..=$007FFF` on TLCS-900/H) |
| `$4000` | T6W28 noise/left port: noise control (`ch 3`), noise tone-2 reload divider (`ch 2`), and left-channel 4-bit attenuation (`vol_left[0..3]`) |
| `$4001` | T6W28 tone/right port: tone 0 to 2 10-bit frequency dividers (`tone_period[0..2]`) and right-channel 4-bit attenuation (`vol_right[0..3]`) |
| `$8000` | Shared communication latch (`$00BC` on TLCS-900/H) |
| `$C000` | Write asserts `INT5` (sound IRQ) on the TLCS-900/H |

On the TLCS-900/H side:

- `$00B8 = $55`: activates the T6W28 PSG and dual PCM DAC sound chip (`$AA` disables).
- `$00B9 = $55`: releases the Z80 sound CPU from reset (`$AA` holds it in reset).
- `$00BA`: writing any value triggers an NMI on the Z80.
- `$00BC`: reads/writes the shared Z80 communication latch (`$8000`).
- `$00A2` / `$00A3`: 8-bit unsigned direct PCM DAC outputs (right and left).
- **Timer 3 (`TO3` / `TFF3`) -> Z80 `/INT`:** Timer 3 toggles flip-flop `TFF3` on each overflow;
  each falling edge (once every two overflows, ~245 Hz at `T1`, `TREG3 = 98`) asserts the Z80's
  maskable `/INT` pin (`IM 1`, vector `$0038`), providing the periodic music/SFX driver tick even
  when `INTT3` priority is disabled on the TLCS-900/H.

## Toshiba T6W28 stereo PSG

The T6W28 extends the SN76489 with independent left and right 4-bit logarithmic attenuation (2 dB
per step, `0xF` = silent) across all four channels and an independent noise generator:

- **Channels 0 to 2 (Tone):** 10-bit square-wave tone dividers written via `$4001`, clocked at
  `3,072,000 / 16 = 192 kHz` (half-period toggle rate, giving a 96 kHz maximum full-wave toggle
  base).
- **Channel 3 (Noise):** 15-bit LFSR shift register (reset to `0x4000`; white noise feeds back
  `bit 0 XOR bit 1`, periodic noise feeds back `bit 0`) controlled via `$4000`, clocked at `/16`,
  `/32`, `/64`, or the separate `noise_tone2_period` reload written to `$4000`.

PSG channels and direct DAC outputs are mixed into interleaved `48,000 Hz` stereo `i16` samples
(`128` master cycles per output sample), with an optional `Mono` downmix setting in `apps/ngpemu`.

## Walkthrough: TLCS-900/H sound driver boot and command exchange

1. The game writes `$AA` to `$00B9` to hold the Z80 in reset, copies its Z80 sound driver into
   shared RAM (`$007000..$007FFF`), enables the sound chip (`$00B8 = $55`), configures Timer 3 for
   the driver tick, and releases reset (`$00B9 = $55`).
2. Whenever the main CPU reads or writes `$007000..$007FFF` or any audio SFR (`$0071`, `$00A2`,
   `$00A3`, `$00B8`, `$00B9`, `$00BA`, `$00BC`), `Hardware::flush_audio` catches up the Z80 and
   T6W28 by all accumulated `pending_audio_cycles` first so no shared memory race occurs.
3. To trigger a sound effect, the main CPU writes a command byte to `$00BC` and optionally triggers
   `$00BA` (Z80 NMI). The Z80 reads `$8000`, writes tone/noise/attenuation commands to `$4000` and
   `$4001` (each calling `sync_psg_to(at)` at the exact Z80 T-state), and can signal completion
   back via `$C000` (`INT5`).

## Sources and known simplifications

- Zilog *Z80 CPU User Manual*.
- Texas Instruments *SN76489* data sheet and public NGP/NGPC community notes on the Toshiba T6W28
  stereo PSG and dual DAC extension.
- Analog speaker / headphone filtering curves are not modeled inside the pure core.
