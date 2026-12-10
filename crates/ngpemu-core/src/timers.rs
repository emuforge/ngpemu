//! TMP95C061F on-chip peripherals: timers (`T0`–`T3`), 4-channel microDMA,
//! interrupt priority controller, clock gear, watchdog, deterministic BCD RTC,
//! and Neo Geo Pocket controller input.
//!
//! Implemented from the public Toshiba TMP95C061F data sheet and public Neo Geo
//! Pocket hardware register notes.

use crate::cpu::OpSize;

/// Neo Geo Pocket / Color button bitmask (active-high inside `Input`; `$00B0`
/// exposes the same bits directly to games).
pub mod button {
    /// Thumbstick Up (bit 0).
    pub const UP: u8 = 0x01;
    /// Thumbstick Down (bit 1).
    pub const DOWN: u8 = 0x02;
    /// Thumbstick Left (bit 2).
    pub const LEFT: u8 = 0x04;
    /// Thumbstick Right (bit 3).
    pub const RIGHT: u8 = 0x08;
    /// A button (bit 4).
    pub const A: u8 = 0x10;
    /// B button (bit 5).
    pub const B: u8 = 0x20;
    /// Option button (bit 6).
    pub const OPTION: u8 = 0x40;
}

/// Controller state for one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    /// Held button bitmask (`button::UP` .. `button::OPTION`).
    pub bits: u8,
}

impl Input {
    /// No buttons held.
    pub const NONE: Self = Self { bits: 0 };
}

/// Interrupt source identifiers on the Neo Geo Pocket TMP95C061F ASIC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrqSource {
    /// `INT4`: KGE VBlank interrupt (vector `$FFFF38`, start vector `0x0B`).
    VBlank,
    /// `INT5`: Z80 sound CPU interrupt (vector `$FFFF3C`, start vector `0x0C`).
    Sound,
    /// `INTT0`: Timer 0 (often driven by KGE HBlank `TI0`; vector `$FFFF40`, start vector `0x10`).
    Timer0,
    /// `INTT1`: Timer 1 (vector `$FFFF44`, start vector `0x11`).
    Timer1,
    /// `INTT2`: Timer 2 (vector `$FFFF48`, start vector `0x12`).
    Timer2,
    /// `INTT3`: Timer 3 (vector `$FFFF4C`, start vector `0x13`).
    Timer3,
    /// `INTRX0`: Serial 0 receive (vector `$FFFF60`, start vector `0x18`).
    SerialRx0,
    /// `INTTX0`: Serial 0 transmit (vector `$FFFF64`, start vector `0x19`).
    SerialTx0,
    /// `INTTC0`: MicroDMA channel 0 end (vector `$FFFF74`, start vector `0x1D`).
    Dma0,
    /// `INTTC1`: MicroDMA channel 1 end (vector `$FFFF78`, start vector `0x1E`).
    Dma1,
    /// `INTTC2`: MicroDMA channel 2 end (vector `$FFFF7C`, start vector `0x1F`).
    Dma2,
    /// `INTTC3`: MicroDMA channel 3 end (vector `$FFFF80`, start vector `0x20`).
    Dma3,
}

impl IrqSource {
    /// Fixed TLCS-900/H hardware interrupt vector address (`$FFFF00 + offset`).
    pub const fn vector_addr(self) -> u32 {
        match self {
            Self::VBlank => 0x00FF_FF2C,
            Self::Sound => 0x00FF_FF30,
            Self::Timer0 => 0x00FF_FF40,
            Self::Timer1 => 0x00FF_FF44,
            Self::Timer2 => 0x00FF_FF48,
            Self::Timer3 => 0x00FF_FF4C,
            Self::SerialRx0 => 0x00FF_FF60,
            Self::SerialTx0 => 0x00FF_FF64,
            Self::Dma0 => 0x00FF_FF74,
            Self::Dma1 => 0x00FF_FF78,
            Self::Dma2 => 0x00FF_FF7C,
            Self::Dma3 => 0x00FF_FF80,
        }
    }

