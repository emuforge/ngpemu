//! Built-in SNK Neo Geo Pocket / Neo Geo Pocket Color BIOS replacement.
//!
//! No original SNK BIOS ROM bytes or disassemblies are used anywhere in
//! `ngpemu`. Instead, `Bios` synthesizes a 64 KiB ROM image mapped at
//! `$FF0000..=$FFFFFF` containing:
//!
//! - The 24-entry system call vector table at `$FFFE00..=$FFFE5F` (`VECT_*`),
//!   pointing to HLE trap stubs at `$FFF000 + index * 4` (with `RET` fallback).
//! - The TLCS-900/H hardware interrupt vector table at `$FFFF00..=$FFFF80`,
//!   pointing to BIOS ISR trampolines at `$FFF100..=$FFF17F` that dispatch
//!   through the game's RAM user vector table (`$006FB8..=$006FFC`).
//! - An original 8×8 monochrome ASCII bitmap font for `VECT_SYSFONTSET`.
//!
//! All BIOS calling conventions rest on public Neo Geo Pocket homebrew
//! documentation and observed cartridge behavior.

use crate::cart::Cartridge;
use crate::cpu::{ADDR_MASK, Tlcs900h};
use crate::kge::Kge;
use crate::timers::{IrqSource, Peripherals};

/// Base address of HLE BIOS system-call trap stubs (`24 × 4` bytes).
pub const HLE_SYSCALL_BASE: u32 = 0x00FF_F000;
/// Base address of BIOS hardware-interrupt trampoline stubs (`16 × 4` bytes).
pub const HLE_IRQ_STUB_BASE: u32 = 0x00FF_F100;
/// Address of a plain `RETI` instruction inside BIOS ROM.
pub const BIOS_RETI_ADDR: u32 = 0x00FF_F200;

/// System language setting stored at `$006F87`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    /// Japanese (`$006F87 = 0`).
    Japanese = 0,
    /// English (`$006F87 = 1`).
    #[default]
    English = 1,
}

impl Language {
    /// Convert from a setting choice index (`0` = English, `1` = Japanese).
    pub const fn from_setting(idx: i32) -> Self {
        match idx {
            1 => Self::Japanese,
            _ => Self::English,
        }
    }
}

/// Built-in 64 KiB BIOS ROM image (or optional developer-loaded BIOS image
/// behind the `firmware` feature of `ngpemu-dev` only).
#[derive(Clone, Debug)]
pub struct Bios {
    /// 64 KiB ROM bytes mapped at `$FF0000..=$FFFFFF`.
    pub rom: Vec<u8>,
    /// True when using our built-in HLE replacement (always true in standard builds).
    pub hle: bool,
    /// Diagnostic count of HLE BIOS vector calls invoked during a run (`0..=27`).
    pub call_counts: [u32; 28],
}

impl Default for Bios {
    fn default() -> Self {
        Self::new_hle()
    }
}

