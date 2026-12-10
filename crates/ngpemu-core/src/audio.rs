//! Audio subsystem: Zilog Z80 sound CPU (`forge-z80`), Toshiba T6W28 stereo
//! PSG, and dual direct 8-bit PCM DACs.
//!
//! The Z80 runs at 3.072 MHz (half the 6.144 MHz TLCS-900/H master clock) and
//! shares 4 KiB of sound RAM (`$0000..=$0FFF` on Z80, `$007000..=$007FFF` on
//! TLCS-900/H). Output is mixed and resampled to interleaved 48,000 Hz stereo
//! `i16`.

use forge_z80::{Bus as Z80Bus, Cpu as Z80Cpu};

/// Output audio sample rate in Hz.
pub const SAMPLE_RATE: u32 = 48_000;
/// Z80 clock frequency in Hz (3.072 MHz).
pub const Z80_CLOCK_HZ: u64 = 3_072_000;
/// TLCS-900/H clock frequency in Hz (6.144 MHz).
pub const MAIN_CLOCK_HZ: u64 = 6_144_000;

/// SN76489 / T6W28 4-bit logarithmic attenuation table (2 dB per step, `0xF` = silent).
const VOL_TABLE: [i32; 16] =
    [4096, 3254, 2584, 2053, 1631, 1295, 1029, 817, 649, 516, 410, 325, 258, 205, 163, 0];

/// Toshiba T6W28 stereo programmable sound generator (3 tone + 1 noise,
/// independent left/right attenuation).
#[derive(Clone, Debug)]
pub struct T6w28 {
    /// 10-bit tone period reload registers (channels 0..2, written via `$4001`).
    pub tone_period: [u16; 3],
    /// Current tone countdown timers.
    pub tone_counter: [u16; 3],
    /// Current square-wave polarity (`true` = high, `false` = low).
    pub tone_out: [bool; 3],
    /// Dedicated 10-bit tone-2 reload register on the noise half (`$4000`, used when `noise_ctrl & 3 == 3`).
    pub noise_tone2_period: u16,
    /// Noise control register (bits 2..0: bit 2 = white/periodic, bits 1..0 = rate, written via `$4000`).
    pub noise_ctrl: u8,
    /// Noise countdown timer.
    pub noise_counter: u16,
    /// 15-bit LFSR shift register (reset to `0x4000`, TI/Toshiba T6W28).
    pub noise_lfsr: u16,
    /// Noise output polarity.
    pub noise_out: bool,
    /// Right-channel attenuation (4 channels, `0x0` = max, `0xF` = muted).
    pub vol_right: [u8; 4],
    /// Left-channel attenuation (4 channels, `0x0` = max, `0xF` = muted).
    pub vol_left: [u8; 4],
    /// Latched register for `$4000` (right port): `(channel, is_volume)`.
    pub latch_right: u8,
    /// Latched register for `$4001` (left port): `(channel, is_volume)`.
    pub latch_left: u8,
    /// Fractional Z80-cycle divider for PSG /32 clock (`96 kHz`).
    pub psg_div: u32,
}

impl Default for T6w28 {
    fn default() -> Self {
        Self::new()
    }
}

impl T6w28 {
    /// Create a freshly reset T6W28 with all channels muted.
    pub fn new() -> Self {
        Self {
            tone_period: [1; 3],
            tone_counter: [1; 3],
            tone_out: [true; 3],
            noise_tone2_period: 1,
            noise_ctrl: 0,
            noise_counter: 16,
            noise_lfsr: 0x4000,
            noise_out: false,
            vol_right: [0x0F; 4],
            vol_left: [0x0F; 4],
            latch_right: 0,
            latch_left: 0,
            psg_div: 0,
        }
    }