    /// Corresponding microDMA start-vector code written into `$007C..=$007F`.
    pub const fn dma_start_code(self) -> u8 {
        match self {
            Self::VBlank => 0x0B,
            Self::Sound => 0x0C,
            Self::Timer0 => 0x10,
            Self::Timer1 => 0x11,
            Self::Timer2 => 0x12,
            Self::Timer3 => 0x13,
            Self::SerialRx0 => 0x18,
            Self::SerialTx0 => 0x19,
            Self::Dma0 => 0x1D,
            Self::Dma1 => 0x1E,
            Self::Dma2 => 0x1F,
            Self::Dma3 => 0x20,
        }
    }

    /// Register offset in `$0070..=$007B` and nibble shift (`0` = low, `4` = high).
    const fn inte_loc(self) -> (usize, u8) {
        match self {
            // $0071: INT4 (low nibble = VBlank), INT5 (high nibble = Sound)
            Self::VBlank => (0x01, 0),
            Self::Sound => (0x01, 4),
            // $0073: INTT0 (low), INTT1 (high)
            Self::Timer0 => (0x03, 0),
            Self::Timer1 => (0x03, 4),
            // $0074: INTT2 (low), INTT3 (high)
            Self::Timer2 => (0x04, 0),
            Self::Timer3 => (0x04, 4),
            // $0077: INTRX0 (low), INTTX0 (high)
            Self::SerialRx0 => (0x07, 0),
            Self::SerialTx0 => (0x07, 4),
            // $0079: INTTC0 (low), INTTC1 (high)
            Self::Dma0 => (0x09, 0),
            Self::Dma1 => (0x09, 4),
            // $007A: INTTC2 (low), INTTC3 (high)
            Self::Dma2 => (0x0A, 0),
            Self::Dma3 => (0x0A, 4),
        }
    }

    /// All sources in priority tie-break order.
    pub const ALL: [Self; 12] = [
        Self::VBlank,
        Self::Sound,
        Self::Timer0,
        Self::Timer1,
        Self::Timer2,
        Self::Timer3,
        Self::SerialRx0,
        Self::SerialTx0,
        Self::Dma0,
        Self::Dma1,
        Self::Dma2,
        Self::Dma3,
    ];
}

/// One TMP95C061F microDMA channel (`0..=3`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MicroDmaChannel {
    /// 24-bit source address (`DMASn`, `LDC` cr `0x00/0x04/0x08/0x0C`).
    pub src: u32,
    /// 24-bit destination address (`DMADn`, `LDC` cr `0x10/0x14/0x18/0x1C`).
    pub dst: u32,
    /// 16-bit transfer counter (`DMACn`, `LDC` cr `0x20/0x24/0x28/0x2C`; `0` = disabled/done).
    pub count: u16,
    /// 8-bit mode (`DMAMn`, `LDC` cr `0x22/0x26/0x2A/0x2E`).
    pub mode: u8,
    /// Start vector register (`$007C..=$007F`).
    pub start_vec: u8,
}

impl MicroDmaChannel {
    /// Transfer size in bytes (`1`, `2`, or `4`) from `DMAMn` bits `1..0`.
    #[inline]
    pub const fn transfer_size(&self) -> OpSize {
        match self.mode & 0x03 {
            1 => OpSize::Word,
            2 => OpSize::Long,
            _ => OpSize::Byte,
        }
    }

    /// Execute one transfer step against `ctx` using `read_fn` and `write_fn`.
    /// Returns `true` if `count` reached 0 (channel finished -> trigger `INTTCn`).
    pub fn transfer_one<C, R, W>(&mut self, ctx: &mut C, mut read_fn: R, mut write_fn: W) -> bool
    where
        R: FnMut(&mut C, u32, OpSize) -> u32,
        W: FnMut(&mut C, u32, OpSize, u32),
    {
        if self.count == 0 {
            return false;
        }
        let size = self.transfer_size();
        let step = size.bytes();
        // TMP95C061F DMAM bits 4..2:
        // 000 = dst++, 001 = dst--, 010 = src++, 011 = src--, 100 = fixed, 101 = counter only
        let dir = (self.mode >> 2) & 0x07;
        if dir != 5 {
            let val = read_fn(ctx, self.src & 0x00FF_FFFF, size);
            write_fn(ctx, self.dst & 0x00FF_FFFF, size, val);
        }
        match dir {
            0 => self.dst = self.dst.wrapping_add(step) & 0x00FF_FFFF,
            1 => self.dst = self.dst.wrapping_sub(step) & 0x00FF_FFFF,
            2 => self.src = self.src.wrapping_add(step) & 0x00FF_FFFF,
            3 => self.src = self.src.wrapping_sub(step) & 0x00FF_FFFF,
            _ => {}
        }
        self.count = self.count.wrapping_sub(1);
        self.count == 0
    }
}