impl Bios {
    /// Build the 64 KiB built-in HLE BIOS ROM image.
    pub fn new_hle() -> Self {
        let mut rom = vec![0xFFu8; 0x10000];

        // Fill HLE syscall stubs ($FFF000..$FFF070, 28 entries) with `RET` (0x0E) as safe fallback.
        for i in 0..28u32 {
            let stub_addr = HLE_SYSCALL_BASE + i * 4;
            let off = (stub_addr & 0xFFFF) as usize;
            rom[off] = 0x0E; // RET
            // Populate system vector table at $FFFE00 + i * 4.
            let vec_off = 0xFE00 + (i as usize) * 4;
            rom[vec_off..vec_off + 4].copy_from_slice(&stub_addr.to_le_bytes());
        }

        // Fill hardware ISR trampoline stubs ($FFF100..$FFF140) with `RETI` (0x07) fallback.
        for i in 0..16u32 {
            let off = ((HLE_IRQ_STUB_BASE + i * 4) & 0xFFFF) as usize;
            rom[off] = 0x07; // RETI
        }
        rom[(BIOS_RETI_ADDR & 0xFFFF) as usize] = 0x07; // RETI

        // Populate TLCS-900/H fixed hardware vectors at $FFFF00..=$FFFF84.
        // SWI 0 (reset) -> BIOS_RETI_ADDR; SWI 1 -> HLE_SYSCALL_BASE;
        // SWI 3..6 -> trampolines 0..3 -> RAM $6FB8..$6FC4
        // INT4 (VBlank, $FFFF2C) -> trampoline 5 -> RAM $6FCC
        // INT5 (Sound, $FFFF30) -> trampoline 6 -> RAM $6FD0
        // INTT0..3 ($FFFF40..$FFFF4C) -> trampolines 7..10 -> RAM $6FD4..$6FE0
        // INTRX0/INTTX0 ($FFFF60/$FFFF64) -> trampolines 11..12 -> RAM $6FE8/$6FE4
        // INTTC0..3 ($FFFF74..$FFFF80) -> trampolines 13..16 -> RAM $6FF0..$6FFC
        let write_vec = |buf: &mut [u8], addr: u32, target: u32| {
            let off = (addr & 0xFFFF) as usize;
            buf[off..off + 4].copy_from_slice(&target.to_le_bytes());
        };
        for off in (0xFF00u32..=0xFF84).step_by(4) {
            write_vec(&mut rom, 0x00FF_0000 | off, BIOS_RETI_ADDR);
        }
        write_vec(&mut rom, 0x00FF_FF0C, HLE_IRQ_STUB_BASE); // SWI 3 -> $6FB8
        write_vec(&mut rom, 0x00FF_FF10, HLE_IRQ_STUB_BASE + 4); // SWI 4 -> $6FBC
        write_vec(&mut rom, 0x00FF_FF14, HLE_IRQ_STUB_BASE + 8); // SWI 5 -> $6FC0
        write_vec(&mut rom, 0x00FF_FF18, HLE_IRQ_STUB_BASE + 12); // SWI 6 -> $6FC4
        write_vec(&mut rom, 0x00FF_FF2C, HLE_IRQ_STUB_BASE + 16); // INT4 VBlank -> $6FCC
        write_vec(&mut rom, 0x00FF_FF30, HLE_IRQ_STUB_BASE + 20); // INT5 Sound -> $6FD0
        write_vec(&mut rom, 0x00FF_FF40, HLE_IRQ_STUB_BASE + 24); // INTT0 -> $6FD4
        write_vec(&mut rom, 0x00FF_FF44, HLE_IRQ_STUB_BASE + 28); // INTT1 -> $6FD8
        write_vec(&mut rom, 0x00FF_FF48, HLE_IRQ_STUB_BASE + 32); // INTT2 -> $6FDC
        write_vec(&mut rom, 0x00FF_FF4C, HLE_IRQ_STUB_BASE + 36); // INTT3 -> $6FE0
        write_vec(&mut rom, 0x00FF_FF60, HLE_IRQ_STUB_BASE + 40); // INTRX0 -> $6FE8
        write_vec(&mut rom, 0x00FF_FF64, HLE_IRQ_STUB_BASE + 44); // INTTX0 -> $6FE4
        write_vec(&mut rom, 0x00FF_FF74, HLE_IRQ_STUB_BASE + 48); // INTTC0 -> $6FF0
        write_vec(&mut rom, 0x00FF_FF78, HLE_IRQ_STUB_BASE + 52); // INTTC1 -> $6FF4
        write_vec(&mut rom, 0x00FF_FF7C, HLE_IRQ_STUB_BASE + 56); // INTTC2 -> $6FF8
        write_vec(&mut rom, 0x00FF_FF80, HLE_IRQ_STUB_BASE + 60); // INTTC3 -> $6FFC

        Self { rom, hle: true, call_counts: [0; 28] }
    }

    /// Construct from an external 64 KiB BIOS image (used only by developer
    /// firmware boundary tooling, never by the app or lab).
    pub fn from_external(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 0x10000 {
            return None;
        }
        Some(Self { rom: bytes.to_vec(), hle: false, call_counts: [0; 28] })
    }

    /// Read a byte from `$FF0000..=$FFFFFF`.
    #[inline]
    pub fn read8(&self, offset: u32) -> u8 {
        self.rom[(offset & 0xFFFF) as usize]
    }

