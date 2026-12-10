//! Versioned `forge-state` savestates for `ngpemu`.
//!
//! Every mutable subsystem is stored in its own tagged, versioned section
//! (`CPU `, `MEM `, `KGE `, `AUDI`, `TIMR`, `CART`) bound to `"ngpemu"` and the
//! cartridge SHA-1 via `forge_state::pack` / `forge_state::unpack`. Validation
//! runs on a cloned candidate so corrupt or incompatible states never mutate
//! the running console.

use forge_state::{StateIo, Stateful};

use crate::audio::{Audio, T6w28};
use crate::bios::Language;
use crate::cart::FlashState;
use crate::console::{Model, NeoGeoPocket};
use crate::cpu::Tlcs900h;
use crate::kge::{Kge, MonoPalette, SCANLINES_PER_FRAME, SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::timers::{MicroDmaChannel, Peripherals, Rtc};

const EMULATOR_ID: &str = "ngpemu";

impl Stateful for Tlcs900h {
    fn state(&mut self, io: &mut StateIo) {
        self.banks.state(io);
        self.dedicated.state(io);
        self.pc.state(io);
        self.sr.state(io);
        self.f_prime.state(io);
        self.intnest.state(io);
        self.halted.state(io);
        self.cycles.state(io);
        if io.loading() {
            self.pc &= 0x00FF_FFFF;
            self.set_sr(self.sr);
        }
    }
}

impl Stateful for Kge {
    fn state(&mut self, io: &mut StateIo) {
        io.blob(&mut self.vram);
        self.is_color_hw.state(io);
        let mut pal = self.mono_palette as u8;
        pal.state(io);
        if io.loading() {
            self.mono_palette = MonoPalette::from_index(i32::from(pal));
        }
        self.scanline.state(io);
        self.line_cycles.state(io);
        self.in_vblank.state(io);
        self.char_over.state(io);
        for px in &mut self.framebuffer {
            px.state(io);
            if io.loading() {
                *px &= 0x0FFF;
            }
        }
        if io.loading() {
            self.invalidate_sprite_cache();
            if self.scanline >= SCANLINES_PER_FRAME {
                io.fail("invalid KGE scanline in savestate");
            }
        }
    }
}

impl Stateful for T6w28 {
    fn state(&mut self, io: &mut StateIo) {
        self.tone_period.state(io);
        self.tone_counter.state(io);
        self.tone_out.state(io);
        self.noise_ctrl.state(io);
        self.noise_counter.state(io);
        self.noise_lfsr.state(io);
        self.noise_out.state(io);
        self.vol_right.state(io);
        self.vol_left.state(io);
        self.latch_right.state(io);
        self.latch_left.state(io);
        self.psg_div.state(io);
        self.noise_tone2_period.state(io);
    }
}

impl Stateful for Audio {
    fn state(&mut self, io: &mut StateIo) {
        self.z80.state(io);
        io.blob(&mut self.ram);
        self.psg.state(io);
        self.z80_active.state(io);
        self.dac_active.state(io);
        self.z80_irq_pending.state(io);
        self.comm_byte.state(io);
        self.dac_right.state(io);
        self.dac_left.state(io);
        self.main_irq_requested.state(io);
        self.main_cycle_rem.state(io);
        self.sample_acc.state(io);
    }
}

impl Stateful for MicroDmaChannel {
    fn state(&mut self, io: &mut StateIo) {
        self.src.state(io);
        self.dst.state(io);
        self.count.state(io);
        self.mode.state(io);
        self.start_vec.state(io);
        if io.loading() {
            self.src &= 0x00FF_FFFF;
            self.dst &= 0x00FF_FFFF;
        }
    }
}

impl Stateful for Rtc {
    fn state(&mut self, io: &mut StateIo) {
        self.year.state(io);
        self.month.state(io);
        self.day.state(io);
        self.hour.state(io);
        self.minute.state(io);
        self.second.state(io);
        self.weekday.state(io);
        self.frame_acc.state(io);
        if io.loading() {
            self.year %= 100;
            self.month = self.month.clamp(1, 12);
            self.day = self.day.clamp(1, 31);
            self.hour = self.hour.min(23);
            self.minute = self.minute.min(59);
            self.second = self.second.min(59);
            self.weekday %= 7;
        }
    }
}

impl Stateful for Peripherals {
    fn state(&mut self, io: &mut StateIo) {
        self.sfr.state(io);
        self.trun.state(io);
        self.treg.state(io);
        self.tcnt.state(io);
        self.tff3.state(io);
        self.t01mod.state(io);
        self.t23mod.state(io);
        self.prescaler.state(io);
        self.inte.state(io);
        self.dma.state(io);
        self.clock_gear.state(io);
        self.rtc.state(io);
        self.input.bits.state(io);
        self.power_status.state(io);
        if io.loading() {
            self.refresh_caches();
        }
    }
}

fn visit_console(ngp: &mut NeoGeoPocket, io: &mut StateIo) {
    io.section(*b"CPU ", 1, |io, _| {
        ngp.cpu.state(io);
        ngp.frames.state(io);
        let mut model = ngp.model as u8;
        model.state(io);
        ngp.hw.is_color_hw.state(io);
        let mut lang = ngp.hw.language as u8;
        lang.state(io);
        if io.loading() {
            ngp.model = Model::from_setting(i32::from(model));
            ngp.hw.language = if lang == 0 { Language::Japanese } else { Language::English };
        }
    });
    io.section(*b"MEM ", 1, |io, _| {
        io.blob(&mut ngp.hw.ram);
    });
    io.section(*b"KGE ", 1, |io, _| ngp.hw.kge.state(io));
    io.section(*b"AUDI", 2, |io, ver| {
        if ver < 2 {
            io.fail("unsupported AUDI savestate version");
            return;
        }
        ngp.hw.audio.state(io);
    });
    io.section(*b"TIMR", 2, |io, ver| {
        if ver < 2 {
            io.fail("unsupported TIMR savestate version");
            return;
        }
        ngp.hw.periph.state(io);
    });
    io.section(*b"CART", 1, |io, _| {
        let mut s0 = ngp.hw.cart.cs0.state as u8;
        let mut s1 = ngp.hw.cart.cs1.state as u8;
        s0.state(io);
        s1.state(io);
        let mut overlay = if io.loading() { Vec::new() } else { ngp.hw.cart.save_data().to_vec() };
        io.blob(&mut overlay);
        if io.loading() {
            ngp.hw.cart.load_save(&overlay);
            ngp.hw.cart.cs0.state = FlashState::from_u8(s0);
            ngp.hw.cart.cs1.state = FlashState::from_u8(s1);
        }
    });
}

/// Serialize the complete state of `ngp`.
pub fn save(ngp: &mut NeoGeoPocket) -> Vec<u8> {
    let mut io = StateIo::save();
    visit_console(ngp, &mut io);
    forge_state::pack(EMULATOR_ID, &ngp.rom_sha1, &io.into_bytes())
}

/// Restore `ngp` from a versioned `forge-state` blob without mutating `ngp` on error.
pub fn load(ngp: &mut NeoGeoPocket, bytes: &[u8]) -> Result<(), String> {
    let payload = forge_state::unpack(bytes, EMULATOR_ID, &ngp.rom_sha1)?;
    forge_state::check(payload)?;
    let mut candidate = ngp.clone();
    let mut io = StateIo::load(payload.to_vec());
    visit_console(&mut candidate, &mut io);
    if let Some(err) = io.failed() {
        return Err(err.to_owned());
    }
    if candidate.hw.ram.len() != 0x3000 {
        return Err("invalid main RAM size in savestate".into());
    }
    if candidate.hw.kge.vram.len() != 0x4000 {
        return Err("invalid KGE VRAM size in savestate".into());
    }
    if candidate.hw.kge.framebuffer.len() != SCREEN_WIDTH * SCREEN_HEIGHT {
        return Err("invalid framebuffer size in savestate".into());
    }
    if candidate.hw.audio.ram.len() != 0x1000 {
        return Err("invalid Z80 RAM size in savestate".into());
    }
    *ngp = candidate;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timers::Input;

    fn sample_rom() -> Vec<u8> {
        let mut rom = vec![0xFFu8; 512 * 1024];
        rom[0..28].copy_from_slice(b"COPYRIGHT BY SNK CORPORATION");
        rom[0x1C..0x20].copy_from_slice(&0x0020_0040u32.to_le_bytes());
        rom[0x23] = 0x10;
        let code: &[u8] = &[
            0xD8, 0x61, // INC 1, WA
            0xF1, 0x00, 0x40, 0x41, // LD ($4000), A
            0x68, 0xF8, // JR T, -8
        ];
        rom[0x40..0x40 + code.len()].copy_from_slice(code);
        rom
    }

    #[test]
    fn savestate_round_trip_continues_identically() {
        let rom = sample_rom();
        let mut a = NeoGeoPocket::load(&rom).unwrap();
        for _ in 0..5 {
            a.run_frame(Input::NONE);
        }
        let saved = a.save_state();

        let mut b = NeoGeoPocket::load(&rom).unwrap();
        b.load_state(&saved).unwrap();

        for _ in 0..5 {
            a.run_frame(Input::NONE);
            b.run_frame(Input::NONE);
        }
        assert_eq!(a.cpu, b.cpu);
        assert_eq!(a.hw.ram, b.hw.ram);
        assert_eq!(a.hw.kge.framebuffer, b.hw.kge.framebuffer);
    }

    #[test]
    fn corrupt_savestate_is_rejected_without_mutating_console() {
        let rom = sample_rom();
        let mut ngp = NeoGeoPocket::load(&rom).unwrap();
        ngp.run_frame(Input::NONE);
        let before = ngp.cpu.clone();
        let mut bad = ngp.save_state();
        bad[10] ^= 0xFF;
        assert!(ngp.load_state(&bad).is_err());
        assert_eq!(ngp.cpu, before);
    }

    #[test]
    fn savestate_layout_contains_expected_sections() {
        let rom = sample_rom();
        let mut ngp = NeoGeoPocket::load(&rom).unwrap();
        let blob = ngp.save_state();
        let payload = forge_state::unpack(&blob, EMULATOR_ID, &ngp.rom_sha1).unwrap();
        forge_state::check(payload).unwrap();
        for tag in [b"CPU ", b"MEM ", b"KGE ", b"AUDI", b"TIMR", b"CART"] {
            assert!(
                payload.windows(4).any(|w| w == tag),
                "missing section {:?}",
                std::str::from_utf8(tag)
            );
        }
    }
}