    /// Write a byte to the T6W28 noise/left port (`Z80 $4000`):
    /// noise control, noise tone-2 reload divider, and left-channel attenuation.
    pub fn write_right(&mut self, val: u8) {
        if (val & 0x80) != 0 {
            self.latch_right = (val >> 4) & 0x07;
            let ch = ((val >> 5) & 0x03) as usize;
            let is_vol = (val & 0x10) != 0;
            let data = u16::from(val & 0x0F);
            if is_vol {
                self.vol_left[ch] = val & 0x0F;
            } else if ch == 2 {
                self.noise_tone2_period = (self.noise_tone2_period & 0x03F0) | data;
            } else if ch == 3 {
                self.noise_ctrl = val & 0x07;
                self.noise_lfsr = 0x4000;
            }
        } else {
            let ch = ((self.latch_right >> 1) & 0x03) as usize;
            let is_vol = (self.latch_right & 0x01) != 0;
            if is_vol {
                self.vol_left[ch] = val & 0x0F;
            } else if ch == 2 {
                self.noise_tone2_period =
                    (self.noise_tone2_period & 0x000F) | (u16::from(val & 0x3F) << 4);
            } else if ch == 3 {
                self.noise_ctrl = val & 0x07;
                self.noise_lfsr = 0x4000;
            }
        }
    }

    /// Write a byte to the T6W28 tone/right port (`Z80 $4001`):
    /// tone 0–2 frequency dividers and right-channel attenuation.
    pub fn write_left(&mut self, val: u8) {
        if (val & 0x80) != 0 {
            self.latch_left = (val >> 4) & 0x07;
            let ch = ((val >> 5) & 0x03) as usize;
            let is_vol = (val & 0x10) != 0;
            let data = u16::from(val & 0x0F);
            if is_vol {
                self.vol_right[ch] = val & 0x0F;
            } else if ch < 3 {
                self.tone_period[ch] = (self.tone_period[ch] & 0x03F0) | data;
            }
        } else {
            let ch = ((self.latch_left >> 1) & 0x03) as usize;
            let is_vol = (self.latch_left & 0x01) != 0;
            if is_vol {
                self.vol_right[ch] = val & 0x0F;
            } else if ch < 3 {
                self.tone_period[ch] =
                    (self.tone_period[ch] & 0x000F) | (u16::from(val & 0x3F) << 4);
            }
        }
    }

    /// Step the PSG by one internal half-wave tick (`3.072 MHz / 16 = 192 kHz`,
    /// yielding square-wave frequency `3.072 MHz / (32 * period)`).
    #[inline]
    fn step_tick(&mut self) {
        for ch in 0..3 {
            if self.tone_counter[ch] <= 1 {
                let period = self.tone_period[ch];
                self.tone_counter[ch] = if period == 0 { 1024 } else { period };
                // Period 1 holds output high (standard SN76489/T6W28 DC/PCM trick).
                if period == 1 {
                    self.tone_out[ch] = true;
                } else {
                    self.tone_out[ch] = !self.tone_out[ch];
                }
            } else {
                self.tone_counter[ch] -= 1;
            }
        }

        if self.noise_counter <= 1 {
            self.noise_counter = match self.noise_ctrl & 0x03 {
                0 => 0x10,
                1 => 0x20,
                2 => 0x40,
                _ => {
                    if self.noise_tone2_period == 0 {
                        1024
                    } else {
                        self.noise_tone2_period
                    }
                }
            };
            self.noise_out = !self.noise_out;
            if self.noise_out {
                let fb = if (self.noise_ctrl & 0x04) != 0 {
                    // TI/Toshiba T6W28 15-bit white noise: XOR bits 0 and 1
                    ((self.noise_lfsr & 0x01) ^ ((self.noise_lfsr >> 1) & 0x01)) != 0
                } else {
                    // Periodic noise: bit 0
                    (self.noise_lfsr & 0x01) != 0
                };
                self.noise_lfsr = (self.noise_lfsr >> 1) | if fb { 0x4000 } else { 0 };
            }
        } else {
            self.noise_counter -= 1;
        }
    }

    /// Advance the PSG by `z80_cycles` T-states.
    #[inline]
    pub fn tick(&mut self, z80_cycles: u32) {
        self.psg_div += z80_cycles;
        if self.psg_div >= 16 {
            self.tick_slow();
        }
    }

    #[cold]
    fn tick_slow(&mut self) {
        while self.psg_div >= 16 {
            self.psg_div -= 16;
            self.step_tick();
        }
    }

    /// Current instantaneous stereo output `(left, right)` in signed 16-bit range.
    #[inline]
    pub fn sample(&self) -> (i32, i32) {
        let mut l = 0i32;
        let mut r = 0i32;
        for ch in 0..3 {
            let sign = if self.tone_out[ch] { 1 } else { -1 };
            l += sign * VOL_TABLE[usize::from(self.vol_left[ch] & 0x0F)];
            r += sign * VOL_TABLE[usize::from(self.vol_right[ch] & 0x0F)];
        }
        let n_sign = if (self.noise_lfsr & 1) != 0 { 1 } else { -1 };
        l += n_sign * VOL_TABLE[usize::from(self.vol_left[3] & 0x0F)];
        r += n_sign * VOL_TABLE[self.noise_right_idx()];
        (l, r)
    }