    /// Initialize system work RAM (`$006F80..=$006FFF`), default user vectors,
    /// KGE mode, and CPU entry registers for direct cartridge boot.
    pub fn init_handoff(
        &self,
        cpu: &mut Tlcs900h,
        ram: &mut [u8],
        kge: &mut Kge,
        periph: &mut Peripherals,
        cart: &Cartridge,
        language: Language,
    ) {
        let is_color_hw = kge.is_color_hw;
        // Set CPU stack pointer at top of user RAM ($006C00), IFF=0, RFP=0,
        // and jump to cartridge entry point ($20001C).
        *cpu = Tlcs900h::new();
        cpu.set_xsp(0x0000_6C00);
        cpu.set_iff(0);
        let entry =
            if cart.header.entry_point >= 0x0020_0000 && cart.header.entry_point < 0x00A0_0000 {
                cart.header.entry_point
            } else {
                0x0020_0028
            };
        cpu.pc = entry;
        // Real BIOS handoff jumps to the cartridge entry via index register
        // rather than leaving XIX at $00000000 (the SFR I/O page). Retail
        // titles such as Puyo Pop clear tilemap words via (XIX+) before
        // initializing XIX, which clobbers TRUN/INTE if XIX is left at 0.
        cpu.write_r32_ext(0xF0, entry);

        // Populate Flash chip descriptors in BIOS work RAM ($006C58..=$006C5B):
        //   $6C58 / $6C59: CS0 / CS1 capacity code (0=none, 1=4Mbit, 2=8Mbit, 3=16Mbit)
        //   $6C5A / $6C5B: CS0 / CS1 manufacturer type (0=none, 1=Toshiba)
        // Retail games using the SNK Flash library (e.g. Sonic Pocket Adventure,
        // Big Bang Pro Wrestling) check these bytes before issuing JEDEC commands.
        let chip_code = |len: usize| -> u8 {
            match len {
                0 => 0,
                1..=524_288 => 1,
                524_289..=1_048_576 => 2,
                _ => 3,
            }
        };
        let cs0_code = chip_code(cart.cs0.len());
        let cs1_code = chip_code(cart.cs1.len());
        ram[0x2C58] = cs0_code;
        ram[0x2C59] = cs1_code;
        ram[0x2C5A] = u8::from(cs0_code != 0);
        ram[0x2C5B] = u8::from(cs1_code != 0);

        // Populate system work area in RAM ($006F80..=$006FFF -> ram[0x2F80..0x3000]).
        let sys = 0x2F80usize;
        // $6F80..$6F81: Battery voltage (0x03FF = full)
        ram[sys] = 0xFF;
        ram[sys + 1] = 0x03;
        // $6F82: Controller shadow
        ram[sys + 2] = 0x00;
        // $6F84: User boot (0 = normal)
        ram[sys + 4] = 0x00;
        // $6F85: User shutdown / answer
        ram[sys + 5] = 0x00;
        // $6F87: System language (0 = Japanese, 1 = English)
        ram[sys + 7] = language as u8;
        // $6F91: OS version (0x00 = mono NGP, 0x10 = NGPC)
        ram[sys + 0x11] = if is_color_hw { 0x10 } else { 0x00 };
        // $6F95: Machine color flag (0x00 = mono NGP, 0x10 = NGPC)
        ram[sys + 0x15] = if is_color_hw { 0x10 } else { 0x00 };

        // Initialize all 18 user interrupt vectors ($6FB8..=$6FFC) to safe BIOS RETI stub.
        for slot in 0..18usize {
            let off = 0x2FB8 + slot * 4;
            ram[off..off + 4].copy_from_slice(&BIOS_RETI_ADDR.to_le_bytes());
        }

        // Configure KGE mode: color cartridges on NGPC boot in K2GE color mode;
        // monochrome cartridges boot in K1GE compatibility mode ($87E2 = 0x80).
        kge.is_color_hw = is_color_hw;
        kge.reset_registers();
        if is_color_hw && !cart.header.is_color {
            kge.write8(0x07E2, 0x80);
        }

        // Load our built-in 8×8 system font into tile RAM ($A000..$AFFF) at boot
        // just as the real BIOS leaves it populated in character RAM.
        upload_sysfont(kge, 0x03, 0x00);

        // Enable VBlank interrupt (`INT4`) at level 4 in peripheral controller.
        periph.set_irq_level(IrqSource::VBlank, 4);
    }

