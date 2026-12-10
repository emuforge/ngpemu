//! Full Neo Geo Pocket / Neo Geo Pocket Color machine bus and frame execution.

use crate::audio::{Audio, SAMPLE_RATE};
use crate::bios::{BIOS_RETI_ADDR, Bios, HLE_SYSCALL_BASE, Language};
use crate::cart::{CartHeader, Cartridge, LoadError};
use crate::cpu::{ADDR_MASK, Bus, OpSize, Tlcs900h};
use crate::kge::{CYCLES_PER_FRAME, FRAME_RATE, Kge, MonoPalette, SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::timers::{Input, IrqSource, Peripherals};
use crate::{PowerOn, state};

/// Hardware model selector.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Model {
    /// Automatically choose Neo Geo Pocket Color hardware (supports both color
    /// and backward-compatible monochrome cartridges).
    #[default]
    Auto = 0,
    /// Original 1998 monochrome Neo Geo Pocket (K1GE).
    NeoGeoPocket = 1,
    /// 1999 Neo Geo Pocket Color (K2GE).
    NeoGeoPocketColor = 2,
}

impl Model {
    /// Decode from a setting index (`0` = Auto, `1` = NGP Mono, `2` = NGPC Color).
    pub const fn from_setting(idx: i32) -> Self {
        match idx {
            1 => Self::NeoGeoPocket,
            2 => Self::NeoGeoPocketColor,
            _ => Self::Auto,
        }
    }
}

/// Hardware subsystem bundle borrowed by the TLCS-900/H `Bus` implementation.
#[derive(Clone, Debug)]
pub struct Hardware {
    /// 12 KiB main work RAM (`$004000..=$006FFF`).
    pub ram: Vec<u8>,
    /// Loaded cartridge (CS0 + optional CS1 NOR Flash).
    pub cart: Cartridge,
    /// K1GE / K2GE video display processor (`$008000..=$00BFFF`).
    pub kge: Kge,
    /// Z80 + T6W28 PSG + dual DAC audio subsystem (`$007000..=$007FFF`).
    pub audio: Audio,
    /// TMP95C061F timers, microDMA, interrupt controller, RTC, and input (`$0000..=$00FF`).
    pub periph: Peripherals,
    /// 64 KiB BIOS ROM (`$FF0000..=$FFFFFF`).
    pub bios: Bios,
    /// True if emulating Neo Geo Pocket Color hardware (K2GE).
    pub is_color_hw: bool,
    /// Configured system language (`$006F87`).
    pub language: Language,
    /// Power-on determinism configuration.
    pub power_on: PowerOn,
    /// Master-clock cycles accumulated for lazy Z80/T6W28 catch-up.
    /// Flushed before any shared-RAM / audio-SFR / INT5 / TO3 / scanline / savestate boundary.
    pub pending_audio_cycles: u32,
    /// Master-clock cycles accumulated inside the current event-driven CPU batch
    /// that have not yet been applied to `periph.tick_timers`.
    batch_timer_cycles: u32,
    /// Set by SFR/BIOS/audio side effects that require ending the current CPU batch early.
    batch_break: bool,
}

impl Hardware {
    /// Catch up the Z80, T6W28 PSG, and 48 kHz mixer by any accumulated master cycles.
    /// Returns `true` if the Z80 asserted `INT5` (`$C000`) during catch-up.
    #[inline]
    pub fn flush_audio(&mut self) -> bool {
        let c = self.pending_audio_cycles;
        if c == 0 {
            return false;
        }
        self.pending_audio_cycles = 0;
        self.audio.tick(c);
        if self.audio.take_main_irq() {
            self.periph.request_irq(IrqSource::Sound);
            self.batch_break = true;
            true
        } else {
            false
        }
    }
    /// Read a byte from the 24-bit TLCS-900/H address space.
    #[inline]
    pub fn read8(&self, addr: u32) -> u8 {
        let a = addr & ADDR_MASK;
        if (0x0020_0000..=0x003F_FFFF).contains(&a) {
            return self.cart.read_cs0(a - 0x0020_0000);
        }
        if (0x0000_4000..=0x0000_6FFF).contains(&a) {
            return self.ram[(a - 0x4000) as usize];
        }
        match a {
            0x0000_8000..=0x0000_BFFF => self.kge.read8((a - 0x8000) as usize),
            0x0000_0000..=0x0000_00FF => match a & 0xFF {
                0xA2 => self.audio.dac_right,
                0xA3 => self.audio.dac_left,
                0xB8 => {
                    if self.audio.dac_active {
                        0x55
                    } else {
                        0xAA
                    }
                }
                0xB9 => {
                    if self.audio.z80_active {
                        0x55
                    } else {
                        0xAA
                    }
                }
                0xBC => self.audio.comm_byte,
                _ => self.periph.read_sfr(a),
            },
            0x0000_7000..=0x0000_7FFF => self.audio.ram[(a - 0x7000) as usize],
            0x0080_0000..=0x009F_FFFF => self.cart.read_cs1(a - 0x0080_0000),
            0x00FF_0000..=0x00FF_FFFF => self.bios.read8(a - 0x00FF_0000),
            _ => 0xFF,
        }
    }