    #[inline]
    const fn noise_right_idx(&self) -> usize {
        (self.vol_right[3] & 0x0F) as usize
    }
}

/// Complete Neo Geo Pocket audio subsystem (Z80 + 4 KiB shared RAM + T6W28 +
/// dual direct DACs + 48 kHz stereo output buffer).
#[derive(Clone, Debug)]
pub struct Audio {
    /// Zilog Z80 sound CPU (`forge-z80`).
    pub z80: Z80Cpu,
    /// 4 KiB shared Z80 RAM (`$0000..=$0FFF` on Z80, `$007000..=$007FFF` on main CPU).
    pub ram: Vec<u8>,
    /// Toshiba T6W28 stereo PSG.
    pub psg: T6w28,
    /// True when `$00B9 == 0x55` (Z80 sound CPU running).
    pub z80_active: bool,
    /// True when `$00B8 == 0x55` (T6W28 sound chip & DAC output enabled).
    pub dac_active: bool,
    /// Latched `/INT` line to Z80 (asserted by TMP95C061F Timer 3 overflow `TO3`).
    pub z80_irq_pending: bool,
    /// Shared communication byte (`$00BC` on main CPU, `$8000` on Z80).
    pub comm_byte: u8,
    /// Direct 8-bit unsigned PCM DAC right (`$00A2`).
    pub dac_right: u8,
    /// Direct 8-bit unsigned PCM DAC left (`$00A3`).
    pub dac_left: u8,
    /// Latched flag set when Z80 writes `$C000` / I/O to raise `INT5` on main CPU.
    pub main_irq_requested: bool,
    /// Fractional accumulator for TLCS-900/H -> Z80 `/2` clock conversion.
    pub main_cycle_rem: u32,
    /// Fractional accumulator for 48 kHz sample generation (`acc += main_cycles * SAMPLE_RATE`).
    pub sample_acc: u64,
    /// Interleaved stereo `i16` output samples for the current frame.
    pub buffer: Vec<i16>,
}

impl Default for Audio {
    fn default() -> Self {
        Self::new()
    }
}

struct Z80BusView<'a> {
    ram: &'a mut [u8],
    psg: &'a mut T6w28,
    comm_byte: &'a mut u8,
    main_irq_requested: &'a mut bool,
    z80_irq_pending: &'a mut bool,
    dac_active: bool,
    dac_left: u8,
    dac_right: u8,
    sample_acc: &'a mut u64,
    buffer: &'a mut Vec<i16>,
    psg_cycle: u64,
    done_z80: u32,
    total_z80: u32,
    done_main: u32,
    total_main: u32,
}

impl Z80BusView<'_> {
    #[inline]
    fn sync_psg_to(&mut self, at: u64) {
        let dt_z80 =
            at.saturating_sub(self.psg_cycle).min(u64::from(self.total_z80 - self.done_z80)) as u32;
        if dt_z80 > 0 {
            self.psg_cycle += u64::from(dt_z80);
            self.done_z80 += dt_z80;
            let dt_main = (dt_z80 * 2).min(self.total_main - self.done_main);
            self.done_main += dt_main;
            advance_psg_and_samples(
                self.psg,
                self.dac_active,
                self.dac_left,
                self.dac_right,
                self.sample_acc,
                self.buffer,
                dt_main,
                dt_z80,
            );
        }
    }
}