    /// Map a BIOS hardware-interrupt trampoline stub address (`$FFF100..$FFF13F`)
    /// to its corresponding user RAM vector address (`$006FB8..$006FFC`), plus
    /// whether this trampoline is VBlank (`$006FCC`).
    pub fn irq_trampoline_target(pc: u32) -> Option<(u32, bool)> {
        if !(HLE_IRQ_STUB_BASE..HLE_IRQ_STUB_BASE + 64).contains(&pc) || (pc & 3) != 0 {
            return None;
        }
        let idx = (pc - HLE_IRQ_STUB_BASE) >> 2;
        let (ram_vec, is_vblank) = match idx {
            0 => (0x0000_6FB8, false),  // SWI 3
            1 => (0x0000_6FBC, false),  // SWI 4
            2 => (0x0000_6FC0, false),  // SWI 5
            3 => (0x0000_6FC4, false),  // SWI 6
            4 => (0x0000_6FCC, true),   // INT4 VBlank
            5 => (0x0000_6FD0, false),  // INT5 Sound
            6 => (0x0000_6FD4, false),  // INTT0
            7 => (0x0000_6FD8, false),  // INTT1
            8 => (0x0000_6FDC, false),  // INTT2
            9 => (0x0000_6FE0, false),  // INTT3
            10 => (0x0000_6FE8, false), // INTRX0
            11 => (0x0000_6FE4, false), // INTTX0
            12 => (0x0000_6FF0, false), // INTTC0
            13 => (0x0000_6FF4, false), // INTTC1
            14 => (0x0000_6FF8, false), // INTTC2
            15 => (0x0000_6FFC, false), // INTTC3
            _ => return None,
        };
        Some((ram_vec, is_vblank))
    }