    /// Write a byte to the 24-bit TLCS-900/H address space.
    #[inline]
    pub fn write8(&mut self, addr: u32, val: u8) {
        let a = addr & ADDR_MASK;
        if (0x0000_4000..=0x0000_6FFF).contains(&a) {
            self.ram[(a - 0x4000) as usize] = val;
            return;
        }
        match a {
            0x0000_8000..=0x0000_BFFF => self.kge.write8((a - 0x8000) as usize, val),
            0x0000_0000..=0x0000_00FF => {
                let sfr = a & 0xFF;
                match sfr {
                    0x20 | 0x22 | 0x23 | 0x24 | 0x26 | 0x27 | 0x28 => {
                        if self.batch_timer_cycles != 0 {
                            let tc = self.batch_timer_cycles;
                            self.batch_timer_cycles = 0;
                            let _ = self.periph.tick_timers(tc);
                        }
                        self.batch_break = true;
                    }
                    0x71 => {
                        self.flush_audio();
                        self.batch_break = true;
                    }
                    0x70 | 0x72..=0x7B | 0x80 => {
                        self.batch_break = true;
                    }
                    0xA2 => {
                        self.flush_audio();
                        self.audio.dac_right = val;
                    }
                    0xA3 => {
                        self.flush_audio();
                        self.audio.dac_left = val;
                    }
                    0xB8 => {
                        self.flush_audio();
                        self.audio.write_dac_ctrl(val);
                    }
                    0xB9 => {
                        self.flush_audio();
                        self.audio.write_z80_ctrl(val);
                    }
                    0xBA => {
                        self.flush_audio();
                        self.audio.trigger_z80_nmi();
                    }
                    0xBC => {
                        self.flush_audio();
                        self.audio.comm_byte = val;
                    }
                    _ => {}
                }
                self.periph.write_sfr(a, val);
            }
            0x0000_7000..=0x0000_7FFF => {
                self.flush_audio();
                self.audio.ram[(a - 0x7000) as usize] = val;
            }
            0x0020_0000..=0x003F_FFFF => self.cart.write_cs0(a - 0x0020_0000, val),
            0x0080_0000..=0x009F_FFFF => self.cart.write_cs1(a - 0x0080_0000, val),
            _ => {}
        }
    }

    /// Read a sized value for microDMA transfers.
    fn read_sized(&self, addr: u32, size: OpSize) -> u32 {
        match size {
            OpSize::Byte => u32::from(self.read8(addr)),
            OpSize::Word => {
                let lo = u32::from(self.read8(addr));
                let hi = u32::from(self.read8(addr.wrapping_add(1)));
                lo | (hi << 8)
            }
            OpSize::Long => {
                let b0 = u32::from(self.read8(addr));
                let b1 = u32::from(self.read8(addr.wrapping_add(1)));
                let b2 = u32::from(self.read8(addr.wrapping_add(2)));
                let b3 = u32::from(self.read8(addr.wrapping_add(3)));
                b0 | (b1 << 8) | (b2 << 16) | (b3 << 24)
            }
        }
    }

    /// Write a sized value for microDMA transfers.
    fn write_sized(&mut self, addr: u32, size: OpSize, val: u32) {
        match size {
            OpSize::Byte => self.write8(addr, val as u8),
            OpSize::Word => {
                self.write8(addr, val as u8);
                self.write8(addr.wrapping_add(1), (val >> 8) as u8);
            }
            OpSize::Long => {
                self.write8(addr, val as u8);
                self.write8(addr.wrapping_add(1), (val >> 8) as u8);
                self.write8(addr.wrapping_add(2), (val >> 16) as u8);
                self.write8(addr.wrapping_add(3), (val >> 24) as u8);
            }
        }
    }
    /// Slow-path bus read for KGE, SFRs, Z80 shared RAM, CS1, BIOS, and unmapped regions.
    #[cold]
    #[inline(never)]
    fn read8_bus_slow(&mut self, a: u32) -> u8 {
        if (0x0000_7000..=0x0000_7FFF).contains(&a)
            || (a <= 0x00FF && matches!(a & 0xFF, 0x71 | 0xA2 | 0xA3 | 0xB8 | 0xB9 | 0xBC))
        {
            self.flush_audio();
        }
        Hardware::read8(self, a)
    }