/// Deterministic BCD Real-Time Clock (defaults to 2000-01-01 12:00:00 Saturday).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rtc {
    /// Year `0..=99` (represents `2000 + year`).
    pub year: u8,
    /// Month `1..=12`.
    pub month: u8,
    /// Day `1..=31`.
    pub day: u8,
    /// Hour `0..=23`.
    pub hour: u8,
    /// Minute `0..=59`.
    pub minute: u8,
    /// Second `0..=59`.
    pub second: u8,
    /// Day of week `0..=6` (`0` = Sunday, `6` = Saturday).
    pub weekday: u8,
    /// Fractional frame accumulator (`60` frames -> +1 second).
    pub frame_acc: u16,
}

impl Default for Rtc {
    fn default() -> Self {
        Self {
            year: 0,
            month: 1,
            day: 1,
            hour: 12,
            minute: 0,
            second: 0,
            weekday: 6, // 2000-01-01 was Saturday
            frame_acc: 0,
        }
    }
}

impl Rtc {
    /// Advance the deterministic RTC by one video frame (~1/60 s).
    pub fn tick_frame(&mut self) {
        self.frame_acc += 1;
        if self.frame_acc < 60 {
            return;
        }
        self.frame_acc = 0;
        self.second += 1;
        if self.second < 60 {
            return;
        }
        self.second = 0;
        self.minute += 1;
        if self.minute < 60 {
            return;
        }
        self.minute = 0;
        self.hour += 1;
        if self.hour < 24 {
            return;
        }
        self.hour = 0;
        self.weekday = (self.weekday + 1) % 7;
        let max_day = days_in_month(self.year, self.month);
        self.day += 1;
        if self.day <= max_day {
            return;
        }
        self.day = 1;
        self.month += 1;
        if self.month <= 12 {
            return;
        }
        self.month = 1;
        self.year = (self.year + 1) % 100;
    }

    /// Encode a binary value `0..=99` as packed BCD.
    #[inline]
    pub const fn to_bcd(v: u8) -> u8 {
        ((v / 10) << 4) | (v % 10)
    }

    /// Read RTC register `$0091..=$0097` (packed BCD).
    pub const fn read_reg(&self, addr: u32) -> u8 {
        match addr {
            0x91 => Self::to_bcd(self.year),
            0x92 => Self::to_bcd(self.month),
            0x93 => Self::to_bcd(self.day),
            0x94 => Self::to_bcd(self.hour),
            0x95 => Self::to_bcd(self.minute),
            0x96 => Self::to_bcd(self.second),
            0x97 => ((self.year & 0x03) << 4) | (self.weekday & 0x07),
            _ => 0,
        }
    }
}