impl Z80Bus for Z80BusView<'_> {
    #[inline]
    fn read(&mut self, address: u16, _at: u64) -> u8 {
        match address {
            0x0000..=0x0FFF => self.ram[usize::from(address)],
            0x8000 => *self.comm_byte,
            _ => 0xFF,
        }
    }

    #[inline]
    fn write(&mut self, address: u16, value: u8, at: u64) {
        match address {
            0x0000..=0x0FFF => self.ram[usize::from(address)] = value,
            0x4000 => {
                self.sync_psg_to(at);
                self.psg.write_right(value);
            }
            0x4001 => {
                self.sync_psg_to(at);
                self.psg.write_left(value);
            }
            0x8000 => *self.comm_byte = value,
            0xC000 => *self.main_irq_requested = true,
            _ => {}
        }
    }

    #[inline]
    fn input(&mut self, _port: u16, _at: u64) -> u8 {
        0xFF
    }

    #[inline]
    fn output(&mut self, _port: u16, _value: u8, _at: u64) -> u32 {
        // Z80 OUT ($FF), A is used by SNK sound drivers inside the IM 1 ISR;
        // main-CPU INT5 is raised explicitly via memory write to Z80 $C000.
        0
    }

    #[inline]
    fn int(&mut self, _at: u64) -> bool {
        *self.z80_irq_pending
    }

    #[inline]
    fn next_interrupt(&mut self, at: u64) -> u64 {
        if *self.z80_irq_pending { at } else { u64::MAX }
    }

    #[inline]
    fn acknowledge(&mut self, _at: u64) -> u8 {
        *self.z80_irq_pending = false;
        0xFF
    }
}

impl Audio {
    /// Create a freshly reset audio subsystem.
    pub fn new() -> Self {
        Self {
            z80: Z80Cpu::new(),
            ram: vec![0; 0x1000],
            psg: T6w28::new(),
            z80_active: false,
            dac_active: false,
            z80_irq_pending: false,
            comm_byte: 0,
            dac_right: 0x80,
            dac_left: 0x80,
            main_irq_requested: false,
            main_cycle_rem: 0,
            sample_acc: 0,
            buffer: Vec::with_capacity(2048),
        }
    }

    /// Clear the frame audio output buffer at the start of a new frame.
    pub fn clear_buffer(&mut self) {
        self.buffer.clear();
    }

    /// Activate (`0x55`) or deactivate/reset (`0xAA`) the Z80 (`$00B9`).
    pub fn write_z80_ctrl(&mut self, val: u8) {
        match val {
            0x55 => {
                if !self.z80_active {
                    self.z80.reset();
                    self.z80_irq_pending = false;
                }
                self.z80_active = true;
            }
            0xAA => {
                self.z80_active = false;
                self.z80_irq_pending = false;
                self.z80.reset();
            }
            _ => {}
        }
    }

    /// Assert `/INT` on the Z80 (triggered by Timer 3 overflow `TO3`).
    #[inline]
    pub fn request_z80_irq(&mut self) {
        if self.z80_active {
            self.z80_irq_pending = true;
        }
    }

    /// Activate (`0x55`) or deactivate (`0xAA`) the DAC/mixer (`$00B9`).
    pub fn write_dac_ctrl(&mut self, val: u8) {
        match val {
            0x55 => self.dac_active = true,
            0xAA => self.dac_active = false,
            _ => {}
        }
    }

    /// Trigger an NMI on the Z80 (`$00BA`).
    pub fn trigger_z80_nmi(&mut self) {
        if self.z80_active {
            self.z80.nmi();
        }
    }

    /// Take and clear any pending `INT5` request from the Z80 to the main CPU.
    #[inline]
    pub fn take_main_irq(&mut self) -> bool {
        let req = self.main_irq_requested;
        self.main_irq_requested = false;
        req
    }

    /// Advance Z80, T6W28, and sample output by `main_cycles` TLCS-900/H cycles.
    #[inline]
    pub fn tick(&mut self, main_cycles: u32) {
        let total = self.main_cycle_rem + main_cycles;
        let z80_ticks = total >> 1;
        self.main_cycle_rem = total & 1;

        let mut done_z80 = 0u32;
        let mut done_main = 0u32;
        if self.z80_active && z80_ticks > 0 {
            let start = self.z80.cycles();
            let target = start.wrapping_add(u64::from(z80_ticks));
            let mut view = Z80BusView {
                ram: &mut self.ram,
                psg: &mut self.psg,
                comm_byte: &mut self.comm_byte,
                main_irq_requested: &mut self.main_irq_requested,
                z80_irq_pending: &mut self.z80_irq_pending,
                dac_active: self.dac_active,
                dac_left: self.dac_left,
                dac_right: self.dac_right,
                sample_acc: &mut self.sample_acc,
                buffer: &mut self.buffer,
                psg_cycle: start,
                done_z80: 0,
                total_z80: z80_ticks,
                done_main: 0,
                total_main: main_cycles,
            };
            self.z80.run(&mut view, target);
            done_z80 = view.done_z80;
            done_main = view.done_main;
        }

        let rem_z80 = z80_ticks - done_z80;
        let rem_main = main_cycles - done_main;
        if rem_z80 > 0 || rem_main > 0 {
            advance_psg_and_samples(
                &mut self.psg,
                self.dac_active,
                self.dac_left,
                self.dac_right,
                &mut self.sample_acc,
                &mut self.buffer,
                rem_main,
                rem_z80,
            );
        }
    }
}