    #[cold]
    #[inline(never)]
    fn read16_bus_slow(&mut self, a: u32) -> u16 {
        let lo = u16::from(Bus::read8(self, a));
        let hi = u16::from(Bus::read8(self, a.wrapping_add(1)));
        lo | (hi << 8)
    }

    #[cold]
    #[inline(never)]
    fn read32_bus_slow(&mut self, a: u32) -> u32 {
        let lo = u32::from(Bus::read16(self, a));
        let hi = u32::from(Bus::read16(self, a.wrapping_add(2)));
        lo | (hi << 16)
    }

    #[cold]
    #[inline(never)]
    fn write8_bus_slow(&mut self, a: u32, val: u8) {
        Hardware::write8(self, a, val);
    }

    #[cold]
    #[inline(never)]
    fn write16_bus_slow(&mut self, a: u32, val: u16) {
        Hardware::write8(self, a, val as u8);
        Hardware::write8(self, a.wrapping_add(1), (val >> 8) as u8);
    }

    #[cold]
    #[inline(never)]
    fn write32_bus_slow(&mut self, a: u32, val: u32) {
        Bus::write16(self, a, val as u16);
        Bus::write16(self, a.wrapping_add(2), (val >> 16) as u16);
    }
}

impl Bus for Hardware {
    #[inline(always)]
    fn read8(&mut self, addr: u32) -> u8 {
        let a = addr & ADDR_MASK;
        let rom_off = a.wrapping_sub(0x0020_0000) as usize;
        if let Some(&b) = self.cart.cs0.fast_rom_slice().get(rom_off) {
            return b;
        }
        let ram_off = a.wrapping_sub(0x0000_4000) as usize;
        if let Some(&b) = self.ram.get(ram_off) {
            return b;
        }
        self.read8_bus_slow(a)
    }

    #[inline(always)]
    fn read16(&mut self, addr: u32) -> u16 {
        let a = addr & ADDR_MASK;
        let rom_off = a.wrapping_sub(0x0020_0000) as usize;
        if let Some(slice) = self.cart.cs0.fast_rom_slice().get(rom_off..rom_off.wrapping_add(2)) {
            return u16::from_le_bytes([slice[0], slice[1]]);
        }
        let ram_off = a.wrapping_sub(0x0000_4000) as usize;
        if let Some(slice) = self.ram.get(ram_off..ram_off.wrapping_add(2)) {
            return u16::from_le_bytes([slice[0], slice[1]]);
        }
        self.read16_bus_slow(a)
    }

    #[inline(always)]
    fn read32(&mut self, addr: u32) -> u32 {
        let a = addr & ADDR_MASK;
        let rom_off = a.wrapping_sub(0x0020_0000) as usize;
        if let Some(slice) = self.cart.cs0.fast_rom_slice().get(rom_off..rom_off.wrapping_add(4)) {
            return u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
        }
        let ram_off = a.wrapping_sub(0x0000_4000) as usize;
        if let Some(slice) = self.ram.get(ram_off..ram_off.wrapping_add(4)) {
            return u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
        }
        self.read32_bus_slow(a)
    }

    #[inline(always)]
    fn write8(&mut self, addr: u32, val: u8) {
        let a = addr & ADDR_MASK;
        let ram_off = a.wrapping_sub(0x0000_4000) as usize;
        if let Some(slot) = self.ram.get_mut(ram_off) {
            *slot = val;
            return;
        }
        self.write8_bus_slow(a, val);
    }

    #[inline(always)]
    fn write16(&mut self, addr: u32, val: u16) {
        let a = addr & ADDR_MASK;
        let ram_off = a.wrapping_sub(0x0000_4000) as usize;
        if let Some(slice) = self.ram.get_mut(ram_off..ram_off.wrapping_add(2)) {
            slice.copy_from_slice(&val.to_le_bytes());
            return;
        }
        self.write16_bus_slow(a, val);
    }

    #[inline(always)]
    fn write32(&mut self, addr: u32, val: u32) {
        let a = addr & ADDR_MASK;
        let ram_off = a.wrapping_sub(0x0000_4000) as usize;
        if let Some(slice) = self.ram.get_mut(ram_off..ram_off.wrapping_add(4)) {
            slice.copy_from_slice(&val.to_le_bytes());
            return;
        }
        self.write32_bus_slow(a, val);
    }

    #[inline]
    fn read_cr(&self, cr: u8, size: OpSize) -> u32 {
        self.periph.read_dma_cr(cr, size)
    }