    /// Execute HLE BIOS system call `vec_idx` (`0..=23`) using Bank 3 parameter
    /// registers (`RA3`/`RB3`/`RC3`/`RD3`/`RE3`/`RBC3`/`XDE3`/`XHL3`).
    pub fn exec_syscall(
        &mut self,
        vec_idx: usize,
        cpu: &mut Tlcs900h,
        ram: &mut [u8],
        kge: &mut Kge,
        periph: &mut Peripherals,
        cart: &mut Cartridge,
    ) {
        if vec_idx < self.call_counts.len() {
            self.call_counts[vec_idx] = self.call_counts[vec_idx].saturating_add(1);
        }

        // Bank 3 register codes:
        // 0x30 = RA3, 0x31 = RW3, 0x34 = RC3, 0x35 = RB3, 0x38 = RE3, 0x39 = RD3,
        // 0x3C = RL3, 0x3D = RH3; 16-bit: 0x34 = RBC3; 32-bit: 0x38 = XDE3, 0x3C = XHL3.
        let ra3 = cpu.read_r8_ext(0x30);
        let rb3 = cpu.read_r8_ext(0x35);
        let rc3 = cpu.read_r8_ext(0x34);
        let rbc3 = cpu.read_r16_ext(0x34);
        let xde3 = cpu.read_r32_ext(0x38) & ADDR_MASK;
        let xhl3 = cpu.read_r32_ext(0x3C) & ADDR_MASK;

        match vec_idx {
            // 0x00 ($FFFE00): VECT_SHUTDOWN — put CPU into halt state
            0x00 => {
                cpu.halted = true;
            }
            // 0x01 ($FFFE04): VECT_CLOCKGEARSET — RB3 bits 2..0 select clock divider ($0080)
            0x01 => {
                periph.write_sfr(0x80, rb3 & 0x07);
            }
            // 0x02 ($FFFE08): VECT_RTCGET — write 7 packed BCD bytes to (XHL3)
            0x02 => {
                let bytes = [
                    periph.rtc.read_reg(0x91),
                    periph.rtc.read_reg(0x92),
                    periph.rtc.read_reg(0x93),
                    periph.rtc.read_reg(0x94),
                    periph.rtc.read_reg(0x95),
                    periph.rtc.read_reg(0x96),
                    periph.rtc.read_reg(0x97),
                ];
                for (i, b) in bytes.into_iter().enumerate() {
                    write_ram_checked(ram, xhl3.wrapping_add(i as u32), b);
                }
            }
            // 0x03 ($FFFE0C): reserved / RTC set
            0x03 => {}
            // 0x04 ($FFFE10): VECT_INTLVSET — RB3 = level (0..=6), RC3 = interrupt source index
            0x04 => {
                let level = rb3 & 0x07;
                if let Some(src) = irq_from_bios_code(rc3) {
                    periph.set_irq_level(src, level);
                }
            }
            // 0x05 ($FFFE14): VECT_SYSFONTSET — upload 8×8 1bpp font into KGE tile RAM ($A000)
            // RA3 bits 1..0 = foreground 2bpp color, bits 5..4 = background 2bpp color
            0x05 => {
                let fg = ra3 & 0x03;
                let bg = (ra3 >> 4) & 0x03;
                upload_sysfont(kge, fg, bg);
            }
            // 0x06 ($FFFE18): VECT_FLASHWRITE — write RBC3 * 256 bytes from (XHL3) to chip RA3 at XDE3
            0x06 => {
                let len = usize::from(rbc3) * 256;
                let mut tmp = vec![0u8; len];
                for (i, dst) in tmp.iter_mut().enumerate() {
                    let src_addr = xhl3.wrapping_add(i as u32) & ADDR_MASK;
                    *dst = read_sys_byte(ram, kge, cart, src_addr);
                }
                let chip = ra3 & 0x01;
                let offset = (xde3 & 0x001F_FFFF) as usize;
                cart.bios_flash_write(chip, offset, &tmp);
                cpu.write_r8_ext(0x30, 0x00); // RA3 = 0 (success)
            }
            // 0x07 ($FFFE1C): VECT_FLASHALLERS — erase entire Flash chip RA3
            0x07 => {
                cart.bios_flash_erase_all(ra3 & 0x01);
                cpu.write_r8_ext(0x30, 0x00);
            }
            // 0x08 ($FFFE20): VECT_FLASHERS — erase block RB3 on Flash chip RA3
            0x08 => {
                let ok = cart.bios_flash_erase_block(ra3 & 0x01, usize::from(rb3));
                cpu.write_r8_ext(0x30, if ok { 0x00 } else { 0xFF });
            }
            // 0x09..=0x0B ($FFFE24..$FFFE2C): VECT_ALARMSET / VECT_ALARMDOWNSET / VECT_FLASHPROTECT
            0x09..=0x0B => {
                cpu.write_r8_ext(0x30, 0x00);
            }
            // 0x0E ($FFFE38): VECT_GEMODESET — bit 7 of RA3 selects K1GE mono (1) vs K2GE color (0)
            0x0E => {
                if kge.is_color_hw {
                    kge.write8(0x07E2, ra3 & 0x80);
                }
            }
            // 0x10..=0x1A ($FFFE40..$FFFE68): VECT_COM* serial link calls (no link partner)
            0x10 | 0x13 | 0x17 | 0x18 => {
                // COMINIT / COMCREATEDATA / COMSENDSTATUS / COMRECIVESTATUS -> OK / 0 bytes
                cpu.write_r8_ext(0x30, 0x00);
            }
            0x11 | 0x12 | 0x15 | 0x16 => {
                // COMSENDSTART / COMRECIVESTART / COMONRTS / COMOFFRTS -> void
            }
            0x14 => {
                // VECT_COMGETDATA -> RA3 = 0x01 (COM_BUF_EMPTY)
                cpu.write_r8_ext(0x30, 0x01);
            }
            0x19 => {
                // VECT_COMCREATEBUFDATA -> RA3 = 0x00 (OK), RB3 = 0 bytes remaining
                cpu.write_r8_ext(0x30, 0x00);
                cpu.write_r8_ext(0x35, 0x00);
            }
            0x1A => {
                // VECT_COMGETBUFDATA -> RA3 = 0x01 (COM_BUF_EMPTY)
                cpu.write_r8_ext(0x30, 0x01);
            }
            _ => {}
        }
    }
}