/// Advance the T6W28 PSG and emit 48 kHz stereo samples across `main_cycles`
/// (with `z80_ticks` PSG input clocks), ticking the PSG up to each individual
/// 48 kHz sample boundary (128 master cycles = 64 Z80 ticks) so high-frequency
/// square waves and noise never alias to scanline rate.
#[allow(clippy::too_many_arguments)]
fn advance_psg_and_samples(
    psg: &mut T6w28,
    dac_active: bool,
    dac_left: u8,
    dac_right: u8,
    sample_acc: &mut u64,
    buffer: &mut Vec<i16>,
    mut main_cycles: u32,
    mut z80_ticks: u32,
) {
    let dl = (i32::from(dac_left) - 128) * 64;
    let dr = (i32::from(dac_right) - 128) * 64;
    let rate = u64::from(SAMPLE_RATE);

    while main_cycles > 0 {
        // Master cycles needed to reach the next 48 kHz sample boundary (`MAIN_CLOCK_HZ / SAMPLE_RATE = 128`).
        let need_acc = MAIN_CLOCK_HZ.saturating_sub(*sample_acc);
        let need_main = need_acc.div_ceil(rate) as u32;
        if main_cycles >= need_main {
            let z_step = (need_main >> 1).min(z80_ticks);
            if z_step > 0 {
                psg.tick(z_step);
                z80_ticks -= z_step;
            }
            main_cycles -= need_main;
            *sample_acc = *sample_acc + u64::from(need_main) * rate - MAIN_CLOCK_HZ;
            let (l, r) = if dac_active {
                let (pl, pr) = psg.sample();
                (
                    (pl + dl).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
                    (pr + dr).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
                )
            } else {
                (0, 0)
            };
            buffer.push(l);
            buffer.push(r);
        } else {
            *sample_acc += u64::from(main_cycles) * rate;
            main_cycles = 0;
        }
    }

    if z80_ticks > 0 {
        psg.tick(z80_ticks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t6w28_produces_stereo_square_wave_with_independent_attenuation() {
        let mut psg = T6w28::new();
        // Set channel 0 period to 8 via tone/right port ($4001), left vol = 0 ($4000), right vol = 0xF ($4001)
        psg.write_left(0x88); // ch0 tone low = 8
        psg.write_left(0x00); // ch0 tone high = 0
        psg.write_right(0x90); // ch0 left vol = 0
        psg.write_left(0x9F); // ch0 right vol = 15 (muted)

        let (l1, r1) = psg.sample();
        assert!(l1 > 0);
        assert_eq!(r1, 0);

        // One half-period at period=8 (16 Z80 cycles per tick) flips square wave polarity.
        psg.tick(8 * 16);
        let (l2, r2) = psg.sample();
        assert!(l2 < 0);
        assert_eq!(r2, 0);

        // Writing noise tone-2 frequency on $4000 must not overwrite music tone 2 on $4001.
        psg.write_left(0xC5); // tone 2 low = 5
        psg.write_left(0x01); // tone 2 high = 1 -> 0x015
        psg.write_right(0xC9); // noise tone-2 low = 9
        psg.write_right(0x02); // noise tone-2 high = 2 -> 0x029
        assert_eq!(psg.tone_period[2], 0x015);
        assert_eq!(psg.noise_tone2_period, 0x029);
    }

    #[test]
    fn z80_writes_comm_latch_and_raises_main_irq() {
        let mut audio = Audio::new();
        // Z80 program at $0000: LD A, 0x42; LD ($8000), A; LD ($C000), A; HALT
        audio.ram[..9].copy_from_slice(&[0x3E, 0x42, 0x32, 0x00, 0x80, 0x32, 0x00, 0xC0, 0x76]);
        audio.write_z80_ctrl(0x55);
        audio.tick(200);
        assert_eq!(audio.comm_byte, 0x42);
        assert!(audio.take_main_irq());
        assert!(!audio.buffer.is_empty());
    }
}