    #[inline]
    fn write_cr(&mut self, cr: u8, size: OpSize, val: u32) {
        self.periph.write_dma_cr(cr, size, val);
    }

    fn on_swi(&mut self, num: u8, cpu: &mut Tlcs900h) -> bool {
        if !self.bios.hle {
            return false;
        }
        if num == 1 {
            // Standard NGP BIOS software interrupt: RW3 (bank 3 high byte of WA = 0x31)
            // selects the BIOS vector index 0..=23.
            let idx = usize::from(cpu.read_r8_ext(0x31));
            self.bios.exec_syscall(
                idx,
                cpu,
                &mut self.ram,
                &mut self.kge,
                &mut self.periph,
                &mut self.cart,
            );
            self.batch_break = true;
            return true;
        }
        false
    }

    fn on_bios_call(&mut self, pc: u32, cpu: &mut Tlcs900h) -> Option<u32> {
        if !self.bios.hle {
            return None;
        }
        // Check HLE BIOS vector stubs ($FFF000..$FFF06F, 28 entries)
        if (HLE_SYSCALL_BASE..HLE_SYSCALL_BASE + 112).contains(&pc) && (pc & 3) == 0 {
            let idx = ((pc - HLE_SYSCALL_BASE) >> 2) as usize;
            self.bios.exec_syscall(
                idx,
                cpu,
                &mut self.ram,
                &mut self.kge,
                &mut self.periph,
                &mut self.cart,
            );
            // Return to caller just as a `CALL ($FFFE00 + idx*4)` expects.
            cpu.pc = cpu.pop32(self) & ADDR_MASK;
            self.batch_break = true;
            return Some(24);
        }

        // Check BIOS hardware-interrupt trampolines ($FFF100..$FFF13F)
        if let Some((ram_vec, is_vblank)) = Bios::irq_trampoline_target(pc) {
            if is_vblank {
                // Mirror controller register $00B0 into BIOS shadow $006F82 on VBlank.
                self.ram[0x2F82] = self.periph.input.bits;
            }
            let target = self.read_sized(ram_vec, OpSize::Long) & ADDR_MASK;
            if target != 0 && target != BIOS_RETI_ADDR {
                cpu.pc = target;
                return Some(8);
            }
            // No user vector installed: execute RETI immediately.
            let sr = cpu.pop16(self);
            let ret = cpu.pop32(self) & ADDR_MASK;
            cpu.set_sr(sr);
            cpu.pc = ret;
            cpu.intnest = cpu.intnest.saturating_sub(1);
            return Some(12);
        }

        None
    }
}

/// Complete SNK Neo Geo Pocket / Neo Geo Pocket Color console.
#[derive(Clone, Debug)]
pub struct NeoGeoPocket {
    /// Main Toshiba TLCS-900/H CPU.
    pub cpu: Tlcs900h,
    /// Bus-attached hardware subsystems.
    pub hw: Hardware,
    /// Configured model setting (`Auto`, `NeoGeoPocket`, `NeoGeoPocketColor`).
    pub model: Model,
    /// Lower-case SHA-1 digest of the loaded ROM (binds savestates to the game).
    pub rom_sha1: String,
    /// Total frames executed since reset.
    pub frames: u64,
}

impl NeoGeoPocket {
    /// Load a cartridge with default settings (`Model::Auto`, English, Grayscale mono palette).
    pub fn load(rom: &[u8]) -> Result<Self, LoadError> {
        Self::load_with_options(
            rom,
            Model::Auto,
            Language::English,
            MonoPalette::Grayscale,
            PowerOn::default(),
        )
    }

    /// Load a cartridge with explicit hardware model, language, monochrome
    /// palette, and determinism options.
    pub fn load_with_options(
        rom: &[u8],
        model: Model,
        language: Language,
        mono_palette: MonoPalette,
        power_on: PowerOn,
    ) -> Result<Self, LoadError> {
        let cart = Cartridge::load(rom)?;
        let is_color_hw = match model {
            Model::NeoGeoPocket => false,
            Model::NeoGeoPocketColor | Model::Auto => true,
        };
        let mut kge = Kge::new(is_color_hw);
        kge.mono_palette = mono_palette;
        let hw = Hardware {
            ram: vec![power_on.ram_fill; 0x3000],
            cart,
            kge,
            audio: Audio::new(),
            periph: Peripherals::new(),
            bios: Bios::new_hle(),
            is_color_hw,
            language,
            power_on,
            pending_audio_cycles: 0,
            batch_timer_cycles: 0,
            batch_break: false,
        };
        let rom_sha1 = sha1_hex(rom);
        let mut ngp = Self { cpu: Tlcs900h::new(), hw, model, rom_sha1, frames: 0 };
        ngp.reset();
        Ok(ngp)
    }