fn irq_from_bios_code(code: u8) -> Option<IrqSource> {
    match code {
        // 0x00 is INT0 (RTC/Power at $0070 low nibble); VBlank (INT4) is kept at level 4 by BIOS.
        0x01 => Some(IrqSource::Sound),
        0x02 => Some(IrqSource::Timer0),
        0x03 => Some(IrqSource::Timer1),
        0x04 => Some(IrqSource::Timer2),
        0x05 => Some(IrqSource::Timer3),
        0x06 => Some(IrqSource::SerialTx0),
        0x07 => Some(IrqSource::SerialRx0),
        0x08 => Some(IrqSource::Dma0),
        0x09 => Some(IrqSource::Dma1),
        0x0A => Some(IrqSource::Dma2),
        0x0B => Some(IrqSource::Dma3),
        _ => None,
    }
}

fn write_ram_checked(ram: &mut [u8], addr: u32, val: u8) {
    let a = addr & ADDR_MASK;
    if (0x0000_4000..=0x0000_6FFF).contains(&a) {
        ram[(a - 0x4000) as usize] = val;
    }
}

fn read_sys_byte(ram: &[u8], kge: &Kge, cart: &Cartridge, addr: u32) -> u8 {
    match addr {
        0x0000_4000..=0x0000_6FFF => ram[(addr - 0x4000) as usize],
        0x0000_8000..=0x0000_BFFF => kge.read8((addr - 0x8000) as usize),
        0x0020_0000..=0x003F_FFFF => cart.read_cs0(addr - 0x0020_0000),
        0x0080_0000..=0x009F_FFFF => cart.read_cs1(addr - 0x0080_0000),
        _ => 0xFF,
    }
}

/// Upload our clean original 8×8 ASCII bitmap font (`0x20..=0x7F`, 96 glyphs)
/// into KGE character RAM (`$A000..$AFFF`, starting at tile index `0x20`)
/// using 2-bit foreground (`fg`) and background (`bg`) pixel values.
pub fn upload_sysfont(kge: &mut Kge, fg: u8, bg: u8) {
    let fg = u16::from(fg & 0x03);
    let bg = u16::from(bg & 0x03);
    for (idx, glyph) in ASCII_FONT_8X8.iter().enumerate() {
        let tile = 0x20 + idx;
        let base = 0x2000 + tile * 16;
        for (row_i, &bits) in glyph.iter().enumerate() {
            let mut word = 0u16;
            for col in 0..8usize {
                let on = (bits & (0x80 >> col)) != 0;
                let px = if on { fg } else { bg };
                word |= px << (14 - col * 2);
            }
            let off = base + row_i * 2;
            kge.vram[off] = word as u8;
            kge.vram[off + 1] = (word >> 8) as u8;
        }
    }
}