const fn days_in_month(year: u8, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if year.is_multiple_of(4) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Complete TMP95C061F on-chip peripheral block (`$0000..=$00FF`).
#[derive(Clone, Debug)]
pub struct Peripherals {
    /// Raw SFR backing store for `$0000..=$00FF`.
    pub sfr: [u8; 256],
    /// Timer run register (`$0020`: bits 0..3 enable T0..T3).
    pub trun: u8,
    /// Timer compare registers (`TREG0..3` at `$0022, $0023, $0026, $0027`).
    pub treg: [u8; 4],
    /// Live 8-bit timer counters (`T0..T3`).
    pub tcnt: [u8; 4],
    /// Timer 3 flip-flop output (`TO3` / `TFF3`), toggled on each Timer 3 overflow.
    /// Its falling edge (`1 -> 0`, once every two overflows) drives Z80 `/INT`.
    pub tff3: bool,
    /// Timer mode registers (`T01MOD` at `$0024`, `T23MOD` at `$0028`).
    pub t01mod: u8,
    /// Timer 2/3 mode register (`T23MOD` at `$0028`).
    pub t23mod: u8,
    /// Shared prescaler tick counter (counts TLCS-900/H cycles).
    pub prescaler: u32,
    /// Interrupt enable & priority registers (`$0070..=$007B`, 12 bytes).
    /// Low nibble bits `2..0` = level (0 = disabled, 1..6 = priority), bit 3 = pending flag.
    pub inte: [u8; 12],
    /// Four microDMA channels.
    pub dma: [MicroDmaChannel; 4],
    /// Clock gear register (`$0080`: divider `1 << (gear & 7).min(4)`).
    pub clock_gear: u8,
    /// Cached clock divider derived from `clock_gear`.
    clock_div: u32,
    /// Cached highest priority level (`1..=6`) among currently pending enabled interrupts,
    /// or `0` if no enabled interrupt is pending.
    max_pending_irq_level: u8,
    /// Deterministic BCD RTC.
    pub rtc: Rtc,
    /// Current controller input state (`$00B0`).
    pub input: Input,
    /// Power button / sub-battery status (`$00B1`).
    pub power_status: u8,
}

impl Default for Peripherals {
    fn default() -> Self {
        Self::new()
    }
}

impl Peripherals {
    /// Create reset peripherals.
    pub fn new() -> Self {
        let mut p = Self {
            sfr: [0; 256],
            trun: 0,
            treg: [0; 4],
            tcnt: [0; 4],
            tff3: false,
            t01mod: 0,
            t23mod: 0,
            prescaler: 0,
            inte: [0; 12],
            dma: [MicroDmaChannel::default(); 4],
            clock_gear: 0,
            clock_div: 1,
            max_pending_irq_level: 0,
            rtc: Rtc::default(),
            input: Input::NONE,
            power_status: 0x02, // Power on, battery good
        };
        // Enable VBlank interrupt (`INT4`) at level 4 after BIOS boot.
        p.inte[0x01] = 0x04;
        p
    }

    /// Clock divider derived from `$0080` (`1, 2, 4, 8, or 16`).
    #[inline]
    pub const fn clock_divider(&self) -> u32 {
        self.clock_div
    }

    /// Recompute cached fields after restoring from a savestate.
    pub fn refresh_caches(&mut self) {
        let g = self.clock_gear & 0x07;
        self.clock_div = 1u32 << if g > 4 { 4 } else { g };
        self.recompute_pending_irq();
    }

    #[inline]
    fn recompute_pending_irq(&mut self) {
        let mut max_lvl = 0u8;
        for &b in &self.inte {
            if (b & 0x08) != 0 {
                let lvl = b & 0x07;
                if lvl > max_lvl {
                    max_lvl = lvl;
                }
            }
            if (b & 0x80) != 0 {
                let lvl = (b >> 4) & 0x07;
                if lvl > max_lvl {
                    max_lvl = lvl;
                }
            }
        }
        self.max_pending_irq_level = max_lvl;
    }

    /// Read a byte from the SFR space `$0000..=$00FF`.
    pub fn read_sfr(&self, addr: u32) -> u8 {
        let a = (addr & 0xFF) as usize;
        match a {
            0x20 => self.trun,
            0x24 => self.t01mod,
            0x28 => self.t23mod,
            0x70..=0x7B => self.inte[a - 0x70],
            0x7C..=0x7F => self.dma[a - 0x7C].start_vec,
            0x80 => self.clock_gear,
            0x91..=0x97 => self.rtc.read_reg(addr & 0xFF),
            0xB0 => self.input.bits,
            0xB1 => self.power_status,
            // Serial 0 status: report TX buffer empty so games polling SIO0 don't deadlock.
            0x52 => 0x04,
            _ => self.sfr[a],
        }
    }

    /// Write a byte to the SFR space `$0000..=$00FF`.
    pub fn write_sfr(&mut self, addr: u32, val: u8) {
        let a = (addr & 0xFF) as usize;
        self.sfr[a] = val;
        match a {
            0x20 => {
                // Stopping a timer clears its counter.
                for (i, cnt) in self.tcnt.iter_mut().enumerate() {
                    if (val & (1 << i)) == 0 {
                        *cnt = 0;
                    }
                }
                if (val & 0x08) == 0 {
                    self.tff3 = false;
                }
                self.trun = val;
            }
            0x22 => self.treg[0] = val,
            0x23 => self.treg[1] = val,
            0x24 => self.t01mod = val,
            0x26 => self.treg[2] = val,
            0x27 => self.treg[3] = val,
            0x28 => self.t23mod = val,
            0x70..=0x7B => {
                // Writing to INTEx sets level bits (2..0 / 6..4); writing 0 to
                // bit 3 / bit 7 clears the pending interrupt flip-flop.
                let idx = a - 0x70;
                let lo_pending = (self.inte[idx] & 0x08) & (val & 0x08);
                let hi_pending = (self.inte[idx] & 0x80) & (val & 0x80);
                self.inte[idx] = (val & 0x77) | lo_pending | hi_pending;
                self.recompute_pending_irq();
            }
            0x7C..=0x7F => {
                self.dma[a - 0x7C].start_vec = val & 0x1F;
            }
            0x80 => {
                self.clock_gear = val & 0x07;
                let g = self.clock_gear;
                self.clock_div = 1u32 << if g > 4 { 4 } else { g };
            }
            _ => {}
        }
    }

    /// Read a microDMA CPU control register (`LDC r, cr`).
    pub fn read_dma_cr(&self, cr: u8, size: OpSize) -> u32 {
        match cr {
            0x00 | 0x04 | 0x08 | 0x0C => self.dma[((cr >> 2) & 3) as usize].src,
            0x10 | 0x14 | 0x18 | 0x1C => self.dma[(((cr - 0x10) >> 2) & 3) as usize].dst,
            0x20 | 0x24 | 0x28 | 0x2C => {
                u32::from(self.dma[(((cr - 0x20) >> 2) & 3) as usize].count)
            }
            0x22 | 0x26 | 0x2A | 0x2E => {
                u32::from(self.dma[(((cr - 0x22) >> 2) & 3) as usize].mode)
            }
            _ => {
                let _ = size;
                0
            }
        }
    }

    /// Write a microDMA CPU control register (`LDC cr, r`).
    pub fn write_dma_cr(&mut self, cr: u8, _size: OpSize, val: u32) {
        match cr {
            0x00 | 0x04 | 0x08 | 0x0C => self.dma[((cr >> 2) & 3) as usize].src = val & 0x00FF_FFFF,
            0x10 | 0x14 | 0x18 | 0x1C => {
                self.dma[(((cr - 0x10) >> 2) & 3) as usize].dst = val & 0x00FF_FFFF;
            }
            0x20 | 0x24 | 0x28 | 0x2C => {
                self.dma[(((cr - 0x20) >> 2) & 3) as usize].count = val as u16;
            }
            0x22 | 0x26 | 0x2A | 0x2E => {
                self.dma[(((cr - 0x22) >> 2) & 3) as usize].mode = val as u8;
            }
            _ => {}
        }
    }

    /// Assert (latch pending) an interrupt source.
    #[inline]
    pub fn request_irq(&mut self, src: IrqSource) {
        let (idx, shift) = src.inte_loc();
        let b = self.inte[idx] | (0x08 << shift);
        self.inte[idx] = b;
        let lvl = (b >> shift) & 0x07;
        if lvl > self.max_pending_irq_level {
            self.max_pending_irq_level = lvl;
        }
    }

    /// Clear a pending interrupt source.
    #[inline]
    pub fn clear_irq(&mut self, src: IrqSource) {
        let (idx, shift) = src.inte_loc();
        self.inte[idx] &= !(0x08 << shift);
        self.recompute_pending_irq();
    }

    /// Set the priority level (`0..=6`) of an interrupt source (used by BIOS `VECT_INTLVSET`).
    pub fn set_irq_level(&mut self, src: IrqSource, level: u8) {
        let (idx, shift) = src.inte_loc();
        let mask = 0x07u8 << shift;
        self.inte[idx] = (self.inte[idx] & !mask) | ((level & 0x07) << shift);
        self.recompute_pending_irq();
    }

    /// Fast check: true if any enabled interrupt source currently has its pending bit set.
    #[inline]
    pub const fn has_pending_irq(&self) -> bool {
        self.max_pending_irq_level > 0
    }

    /// Highest priority level (`1..=6`) among currently pending enabled interrupts,
    /// or `0` if none are deliverable.
    #[inline]
    pub const fn max_pending_irq_level(&self) -> u8 {
        self.max_pending_irq_level
    }

    /// Exact master-clock cycles until the earliest internal-prescaler timer overflow,
    /// or `u32::MAX` if no timer is clocked by the internal prescaler.
    ///
    /// Cascaded timers (`T1` on `T0` overflow, `T3` on `T2` overflow) can only fire
    /// when their upstream timer overflows, and `TI0`-clocked `T0` only fires at KGE
    /// HBlank boundaries, so this bound is guaranteed never to be late.
    #[inline]
    pub fn cycles_until_timer_event(&self) -> u32 {
        let trun = self.trun & 0x0F;
        if trun == 0 {
            return u32::MAX;
        }
        let mut best = u32::MAX;
        let check = |best: &mut u32, idx: usize, period: u32| {
            let rem = self.treg[idx].wrapping_sub(self.tcnt[idx]);
            let ticks = if rem == 0 { 256u32 } else { u32::from(rem) };
            let first = period - (self.prescaler & (period - 1));
            let cyc = first + (ticks - 1) * period;
            if cyc < *best {
                *best = cyc;
            }
        };
        if (trun & 0x01) != 0 {
            match self.t01mod & 0x03 {
                1 => check(&mut best, 0, 128),
                2 => check(&mut best, 0, 512),
                3 => check(&mut best, 0, 2048),
                _ => {}
            }
        }
        if (trun & 0x02) != 0 {
            match (self.t01mod >> 2) & 0x03 {
                1 => check(&mut best, 1, 128),
                2 => check(&mut best, 1, 2048),
                3 => check(&mut best, 1, 32768),
                _ => {}
            }
        }
        if (trun & 0x04) != 0 {
            match self.t23mod & 0x03 {
                1 => check(&mut best, 2, 128),
                2 => check(&mut best, 2, 512),
                3 => check(&mut best, 2, 2048),
                _ => {}
            }
        }
        if (trun & 0x08) != 0 {
            match (self.t23mod >> 2) & 0x03 {
                1 => check(&mut best, 3, 128),
                2 => check(&mut best, 3, 2048),
                3 => check(&mut best, 3, 32768),
                _ => {}
            }
        }
        best
    }

    /// Inspect the highest-priority pending interrupt above or equal to `min_level` (`iff`).
    /// Returns `(source, priority_level)` if one is ready.
    #[inline]
    pub fn highest_pending_irq(&self, min_level: u8) -> Option<(IrqSource, u8)> {
        if min_level >= 7
            || self.max_pending_irq_level == 0
            || self.max_pending_irq_level < min_level
        {
            return None;
        }
        self.highest_pending_irq_slow(min_level)
    }

    fn highest_pending_irq_slow(&self, min_level: u8) -> Option<(IrqSource, u8)> {
        let mut best: Option<(IrqSource, u8)> = None;
        for src in IrqSource::ALL {
            let (idx, shift) = src.inte_loc();
            let nib = (self.inte[idx] >> shift) & 0x0F;
            let pending = (nib & 0x08) != 0;
            let level = nib & 0x07;
            if pending && level > 0 && level >= min_level && best.is_none_or(|(_, bl)| level > bl) {
                best = Some((src, level));
            }
        }
        best
    }

    /// Check if any microDMA channel is armed for `src`. Returns channel index `0..=3`.
    pub fn matching_dma_channel(&self, src: IrqSource) -> Option<usize> {
        let code = src.dma_start_code();
        for (i, ch) in self.dma.iter().enumerate() {
            if ch.count > 0 && ch.start_vec == code {
                return Some(i);
            }
        }
        None
    }

    /// Pulse `TI0` (connected to KGE HBlank on Neo Geo Pocket) and advance `T0`/`T1`.
    pub fn pulse_hblank(&mut self) -> [bool; 2] {
        let mut fired = [false; 2];
        // T0 clocked by TI0 when T01MOD bits 1..0 == 0b00
        if (self.trun & 0x01) != 0 && (self.t01mod & 0x03) == 0 && self.increment_timer(0) {
            fired[0] = true;
            self.request_irq(IrqSource::Timer0);
            // Cascade T0 overflow into T1 if T01MOD bits 3..2 == 0b00
            if (self.trun & 0x02) != 0
                && ((self.t01mod >> 2) & 0x03) == 0
                && self.increment_timer(1)
            {
                fired[1] = true;
                self.request_irq(IrqSource::Timer1);
            }
        }
        fired
    }

    /// Advance prescaled timers `T0`–`T3` by `cycles` TLCS-900/H cycles.
    /// Returns `true` if Timer 3 overflowed (connected to Z80 `/INT` on NGP).
    #[inline]
    pub fn tick_timers(&mut self, cycles: u32) -> bool {
        let prev = self.prescaler;
        let next = prev.wrapping_add(cycles);
        self.prescaler = next;
        let t1_ticks = (next >> 7).wrapping_sub(prev >> 7);
        if t1_ticks == 0 || (self.trun & 0x0F) == 0 {
            return false;
        }
        self.tick_timers_slow(prev, next, t1_ticks)
    }

    fn tick_timers_slow(&mut self, prev: u32, next: u32, t1_ticks: u32) -> bool {
        let mut t3_ovf = false;

        // TMP95C061F prescaler taps (from 6.144 MHz):
        // T1   = /128   (bit 7 transitions  -> 48,000 Hz, 20.83 us)
        // T4   = /512   (bit 9 transitions  -> 12,000 Hz)
        // T16  = /2048  (bit 11 transitions ->  3,000 Hz)
        // T256 = /32768 (bit 15 transitions ->  187.5 Hz)
        let t4_ticks = (next >> 9).wrapping_sub(prev >> 9);
        let t16_ticks = (next >> 11).wrapping_sub(prev >> 11);
        let t256_ticks = (next >> 15).wrapping_sub(prev >> 15);

        // Timer 0 (internal clocks 1=T1, 2=T4, 3=T16)
        let mut t0_ovf = 0u32;
        if (self.trun & 0x01) != 0 {
            let ticks = match self.t01mod & 0x03 {
                1 => t1_ticks,
                2 => t4_ticks,
                3 => t16_ticks,
                _ => 0,
            };
            for _ in 0..ticks {
                if self.increment_timer(0) {
                    t0_ovf += 1;
                    self.request_irq(IrqSource::Timer0);
                }
            }
        }

        // Timer 1 (0=T0 overflow, 1=T1, 2=T16, 3=T256)
        if (self.trun & 0x02) != 0 {
            let ticks = match (self.t01mod >> 2) & 0x03 {
                0 => t0_ovf,
                1 => t1_ticks,
                2 => t16_ticks,
                3 => t256_ticks,
                _ => 0,
            };
            for _ in 0..ticks {
                if self.increment_timer(1) {
                    self.request_irq(IrqSource::Timer1);
                }
            }
        }

        // Timer 2 (1=T1, 2=T4, 3=T16)
        let mut t2_ovf = 0u32;
        if (self.trun & 0x04) != 0 {
            let ticks = match self.t23mod & 0x03 {
                1 => t1_ticks,
                2 => t4_ticks,
                3 => t16_ticks,
                _ => 0,
            };
            for _ in 0..ticks {
                if self.increment_timer(2) {
                    t2_ovf += 1;
                    self.request_irq(IrqSource::Timer2);
                }
            }
        }

        // Timer 3 (0=T2 overflow, 1=T1, 2=T16, 3=T256)
        if (self.trun & 0x08) != 0 {
            let ticks = match (self.t23mod >> 2) & 0x03 {
                0 => t2_ovf,
                1 => t1_ticks,
                2 => t16_ticks,
                3 => t256_ticks,
                _ => 0,
            };
            for _ in 0..ticks {
                if self.increment_timer(3) {
                    self.request_irq(IrqSource::Timer3);
                    // TO3 (TFF3) toggles on every Timer 3 overflow; one falling edge
                    // every two overflows clocks Z80 /INT (~245 Hz at T1, TREG3=98).
                    self.tff3 = !self.tff3;
                    if !self.tff3 {
                        t3_ovf = true;
                    }
                }
            }
        }
        t3_ovf
    }

    #[inline]
    fn increment_timer(&mut self, idx: usize) -> bool {
        self.tcnt[idx] = self.tcnt[idx].wrapping_add(1);
        if self.tcnt[idx] == self.treg[idx] {
            self.tcnt[idx] = 0;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hblank_clocks_timer0_and_triggers_irq() {
        let mut p = Peripherals::new();
        p.write_sfr(0x22, 3); // TREG0 = 3 scanlines
        p.write_sfr(0x24, 0x00); // T0 clock = TI0 (HBlank)
        p.write_sfr(0x73, 0x05); // INTT0 priority 5
        p.write_sfr(0x20, 0x01); // TRUN: T0 on

        assert_eq!(p.pulse_hblank(), [false, false]);
        assert_eq!(p.pulse_hblank(), [false, false]);
        assert_eq!(p.pulse_hblank(), [true, false]);
        assert_eq!(p.highest_pending_irq(0), Some((IrqSource::Timer0, 5)));
    }

    #[test]
    fn micro_dma_transfers_block_and_signals_completion() {
        let mut mem = [0u8; 64];
        mem[0] = 0xAA;
        mem[1] = 0xBB;
        let mut ch = MicroDmaChannel { src: 0, dst: 16, count: 2, mode: 0x08, start_vec: 0x10 };
        // mode 0x08 = byte size (0), dir 2 (src++)
        let done1 = ch.transfer_one(
            &mut mem,
            |m, a, _| u32::from(m[a as usize]),
            |m, a, _, v| m[a as usize] = v as u8,
        );
        assert!(!done1);
        assert_eq!(mem[16], 0xAA);
        assert_eq!(ch.src, 1);
        let done2 = ch.transfer_one(
            &mut mem,
            |m, a, _| u32::from(m[a as usize]),
            |m, a, _, v| m[a as usize] = v as u8,
        );
        assert!(done2);
        assert_eq!(mem[16], 0xBB);
        assert_eq!(ch.count, 0);
    }

    #[test]
    fn rtc_advances_deterministically_in_bcd() {
        let mut rtc = Rtc::default();
        assert_eq!(rtc.read_reg(0x91), 0x00);
        assert_eq!(rtc.read_reg(0x92), 0x01);
        assert_eq!(rtc.read_reg(0x94), 0x12);
        for _ in 0..60 {
            rtc.tick_frame();
        }
        assert_eq!(rtc.read_reg(0x96), 0x01);
    }

    #[test]
    fn cycles_until_timer_event_is_never_late_across_random_states() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || -> u32 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as u32
        };
        for _ in 0..500 {
            let mut p = Peripherals::new();
            p.trun = (next() & 0x0F) as u8;
            p.t01mod = (next() & 0x0F) as u8;
            p.t23mod = (next() & 0x0F) as u8;
            for i in 0..4 {
                p.treg[i] = (next() & 0x0F) as u8; // keep periods short for exact stepping
                p.tcnt[i] = (next() & 0x0F) as u8;
            }
            p.prescaler = next() & 0x7FFF;
            // Enable all timer IRQs so any overflow is immediately observable.
            p.inte = [0; 12];
            p.inte[3] = 0x33;
            p.inte[4] = 0x33;
            p.refresh_caches();

            let predicted = p.cycles_until_timer_event();
            if predicted == u32::MAX {
                for _ in 0..2048 {
                    let t3 = p.tick_timers(1);
                    assert!(!t3 && !p.has_pending_irq(), "timer fired when u32::MAX predicted");
                }
            } else {
                // Step up to predicted - 1: nothing may fire.
                let mut check_p = p.clone();
                let mut left = predicted - 1;
                while left > 0 {
                    let step = left.min(64);
                    let t3 = check_p.tick_timers(step);
                    assert!(
                        !t3 && !check_p.has_pending_irq(),
                        "timer fired before predicted={predicted}"
                    );
                    left -= step;
                }
                // One more cycle MUST fire a timer overflow IRQ.
                let _ = check_p.tick_timers(1);
                assert!(
                    check_p.has_pending_irq(),
                    "predicted={predicted} did not trigger timer overflow"
                );
            }
        }
    }
}