    /// Load an optional developer-only external 64 KiB BIOS image (never used
    /// in published builds) and reset from `$FFFF00`.
    pub fn load_external_bios(&mut self, bytes: &[u8]) -> bool {
        if let Some(bios) = Bios::from_external(bytes) {
            self.hw.bios = bios;
            self.reset();
            true
        } else {
            false
        }
    }

    /// Reset the console while preserving Flash save data.
    pub fn reset(&mut self) {
        self.hw.ram.fill(self.hw.power_on.ram_fill);
        self.hw.audio = Audio::new();
        self.hw.pending_audio_cycles = 0;
        self.hw.batch_timer_cycles = 0;
        self.hw.batch_break = false;
        self.hw.periph = Peripherals::new();
        self.hw.cart.cs0.state = crate::cart::FlashState::ReadArray;
        self.hw.cart.cs1.state = crate::cart::FlashState::ReadArray;
        self.frames = 0;

        if self.hw.bios.hle {
            self.hw.bios.call_counts = [0; 28];
            self.hw.kge.is_color_hw = self.hw.is_color_hw;
            self.hw.bios.init_handoff(
                &mut self.cpu,
                &mut self.hw.ram,
                &mut self.hw.kge,
                &mut self.hw.periph,
                &self.hw.cart,
                self.hw.language,
            );
        } else {
            self.hw.kge.reset_registers();
            self.cpu.reset(&mut self.hw);
        }
    }

    /// Parsed cartridge header.
    #[inline]
    pub fn header(&self) -> &CartHeader {
        &self.hw.cart.header
    }

    /// True if currently emulating Neo Geo Pocket Color hardware.
    #[inline]
    pub const fn is_color_hardware(&self) -> bool {
        self.hw.is_color_hw
    }

    /// Update the live monochrome K1GE palette (applies immediately).
    #[inline]
    pub fn set_mono_palette(&mut self, palette: MonoPalette) {
        self.hw.kge.mono_palette = palette;
    }

    /// Update the system language (`$006F87` takes effect at reset or immediately
    /// for games that re-read `$006F87`).
    #[inline]
    pub fn set_language(&mut self, language: Language) {
        self.hw.language = language;
        self.hw.ram[0x2F87] = language as u8;
    }

    /// Native frame rate (`~59.95 Hz`).
    #[inline]
    pub const fn frame_rate(&self) -> f64 {
        FRAME_RATE
    }

    /// Native audio sample rate (`48,000 Hz`).
    #[inline]
    pub const fn sound_rate(&self) -> f64 {
        SAMPLE_RATE as f64
    }

    /// Screen dimensions `(160, 152)`.
    #[inline]
    pub const fn dimensions() -> (u32, u32) {
        (SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32)
    }

    /// Run exactly one video frame (`199` scanlines, `102,485` master clock cycles).
    pub fn run_frame(&mut self, input: Input) {
        self.hw.periph.input = input;
        self.hw.ram[0x2F82] = input.bits;
        self.hw.audio.clear_buffer();
        self.hw.batch_timer_cycles = 0;
        self.hw.batch_break = false;

        let mut remaining = CYCLES_PER_FRAME;
        while remaining > 0 {
            let div = self.hw.periph.clock_divider();
            let int5_enabled = (self.hw.periph.inte[1] & 0x70) != 0;
            let to_scanline =
                crate::kge::CYCLES_PER_SCANLINE.saturating_sub(self.hw.kge.line_cycles);
            let to_timer = self.hw.periph.cycles_until_timer_event();
            let budget = remaining.min(to_scanline).min(to_timer);

            if !int5_enabled && !self.hw.periph.has_pending_irq() && budget > 0 {
                if self.cpu.halted {
                    // Fast-forward HALT in exact 4*div master-cycle steps up to the next event.
                    let step_unit = 4u32.saturating_mul(div);
                    let steps = budget.div_ceil(step_unit);
                    let total_cpu = steps.saturating_mul(4);
                    let step = steps.saturating_mul(step_unit).min(remaining);
                    self.cpu.cycles = self.cpu.cycles.wrapping_add(u64::from(total_cpu));
                    remaining -= step;
                    self.hw.pending_audio_cycles += step;
                    self.hw.kge.line_cycles += step;
                    self.hw.batch_timer_cycles = step;
                    self.finish_step_events(false);
                    continue;
                }

                if div == 1 {
                    // Event-driven inner CPU loop: run until scanline/timer/frame boundary
                    // or an SFR/BIOS/audio event sets `batch_break`.
                    self.hw.batch_break = false;
                    let mut elapsed = 0u32;
                    while elapsed < budget && !self.hw.batch_break {
                        let c = self.cpu.step(&mut self.hw);
                        let step = c.min(remaining - elapsed);
                        elapsed += step;
                        self.hw.pending_audio_cycles += step;
                        self.hw.kge.line_cycles += step;
                        self.hw.batch_timer_cycles += step;
                        if self.cpu.halted {
                            break;
                        }
                    }
                    remaining -= elapsed;
                    self.finish_step_events(false);
                    continue;
                }
            }

            // Exact single-instruction step when clock_div > 1, INT5 is unmasked, or an IRQ is deliverable.
            let cpu_cycles = self.cpu.step(&mut self.hw);
            let master_cycles = cpu_cycles.saturating_mul(self.hw.periph.clock_divider());
            let step = master_cycles.min(remaining);
            remaining -= step;
            self.hw.pending_audio_cycles += step;
            self.hw.kge.line_cycles += step;
            self.hw.batch_timer_cycles = step;
            self.finish_step_events(true);
        }

        if self.hw.flush_audio() {
            self.try_micro_dma(IrqSource::Sound);
        }
        self.hw.periph.rtc.tick_frame();
        self.hw.cart.flush_save_cache();
        self.frames += 1;
    }