/// Original clean 8×8 1bpp bitmap font for printable ASCII `0x20..=0x7F`.
/// Drawn from scratch for `ngpemu` (not derived from any SNK ROM).
const ASCII_FONT_8X8: [[u8; 8]; 96] = [
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // ' '
    [0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x18, 0x00], // '!'
    [0x6C, 0x6C, 0x24, 0x00, 0x00, 0x00, 0x00, 0x00], // '"'
    [0x24, 0x7E, 0x24, 0x24, 0x7E, 0x24, 0x00, 0x00], // '#'
    [0x18, 0x3E, 0x58, 0x3C, 0x1A, 0x7C, 0x18, 0x00], // '$'
    [0x62, 0x64, 0x08, 0x10, 0x26, 0x46, 0x00, 0x00], // '%'
    [0x30, 0x48, 0x30, 0x5A, 0x44, 0x3A, 0x00, 0x00], // '&'
    [0x18, 0x18, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00], // '''
    [0x0C, 0x18, 0x30, 0x30, 0x30, 0x18, 0x0C, 0x00], // '('
    [0x30, 0x18, 0x0C, 0x0C, 0x0C, 0x18, 0x30, 0x00], // ')'
    [0x00, 0x24, 0x18, 0x7E, 0x18, 0x24, 0x00, 0x00], // '*'
    [0x00, 0x18, 0x18, 0x7E, 0x18, 0x18, 0x00, 0x00], // '+'
    [0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x30, 0x00], // ','
    [0x00, 0x00, 0x00, 0x7E, 0x00, 0x00, 0x00, 0x00], // '-'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00], // '.'
    [0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x00, 0x00], // '/'
    [0x3C, 0x66, 0x6E, 0x76, 0x66, 0x66, 0x3C, 0x00], // '0'
    [0x18, 0x38, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x00], // '1'
    [0x3C, 0x66, 0x06, 0x1C, 0x30, 0x60, 0x7E, 0x00], // '2'
    [0x3C, 0x66, 0x06, 0x1C, 0x06, 0x66, 0x3C, 0x00], // '3'
    [0x0C, 0x1C, 0x3C, 0x6C, 0x7E, 0x0C, 0x0C, 0x00], // '4'
    [0x7E, 0x60, 0x7C, 0x06, 0x06, 0x66, 0x3C, 0x00], // '5'
    [0x3C, 0x60, 0x7C, 0x66, 0x66, 0x66, 0x3C, 0x00], // '6'
    [0x7E, 0x06, 0x0C, 0x18, 0x30, 0x30, 0x30, 0x00], // '7'
    [0x3C, 0x66, 0x66, 0x3C, 0x66, 0x66, 0x3C, 0x00], // '8'
    [0x3C, 0x66, 0x66, 0x3E, 0x06, 0x0C, 0x38, 0x00], // '9'
    [0x00, 0x18, 0x18, 0x00, 0x18, 0x18, 0x00, 0x00], // ':'
    [0x00, 0x18, 0x18, 0x00, 0x18, 0x18, 0x30, 0x00], // ';'
    [0x0C, 0x18, 0x30, 0x60, 0x30, 0x18, 0x0C, 0x00], // '<'
    [0x00, 0x00, 0x7E, 0x00, 0x7E, 0x00, 0x00, 0x00], // '='
    [0x30, 0x18, 0x0C, 0x06, 0x0C, 0x18, 0x30, 0x00], // '>'
    [0x3C, 0x66, 0x06, 0x1C, 0x18, 0x00, 0x18, 0x00], // '?'
    [0x3C, 0x66, 0x6E, 0x6A, 0x6E, 0x60, 0x3C, 0x00], // '@'
    [0x18, 0x3C, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x00], // 'A'
    [0x7C, 0x66, 0x66, 0x7C, 0x66, 0x66, 0x7C, 0x00], // 'B'
    [0x3C, 0x66, 0x60, 0x60, 0x60, 0x66, 0x3C, 0x00], // 'C'
    [0x78, 0x6C, 0x66, 0x66, 0x66, 0x6C, 0x78, 0x00], // 'D'
    [0x7E, 0x60, 0x60, 0x78, 0x60, 0x60, 0x7E, 0x00], // 'E'
    [0x7E, 0x60, 0x60, 0x78, 0x60, 0x60, 0x60, 0x00], // 'F'
    [0x3C, 0x66, 0x60, 0x6E, 0x66, 0x66, 0x3E, 0x00], // 'G'
    [0x66, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x66, 0x00], // 'H'
    [0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00], // 'I'
    [0x1E, 0x0C, 0x0C, 0x0C, 0x6C, 0x6C, 0x38, 0x00], // 'J'
    [0x66, 0x6C, 0x78, 0x70, 0x78, 0x6C, 0x66, 0x00], // 'K'
    [0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x7E, 0x00], // 'L'
    [0x63, 0x77, 0x7F, 0x6B, 0x63, 0x63, 0x63, 0x00], // 'M'
    [0x66, 0x76, 0x7E, 0x7E, 0x6E, 0x66, 0x66, 0x00], // 'N'
    [0x3C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x00], // 'O'
    [0x7C, 0x66, 0x66, 0x7C, 0x60, 0x60, 0x60, 0x00], // 'P'
    [0x3C, 0x66, 0x66, 0x66, 0x6A, 0x6C, 0x36, 0x00], // 'Q'
    [0x7C, 0x66, 0x66, 0x7C, 0x6C, 0x66, 0x66, 0x00], // 'R'
    [0x3C, 0x66, 0x60, 0x3C, 0x06, 0x66, 0x3C, 0x00], // 'S'
    [0x7E, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00], // 'T'
    [0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x00], // 'U'
    [0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x18, 0x00], // 'V'
    [0x63, 0x63, 0x63, 0x6B, 0x7F, 0x77, 0x63, 0x00], // 'W'
    [0x66, 0x66, 0x3C, 0x18, 0x3C, 0x66, 0x66, 0x00], // 'X'
    [0x66, 0x66, 0x66, 0x3C, 0x18, 0x18, 0x18, 0x00], // 'Y'
    [0x7E, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x7E, 0x00], // 'Z'
    [0x3C, 0x30, 0x30, 0x30, 0x30, 0x30, 0x3C, 0x00], // '['
    [0x40, 0x20, 0x10, 0x08, 0x04, 0x02, 0x00, 0x00], // '\'
    [0x3C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x3C, 0x00], // ']'
    [0x18, 0x3C, 0x66, 0x00, 0x00, 0x00, 0x00, 0x00], // '^'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x7E, 0x00], // '_'
    [0x30, 0x18, 0x0C, 0x00, 0x00, 0x00, 0x00, 0x00], // '`'
    [0x00, 0x00, 0x3C, 0x06, 0x3E, 0x66, 0x3E, 0x00], // 'a'
    [0x60, 0x60, 0x7C, 0x66, 0x66, 0x66, 0x7C, 0x00], // 'b'
    [0x00, 0x00, 0x3C, 0x66, 0x60, 0x66, 0x3C, 0x00], // 'c'
    [0x06, 0x06, 0x3E, 0x66, 0x66, 0x66, 0x3E, 0x00], // 'd'
    [0x00, 0x00, 0x3C, 0x66, 0x7E, 0x60, 0x3C, 0x00], // 'e'
    [0x1C, 0x30, 0x7C, 0x30, 0x30, 0x30, 0x30, 0x00], // 'f'
    [0x00, 0x00, 0x3E, 0x66, 0x66, 0x3E, 0x06, 0x3C], // 'g'
    [0x60, 0x60, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x00], // 'h'
    [0x18, 0x00, 0x38, 0x18, 0x18, 0x18, 0x3C, 0x00], // 'i'
    [0x0C, 0x00, 0x1C, 0x0C, 0x0C, 0x6C, 0x38, 0x00], // 'j'
    [0x60, 0x60, 0x66, 0x6C, 0x78, 0x6C, 0x66, 0x00], // 'k'
    [0x38, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00], // 'l'
    [0x00, 0x00, 0x6C, 0x7E, 0x6A, 0x6A, 0x6A, 0x00], // 'm'
    [0x00, 0x00, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x00], // 'n'
    [0x00, 0x00, 0x3C, 0x66, 0x66, 0x66, 0x3C, 0x00], // 'o'
    [0x00, 0x00, 0x7C, 0x66, 0x66, 0x7C, 0x60, 0x60], // 'p'
    [0x00, 0x00, 0x3E, 0x66, 0x66, 0x3E, 0x06, 0x06], // 'q'
    [0x00, 0x00, 0x5C, 0x66, 0x60, 0x60, 0x60, 0x00], // 'r'
    [0x00, 0x00, 0x3E, 0x60, 0x3C, 0x06, 0x7C, 0x00], // 's'
    [0x30, 0x30, 0x7C, 0x30, 0x30, 0x34, 0x18, 0x00], // 't'
    [0x00, 0x00, 0x66, 0x66, 0x66, 0x66, 0x3E, 0x00], // 'u'
    [0x00, 0x00, 0x66, 0x66, 0x66, 0x3C, 0x18, 0x00], // 'v'
    [0x00, 0x00, 0x63, 0x6B, 0x6B, 0x7F, 0x36, 0x00], // 'w'
    [0x00, 0x00, 0x66, 0x3C, 0x18, 0x3C, 0x66, 0x00], // 'x'
    [0x00, 0x00, 0x66, 0x66, 0x66, 0x3E, 0x06, 0x3C], // 'y'
    [0x00, 0x00, 0x7E, 0x0C, 0x18, 0x30, 0x7E, 0x00], // 'z'
    [0x0E, 0x18, 0x18, 0x70, 0x18, 0x18, 0x0E, 0x00], // '{'
    [0x18, 0x18, 0x18, 0x00, 0x18, 0x18, 0x18, 0x00], // '|'
    [0x70, 0x18, 0x18, 0x0E, 0x18, 0x18, 0x70, 0x00], // '}'
    [0x32, 0x4C, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // '~'
    [0x7E, 0x7E, 0x7E, 0x7E, 0x7E, 0x7E, 0x7E, 0x00], // DEL block
];