    /// Commit pending KGE scanline, timer, audio, and interrupt events after a step or batch.
    #[inline]
    fn finish_step_events(&mut self, check_int5_enabled: bool) {
        let ev = self.hw.kge.check_scanline();
        if ev.hblank {
            let fired = self.hw.periph.pulse_hblank();
            if fired[0] {
                self.try_micro_dma(IrqSource::Timer0);
            }
            if fired[1] {
                self.try_micro_dma(IrqSource::Timer1);
            }
        }
        if ev.vblank_irq {
            self.hw.periph.request_irq(IrqSource::VBlank);
            self.try_micro_dma(IrqSource::VBlank);
        }

        let timer_cycles = self.hw.batch_timer_cycles;
        self.hw.batch_timer_cycles = 0;
        if timer_cycles != 0 && self.hw.periph.tick_timers(timer_cycles) {
            if self.hw.flush_audio() {
                self.try_micro_dma(IrqSource::Sound);
            }
            self.hw.audio.request_z80_irq();
        }

        if (ev.hblank
            || ev.vblank_irq
            || ev.frame_complete
            || (check_int5_enabled && (self.hw.periph.inte[1] & 0x70) != 0))
            && self.hw.flush_audio()
        {
            self.try_micro_dma(IrqSource::Sound);
        }

        if self.hw.periph.has_pending_irq() {
            self.service_interrupts();
        }
    }

    /// Execute one microDMA transfer if any channel is armed for `src`.
    fn try_micro_dma(&mut self, src: IrqSource) {
        if let Some(ch_idx) = self.hw.periph.matching_dma_channel(src) {
            self.hw.flush_audio();
            // Clear the triggering IRQ because microDMA consumes it.
            self.hw.periph.clear_irq(src);
            let mut ch = self.hw.periph.dma[ch_idx];
            let finished = ch.transfer_one(
                &mut self.hw,
                |hw, a, sz| hw.read_sized(a, sz),
                |hw, a, sz, v| hw.write_sized(a, sz, v),
            );
            self.hw.periph.dma[ch_idx] = ch;
            if finished {
                let tc = match ch_idx {
                    0 => IrqSource::Dma0,
                    1 => IrqSource::Dma1,
                    2 => IrqSource::Dma2,
                    _ => IrqSource::Dma3,
                };
                self.hw.periph.request_irq(tc);
            }
        }
    }

    /// Check the interrupt priority controller and accept the highest pending IRQ.
    fn service_interrupts(&mut self) {
        let min_level = self.cpu.iff();
        if let Some((src, level)) = self.hw.periph.highest_pending_irq(min_level) {
            let taken = self.cpu.accept_interrupt(&mut self.hw, level, src.vector_addr());
            if taken > 0 {
                self.hw.periph.clear_irq(src);
            }
        }
    }

    /// Write the current `160 × 152` frame as packed RGBA8888 into `out`.
    #[inline]
    pub fn write_picture_rgba(&self, out: &mut [u8]) {
        self.hw.kge.write_rgba(out);
    }

    /// Return the current `160 × 152` frame as packed RGB888.
    #[inline]
    pub fn picture_rgb(&self) -> Vec<u8> {
        self.hw.kge.picture_rgb()
    }

    /// Interleaved 48 kHz stereo `i16` samples produced during the last frame.
    #[inline]
    pub fn audio(&self) -> &[i16] {
        &self.hw.audio.buffer
    }

    /// Compact `NGPF` battery save overlay (empty if Flash has not been written).
    #[inline]
    pub fn save_data(&mut self) -> &[u8] {
        self.hw.cart.save_data()
    }

    /// Immutable view of the current `NGPF` battery save overlay (empty if none).
    #[inline]
    pub fn save_data_ref(&self) -> &[u8] {
        self.hw.cart.save_data_ref()
    }

    /// Restore a previously saved `NGPF` battery save overlay.
    #[inline]
    pub fn load_save(&mut self, saved: &[u8]) {
        self.hw.cart.load_save(saved);
        self.hw.cart.flush_save_cache();
    }

    /// Serialize complete console state into a versioned `forge-state` blob.
    pub fn save_state(&mut self) -> Vec<u8> {
        self.hw.flush_audio();
        state::save(self)
    }

    /// Restore complete console state from a versioned `forge-state` blob.
    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), String> {
        let res = state::load(self, bytes);
        if res.is_ok() {
            self.hw.pending_audio_cycles = 0;
            self.hw.batch_timer_cycles = 0;
            self.hw.batch_break = false;
        }
        res
    }
}

/// Lower-case hex SHA-1 digest of `data` (used to identify cartridge titles).
pub fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut buf = data.to_vec();
    buf.push(0x80);
    while (buf.len() % 64) != 56 {
        buf.push(0);
    }
    buf.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in buf.as_chunks::<64>().0 {
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp =
                a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    format!("{:08x}{:08x}{:08x}{:08x}{:08x}", h[0], h[1], h[2], h[3], h[4])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_bootable_rom() -> Vec<u8> {
        let mut rom = vec![0xFFu8; 512 * 1024];
        rom[0..28].copy_from_slice(b"COPYRIGHT BY SNK CORPORATION");
        rom[0x1C..0x20].copy_from_slice(&0x0020_0040u32.to_le_bytes());
        rom[0x23] = 0x10; // NGPC color
        rom[0x24..0x30].copy_from_slice(b"BOOT TEST   ");
        // Program at $200040:
        //   LD ($83E0), 0x0F   (set BG palette 0 = bright red 0x000F)
        //   LD ($83E1), 0x00
        //   LD ($8118), 0x80   (enable BG palette 0)
        //   HALT
        //   JR -3              (loop forever)
        let code: &[u8] = &[
            0xF1, 0xE0, 0x83, 0x00, 0x0F, // LD ($83E0), 0x0F
            0xF1, 0xE1, 0x83, 0x00, 0x00, // LD ($83E1), 0x00
            0xF1, 0x18, 0x81, 0x00, 0x80, // LD ($8118), 0x80
            0x05, // HALT
            0x68, 0xFD, // JR T, -3
        ];
        rom[0x40..0x40 + code.len()].copy_from_slice(code);
        rom
    }

    #[test]
    fn bootable_rom_renders_colored_frame_and_produces_audio() {
        let rom = make_bootable_rom();
        let mut ngp = NeoGeoPocket::load(&rom).unwrap();
        ngp.run_frame(Input::NONE);
        assert_eq!(ngp.hw.kge.framebuffer[0], 0x000F);
        assert_eq!(ngp.frames, 1);
        assert!(ngp.audio().len() >= 1500);
    }

    #[test]
    fn sha1_matches_standard_rfc3174_vector() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn timer3_overflow_drives_z80_im1_interrupt() {
        let rom = make_bootable_rom();
        let mut ngp = NeoGeoPocket::load(&rom).unwrap();
        // Z80 program at $0000:
        //   $0000: ED 56       IM 1
        //   $0002: FB          EI
        //   $0003: 76          HALT
        //   $0004: 18 FD       JR -3
        //   $0038: 21 00 01    LD HL, $0100
        //   $003B: 34          INC (HL)
        //   $003C: FB          EI
        //   $003D: ED 4D       RETI
        let z80_init: &[u8] = &[0xED, 0x56, 0xFB, 0x76, 0x18, 0xFD];
        ngp.hw.audio.ram[0x00..z80_init.len()].copy_from_slice(z80_init);
        let z80_isr: &[u8] = &[0x21, 0x00, 0x01, 0x34, 0xFB, 0xED, 0x4D];
        ngp.hw.audio.ram[0x38..0x38 + z80_isr.len()].copy_from_slice(z80_isr);
        // Enable audio chip ($00B8), release Z80 ($00B9), configure Timer 3 (T23MOD=0x04 -> T1,
        // TREG3=0x10, TRUN=0x88 -> prescaler + T3).
        ngp.hw.write8(0x00B8, 0x55);
        ngp.hw.write8(0x00B9, 0x55);
        ngp.hw.write8(0x0028, 0x04);
        ngp.hw.write8(0x0027, 0x10);
        ngp.hw.write8(0x0020, 0x88);
        ngp.run_frame(Input::NONE);
        assert!(
            ngp.hw.audio.ram[0x0100] > 0,
            "expected Timer 3 overflow to fire Z80 IM 1 ISR, counter={}",
            ngp.hw.audio.ram[0x0100]
        );
    }

    #[test]
    fn bios_com_get_data_reports_empty_buffer() {
        let rom = make_bootable_rom();
        let mut ngp = NeoGeoPocket::load(&rom).unwrap();
        // Set RA3 = 0x00, invoke VECT_COMGETDATA (0x14) -> must return COM_BUF_EMPTY (0x01)
        ngp.cpu.write_r8_ext(0x30, 0x00);
        ngp.hw.bios.exec_syscall(
            0x14,
            &mut ngp.cpu,
            &mut ngp.hw.ram,
            &mut ngp.hw.kge,
            &mut ngp.hw.periph,
            &mut ngp.hw.cart,
        );
        assert_eq!(ngp.cpu.read_r8_ext(0x30), 0x01);
    }

    #[test]
    fn bios_handoff_initializes_xix_to_cartridge_entry() {
        let rom = make_bootable_rom();
        let ngp = NeoGeoPocket::load(&rom).unwrap();
        assert_eq!(ngp.cpu.pc, 0x0020_0040);
        assert_eq!(ngp.cpu.read_r32_ext(0xF0), 0x0020_0040);
        // 512 KiB (4 Mbit) CS0 Flash chip, no CS1 chip.
        assert_eq!(ngp.hw.ram[0x2C58], 1);
        assert_eq!(ngp.hw.ram[0x2C59], 0);
        assert_eq!(ngp.hw.ram[0x2C5A], 1);
        assert_eq!(ngp.hw.ram[0x2C5B], 0);
    }

    #[test]
    fn bios_intlvset_code_2_sets_timer0_priority() {
        let rom = make_bootable_rom();
        let mut ngp = NeoGeoPocket::load(&rom).unwrap();
        // VECT_INTLVSET (0x04): RB3 = level 3, RC3 = 2 (INTT0)
        ngp.cpu.write_r8_ext(0x35, 3);
        ngp.cpu.write_r8_ext(0x34, 2);
        ngp.hw.bios.exec_syscall(
            0x04,
            &mut ngp.cpu,
            &mut ngp.hw.ram,
            &mut ngp.hw.kge,
            &mut ngp.hw.periph,
            &mut ngp.hw.cart,
        );
        // $0073 (inte[3]): low nibble is INTT0, high nibble is INTT1.
        assert_eq!(ngp.hw.periph.inte[3] & 0x07, 3);
        assert_eq!((ngp.hw.periph.inte[3] >> 4) & 0x07, 0);

        // VECT_INTLVSET with RC3 = 0 (INT0) and RB3 = 0 must NOT disable VBlank (INT4).
        ngp.cpu.write_r8_ext(0x35, 0);
        ngp.cpu.write_r8_ext(0x34, 0);
        ngp.hw.bios.exec_syscall(
            0x04,
            &mut ngp.cpu,
            &mut ngp.hw.ram,
            &mut ngp.hw.kge,
            &mut ngp.hw.periph,
            &mut ngp.hw.cart,
        );
        assert_eq!(ngp.hw.periph.inte[1] & 0x07, 4);
    }

    #[test]
    fn bios_handoff_enables_k2ge_bg_color_and_populates_kana_sysfont() {
        let rom = make_bootable_rom();
        let ngp = NeoGeoPocket::load(&rom).unwrap();
        // K2GE background color register ($8118) is enabled at index 0 with white default ($83E0 = 0x0FFF).
        assert_eq!(ngp.hw.kge.vram[0x0118], 0x80);
        assert_eq!(u16::from_le_bytes([ngp.hw.kge.vram[0x03E0], ngp.hw.kge.vram[0x03E1]]), 0x0FFF);
        // Built-in system font populates hiragana (0x91 = あ, 0xE0 = た) and katakana (0xB1 = ア, 0xDE = ゛).
        for tile in [0x41usize, 0x91, 0xB1, 0xDE, 0xE0, 0xFD] {
            let base = 0x2000 + tile * 16;
            assert!(
                ngp.hw.kge.vram[base..base + 16].iter().any(|&b| b != 0),
                "expected non-empty sysfont glyph at tile 0x{tile:02X}"
            );
        }
    }
}
