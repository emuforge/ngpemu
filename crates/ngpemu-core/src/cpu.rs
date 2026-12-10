//! Toshiba TLCS-900/H 16/32-bit CPU core (MAX mode, TMP95C061F variant).
//!
//! Implemented from the public Toshiba TLCS-900/H CPU Architecture Manual and
//! TMP95C061F data sheet. All arithmetic, addressing modes, register banks,
//! control-register transfers (`LDC`), micro-DMA register access, and software
//! / hardware interrupts are implemented with `#![forbid(unsafe_code)]`.

/// Status register flag bits (low byte `F` of `SR`).
pub mod flag {
    /// Sign flag (bit 7).
    pub const S: u8 = 0x80;
    /// Zero flag (bit 6).
    pub const Z: u8 = 0x40;
    /// Half-carry flag (bit 4).
    pub const H: u8 = 0x10;
    /// Overflow / Parity flag (bit 2).
    pub const V: u8 = 0x04;
    /// Subtract flag (bit 1).
    pub const N: u8 = 0x02;
    /// Carry flag (bit 0).
    pub const C: u8 = 0x01;
}

/// Mask for the 24-bit TLCS-900/H external address bus.
pub const ADDR_MASK: u32 = 0x00FF_FFFF;

/// Memory and control-register bus interface for the TLCS-900/H CPU.
pub trait Bus {
    /// Read a byte from the 24-bit address space.
    fn read8(&mut self, addr: u32) -> u8;

    /// Write a byte to the 24-bit address space.
    fn write8(&mut self, addr: u32, val: u8);

    /// Read a little-endian 16-bit word.
    fn read16(&mut self, addr: u32) -> u16 {
        let lo = u16::from(self.read8(addr));
        let hi = u16::from(self.read8(addr.wrapping_add(1) & ADDR_MASK));
        lo | (hi << 8)
    }

    /// Write a little-endian 16-bit word.
    fn write16(&mut self, addr: u32, val: u16) {
        self.write8(addr, val as u8);
        self.write8(addr.wrapping_add(1) & ADDR_MASK, (val >> 8) as u8);
    }

    /// Read a little-endian 32-bit long word.
    fn read32(&mut self, addr: u32) -> u32 {
        let lo = u32::from(self.read16(addr));
        let hi = u32::from(self.read16(addr.wrapping_add(2) & ADDR_MASK));
        lo | (hi << 16)
    }

    /// Write a little-endian 32-bit long word.
    fn write32(&mut self, addr: u32, val: u32) {
        self.write16(addr, val as u16);
        self.write16(addr.wrapping_add(2) & ADDR_MASK, (val >> 16) as u16);
    }

    /// Read a CPU control register (`LDC r, cr`), e.g. `DMAS0..3`, `DMAD0..3`,
    /// `DMAC0..3`, `DMAM0..3`, `INTNEST`.
    fn read_cr(&self, _cr: u8, _size: OpSize) -> u32 {
        0
    }

    /// Write a CPU control register (`LDC cr, r`).
    fn write_cr(&mut self, _cr: u8, _size: OpSize, _val: u32) {}

    /// Optional hook when `SWI #3` is executed. Returning `true` indicates the
    /// bus handled the software interrupt (used by the built-in HLE BIOS).
    fn on_swi(&mut self, _num: u8, _cpu: &mut Tlcs900h) -> bool {
        false
    }

    /// Optional hook before executing an instruction at `pc` inside the BIOS
    /// vector area (`$FF0000..=$FFFFFF`). Returning `Some(cycles)` indicates
    /// an HLE BIOS trap ran in place of fetching from ROM.
    fn on_bios_call(&mut self, _pc: u32, _cpu: &mut Tlcs900h) -> Option<u32> {
        None
    }
}

/// Operand width for TLCS-900/H instructions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpSize {
    /// 8-bit byte.
    Byte,
    /// 16-bit word.
    Word,
    /// 32-bit long word.
    Long,
}

impl OpSize {
    /// Width in bytes.
    #[inline]
    pub const fn bytes(self) -> u32 {
        match self {
            Self::Byte => 1,
            Self::Word => 2,
            Self::Long => 4,
        }
    }

    /// Width in bits.
    #[inline]
    pub const fn bits(self) -> u32 {
        self.bytes() * 8
    }

    /// Bitmask for values of this width.
    #[inline]
    pub const fn mask(self) -> u32 {
        match self {
            Self::Byte => 0x0000_00FF,
            Self::Word => 0x0000_FFFF,
            Self::Long => 0xFFFF_FFFF,
        }
    }

    /// Sign bit mask for values of this width.
    #[inline]
    pub const fn sign_bit(self) -> u32 {
        match self {
            Self::Byte => 0x0000_0080,
            Self::Word => 0x0000_8000,
            Self::Long => 0x8000_0000,
        }
    }
}

/// Toshiba TLCS-900/H CPU state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tlcs900h {
    /// Four register banks of `[XWA, XBC, XDE, XHL]`.
    pub banks: [[u32; 4]; 4],
    /// Dedicated registers `[XIX, XIY, XIZ, XSP]`.
    pub dedicated: [u32; 4],
    /// 24-bit Program Counter.
    pub pc: u32,
    /// 16-bit Status Register (`SYSM | IFF[2:0] | MAX | RFP[2:0] | F[7:0]`).
    pub sr: u16,
    /// Alternate flags register `F'` (swapped with `F` via `EX F, F'`).
    pub f_prime: u8,
    /// Interrupt nesting counter (`INTNEST`, control register `0x3C`).
    pub intnest: u16,
    /// True while halted via `HALT` waiting for an unmasked interrupt.
    pub halted: bool,
    /// Total executed TLCS-900/H clock cycles.
    pub cycles: u64,
    /// Last unhandled/reserved primary or secondary opcode `(pc, op1, op2)` for diagnostics.
    pub last_unhandled: Option<(u32, u8, u8)>,
}

impl Default for Tlcs900h {
    fn default() -> Self {
        Self::new()
    }
}

impl Tlcs900h {
    /// Construct a freshly reset TLCS-900/H in MAX + System mode, IFF=7 (all
    /// maskable interrupts disabled), RFP=0.
    pub fn new() -> Self {
        Self {
            banks: [[0; 4]; 4],
            dedicated: [0, 0, 0, 0x0000_6C00],
            pc: 0,
            // SYSM (bit 15) = 1, IFF (bits 14..12) = 7, MAX (bit 11) = 1, RFP (bits 10..8) = 0
            sr: 0xF800,
            f_prime: 0,
            intnest: 0,
            halted: false,
            cycles: 0,
            last_unhandled: None,
        }
    }

    /// Reset CPU registers and load `PC` from the reset vector at `$FFFF00`.
    pub fn reset<B: Bus>(&mut self, bus: &mut B) {
        *self = Self::new();
        self.pc = bus.read32(0x00FF_FF00) & ADDR_MASK;
    }

    /// Current active register bank pointer `RFP` (`0..=3`).
    #[inline]
    pub const fn rfp(&self) -> usize {
        ((self.sr >> 8) & 0x03) as usize
    }

    /// Set the active register bank pointer `RFP` (`0..=3`).
    #[inline]
    pub fn set_rfp(&mut self, bank: u8) {
        self.sr = (self.sr & !0x0700) | (u16::from(bank & 0x03) << 8);
    }

    /// Current interrupt mask level `IFF` (`0..=7`).
    #[inline]
    pub const fn iff(&self) -> u8 {
        ((self.sr >> 12) & 0x07) as u8
    }

    /// Set interrupt mask level `IFF` (`0..=7`).
    #[inline]
    pub fn set_iff(&mut self, level: u8) {
        self.sr = (self.sr & !0x7000) | (u16::from(level & 0x07) << 12);
    }

    /// Low byte `F` of `SR`.
    #[inline]
    pub const fn flags(&self) -> u8 {
        self.sr as u8
    }

    /// Write low byte `F` of `SR` (preserving unused bits 5 and 3 as 0).
    #[inline]
    pub fn set_flags(&mut self, f: u8) {
        self.sr = (self.sr & 0xFF00) | u16::from(f & 0xD7);
    }

    /// Write full 16-bit `SR` while keeping `SYSM=1` and `MAX=1` in MAX mode.
    #[inline]
    pub fn set_sr(&mut self, val: u16) {
        self.sr = (val & 0xF3D7) | 0x8800;
    }

    /// Read a flag bit from `F`.
    #[inline]
    pub const fn flag(&self, bit: u8) -> bool {
        (self.sr as u8) & bit != 0
    }

    /// Set or clear a single flag bit in `F`.
    #[inline]
    pub fn set_flag(&mut self, bit: u8, on: bool) {
        let mut f = self.flags();
        if on {
            f |= bit;
        } else {
            f &= !bit;
        }
        self.set_flags(f);
    }

    /// Read `XSP` (32-bit stack pointer).
    #[inline]
    pub const fn xsp(&self) -> u32 {
        self.dedicated[3]
    }

    /// Write `XSP`.
    #[inline]
    pub fn set_xsp(&mut self, val: u32) {
        self.dedicated[3] = val;
    }

    /// Evaluate a 4-bit TLCS-900/H condition code (`0..=15`).
    #[inline]
    pub const fn cond(&self, cc: u8) -> bool {
        let s = self.flag(flag::S);
        let z = self.flag(flag::Z);
        let v = self.flag(flag::V);
        let c = self.flag(flag::C);
        match cc & 0x0F {
            0x0 => false,          // F
            0x1 => s != v,         // LT
            0x2 => z || (s != v),  // LE
            0x3 => c || z,         // ULE
            0x4 => v,              // OV / PE
            0x5 => s,              // MI
            0x6 => z,              // Z / EQ
            0x7 => c,              // C / ULT
            0x8 => true,           // T
            0x9 => s == v,         // GE
            0xA => !z && (s == v), // GT
            0xB => !c && !z,       // UGT
            0xC => !v,             // NOV / PO
            0xD => !s,             // PL
            0xE => !z,             // NZ / NE
            0xF => !c,             // NC / UGE
            _ => unreachable!(),
        }
    }

    // -----------------------------------------------------------------------
    // Register file helpers (3-bit short & 8-bit extended register codes)
    // -----------------------------------------------------------------------

    /// Resolve an 8-bit extended register code `R` to a mutable reference to
    /// its containing 32-bit register and its sub-byte index (`0..=3`).
    #[inline]
    fn reg_slot_mut(&mut self, code: u8) -> (&mut u32, u8) {
        let reg = ((code >> 2) & 0x03) as usize;
        let sub = code & 0x03;
        match code & 0xF0 {
            0x00 => (&mut self.banks[0][reg], sub),
            0x10 => (&mut self.banks[1][reg], sub),
            0x20 => (&mut self.banks[2][reg], sub),
            0x30 => (&mut self.banks[3][reg], sub),
            0xD0 => {
                let b = (self.rfp().wrapping_sub(1)) & 0x03;
                (&mut self.banks[b][reg], sub)
            }
            0xE0 => {
                let b = self.rfp();
                (&mut self.banks[b][reg], sub)
            }
            0xF0 => (&mut self.dedicated[reg], sub),
            // Banks 4..7 on TLCS-900/L1 wrap into 4 banks on TLCS-900/H.
            _ => {
                let b = ((code >> 4) & 0x03) as usize;
                (&mut self.banks[b][reg], sub)
            }
        }
    }

    /// Resolve an 8-bit extended register code `R` (immutable).
    #[inline]
    fn reg_slot(&self, code: u8) -> (u32, u8) {
        let reg = ((code >> 2) & 0x03) as usize;
        let sub = code & 0x03;
        let val = match code & 0xF0 {
            0x00 => self.banks[0][reg],
            0x10 => self.banks[1][reg],
            0x20 => self.banks[2][reg],
            0x30 => self.banks[3][reg],
            0xD0 => self.banks[(self.rfp().wrapping_sub(1)) & 0x03][reg],
            0xE0 => self.banks[self.rfp()][reg],
            0xF0 => self.dedicated[reg],
            _ => self.banks[((code >> 4) & 0x03) as usize][reg],
        };
        (val, sub)
    }

    /// Map a 3-bit short 8-bit register code (`0=W, 1=A, 2=B, 3=C, 4=D, 5=E, 6=H, 7=L`)
    /// to its 8-bit extended register code in the current bank.
    #[inline]
    pub const fn short_r8_to_ext(r: u8) -> u8 {
        let r = r & 0x07;
        0xE0 | ((r & 0x06) << 1) | ((r & 0x01) ^ 0x01)
    }

    /// Map a 3-bit short 16-bit or 32-bit register code (`0..3=WA..HL`, `4..7=IX..SP`)
    /// to its 8-bit extended register code.
    #[inline]
    pub const fn short_r16_to_ext(r: u8) -> u8 {
        let r = r & 0x07;
        if r < 4 { 0xE0 | (r << 2) } else { 0xF0 | ((r & 0x03) << 2) }
    }

    /// Map the 3-bit destination register code (`op2 & 7`) in `MUL/MULS/DIV/DIVS RR, r/(mem)`
    /// (`0x40..=0x5F`) to its 8-bit extended register code.
    ///
    /// For byte operations, odd codes select the low 16-bit words (`1=WA, 3=BC, 5=DE, 7=HL`)
    /// and even codes select the high 16-bit words (`0=QWA, 2=QBC, 4=QDE, 6=QHL`) of the
    /// current bank. For word operations, `0..=7` selects the 32-bit registers `XWA..XSP`.
    #[inline]
    pub const fn short_mul_dst_to_ext(r: u8, size: OpSize) -> u8 {
        match size {
            OpSize::Byte => {
                let r = r & 0x07;
                0xE0 | ((r & 0x06) << 1) | (((r & 0x01) ^ 0x01) << 1)
            }
            OpSize::Word | OpSize::Long => Self::short_r16_to_ext(r),
        }
    }

    /// Read an 8-bit register via 8-bit extended code `R`.
    #[inline]
    pub fn read_r8_ext(&self, code: u8) -> u8 {
        let (val, sub) = self.reg_slot(code);
        (val >> (u32::from(sub) * 8)) as u8
    }

    /// Write an 8-bit register via 8-bit extended code `R`.
    #[inline]
    pub fn write_r8_ext(&mut self, code: u8, v: u8) {
        let (slot, sub) = self.reg_slot_mut(code);
        let shift = u32::from(sub) * 8;
        *slot = (*slot & !(0xFFu32 << shift)) | (u32::from(v) << shift);
    }

    /// Read a 16-bit register via 8-bit extended code `R`.
    #[inline]
    pub fn read_r16_ext(&self, code: u8) -> u16 {
        let (val, sub) = self.reg_slot(code);
        if sub & 0x02 != 0 { (val >> 16) as u16 } else { val as u16 }
    }

    /// Write a 16-bit register via 8-bit extended code `R`.
    #[inline]
    pub fn write_r16_ext(&mut self, code: u8, v: u16) {
        let (slot, sub) = self.reg_slot_mut(code);
        if sub & 0x02 != 0 {
            *slot = (*slot & 0x0000_FFFF) | (u32::from(v) << 16);
        } else {
            *slot = (*slot & 0xFFFF_0000) | u32::from(v);
        }
    }

    /// Read a 32-bit register via 8-bit extended code `R`.
    #[inline]
    pub fn read_r32_ext(&self, code: u8) -> u32 {
        let (val, _) = self.reg_slot(code);
        val
    }

    /// Write a 32-bit register via 8-bit extended code `R`.
    #[inline]
    pub fn write_r32_ext(&mut self, code: u8, v: u32) {
        let (slot, _) = self.reg_slot_mut(code);
        *slot = v;
    }

    /// Read a register of width `size` via 8-bit extended code `R`.
    #[inline]
    pub fn read_reg_ext(&self, code: u8, size: OpSize) -> u32 {
        match size {
            OpSize::Byte => u32::from(self.read_r8_ext(code)),
            OpSize::Word => u32::from(self.read_r16_ext(code)),
            OpSize::Long => self.read_r32_ext(code),
        }
    }

    /// Write a register of width `size` via 8-bit extended code `R`.
    #[inline]
    pub fn write_reg_ext(&mut self, code: u8, size: OpSize, val: u32) {
        match size {
            OpSize::Byte => self.write_r8_ext(code, val as u8),
            OpSize::Word => self.write_r16_ext(code, val as u16),
            OpSize::Long => self.write_r32_ext(code, val),
        }
    }

    /// Read a short 3-bit register (`0..=7`) of width `size`.
    #[inline(always)]
    pub fn read_reg_short(&self, r: u8, size: OpSize) -> u32 {
        let r = (r & 7) as usize;
        match size {
            OpSize::Byte => {
                let shift = ((r & 1) ^ 1) << 3;
                (self.banks[self.rfp()][r >> 1] >> shift) & 0xFF
            }
            OpSize::Word => {
                let v = if r < 4 { self.banks[self.rfp()][r] } else { self.dedicated[r - 4] };
                v & 0xFFFF
            }
            OpSize::Long => {
                if r < 4 {
                    self.banks[self.rfp()][r]
                } else {
                    self.dedicated[r - 4]
                }
            }
        }
    }

    /// Write a short 3-bit register (`0..=7`) of width `size`.
    #[inline(always)]
    pub fn write_reg_short(&mut self, r: u8, size: OpSize, val: u32) {
        let r = (r & 7) as usize;
        let bank = self.rfp();
        match size {
            OpSize::Byte => {
                let shift = ((r & 1) ^ 1) << 3;
                let slot = &mut self.banks[bank][r >> 1];
                *slot = (*slot & !(0xFF << shift)) | ((val & 0xFF) << shift);
            }
            OpSize::Word => {
                let slot =
                    if r < 4 { &mut self.banks[bank][r] } else { &mut self.dedicated[r - 4] };
                *slot = (*slot & 0xFFFF_0000) | (val & 0xFFFF);
            }
            OpSize::Long => {
                if r < 4 {
                    self.banks[bank][r] = val;
                } else {
                    self.dedicated[r - 4] = val;
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Bus fetch / stack helpers
    // -----------------------------------------------------------------------

    #[inline(always)]
    fn fetch8<B: Bus>(&mut self, bus: &mut B) -> u8 {
        let v = bus.read8(self.pc);
        self.pc = self.pc.wrapping_add(1) & ADDR_MASK;
        v
    }

    #[inline(always)]
    fn fetch16<B: Bus>(&mut self, bus: &mut B) -> u16 {
        let v = bus.read16(self.pc);
        self.pc = self.pc.wrapping_add(2) & ADDR_MASK;
        v
    }

    #[inline(always)]
    fn fetch24<B: Bus>(&mut self, bus: &mut B) -> u32 {
        let lo = u32::from(bus.read16(self.pc));
        let hi = u32::from(bus.read8(self.pc.wrapping_add(2)));
        self.pc = self.pc.wrapping_add(3) & ADDR_MASK;
        lo | (hi << 16)
    }

    #[inline(always)]
    fn fetch32<B: Bus>(&mut self, bus: &mut B) -> u32 {
        let v = bus.read32(self.pc);
        self.pc = self.pc.wrapping_add(4) & ADDR_MASK;
        v
    }

    #[inline]
    fn fetch_sized<B: Bus>(&mut self, bus: &mut B, size: OpSize) -> u32 {
        match size {
            OpSize::Byte => u32::from(self.fetch8(bus)),
            OpSize::Word => u32::from(self.fetch16(bus)),
            OpSize::Long => self.fetch32(bus),
        }
    }

    #[inline]
    fn read_mem<B: Bus>(&self, bus: &mut B, addr: u32, size: OpSize) -> u32 {
        let addr = addr & ADDR_MASK;
        match size {
            OpSize::Byte => u32::from(bus.read8(addr)),
            OpSize::Word => u32::from(bus.read16(addr)),
            OpSize::Long => bus.read32(addr),
        }
    }

    #[inline]
    fn write_mem<B: Bus>(&self, bus: &mut B, addr: u32, size: OpSize, val: u32) {
        let addr = addr & ADDR_MASK;
        match size {
            OpSize::Byte => bus.write8(addr, val as u8),
            OpSize::Word => bus.write16(addr, val as u16),
            OpSize::Long => bus.write32(addr, val),
        }
    }

    /// Push a byte onto the system stack (`XSP -= 1`).
    #[inline]
    pub fn push8<B: Bus>(&mut self, bus: &mut B, val: u8) {
        let sp = self.xsp().wrapping_sub(1);
        self.set_xsp(sp);
        bus.write8(sp & ADDR_MASK, val);
    }

    /// Push a 16-bit word onto the system stack (`XSP -= 2`).
    #[inline]
    pub fn push16<B: Bus>(&mut self, bus: &mut B, val: u16) {
        let sp = self.xsp().wrapping_sub(2);
        self.set_xsp(sp);
        bus.write16(sp & ADDR_MASK, val);
    }

    /// Push a 32-bit long word onto the system stack (`XSP -= 4`).
    #[inline]
    pub fn push32<B: Bus>(&mut self, bus: &mut B, val: u32) {
        let sp = self.xsp().wrapping_sub(4);
        self.set_xsp(sp);
        bus.write32(sp & ADDR_MASK, val);
    }

    /// Pop a byte from the system stack (`XSP += 1`).
    #[inline]
    pub fn pop8<B: Bus>(&mut self, bus: &mut B) -> u8 {
        let sp = self.xsp();
        let val = bus.read8(sp & ADDR_MASK);
        self.set_xsp(sp.wrapping_add(1));
        val
    }

    /// Pop a 16-bit word from the system stack (`XSP += 2`).
    #[inline]
    pub fn pop16<B: Bus>(&mut self, bus: &mut B) -> u16 {
        let sp = self.xsp();
        let val = bus.read16(sp & ADDR_MASK);
        self.set_xsp(sp.wrapping_add(2));
        val
    }

    /// Pop a 32-bit long word from the system stack (`XSP += 4`).
    #[inline]
    pub fn pop32<B: Bus>(&mut self, bus: &mut B) -> u32 {
        let sp = self.xsp();
        let val = bus.read32(sp & ADDR_MASK);
        self.set_xsp(sp.wrapping_add(4));
        val
    }

    /// Accept a hardware interrupt with priority `level` (`1..=7`; `7` is NMI)
    /// and vector address `vector_addr` (e.g. `$FFFF20`). Returns cycles spent
    /// (`18`) if accepted, or `0` if masked by `IFF`.
    pub fn accept_interrupt<B: Bus>(&mut self, bus: &mut B, level: u8, vector_addr: u32) -> u32 {
        let is_nmi = level >= 7;
        if !is_nmi && level < self.iff() {
            return 0;
        }
        // Wake from HALT even if IFF == level (on TLCS-900/H, level >= IFF accepts).
        // Note: IFF=7 masks levels 1..6; IFF=0..6 allows level >= IFF (except level 0 = disabled).
        if level == 0 {
            return 0;
        }
        self.halted = false;
        let ret_pc = self.pc;
        let old_sr = self.sr;
        self.push32(bus, ret_pc);
        self.push16(bus, old_sr);
        let new_iff = if is_nmi { 7 } else { level.min(6) + 1 };
        self.set_iff(new_iff);
        self.intnest = self.intnest.wrapping_add(1);
        self.pc = bus.read32(vector_addr & ADDR_MASK) & ADDR_MASK;
        self.cycles = self.cycles.wrapping_add(18);
        18
    }

    // -----------------------------------------------------------------------
    // ALU helpers
    // -----------------------------------------------------------------------

    #[inline]
    fn alu_add(&mut self, a: u32, b: u32, carry_in: u32, size: OpSize) -> u32 {
        let mask = size.mask();
        let sign = size.sign_bit();
        let ua = a & mask;
        let ub = b & mask;
        let sum = u64::from(ua) + u64::from(ub) + u64::from(carry_in);
        let res = (sum as u32) & mask;
        let mut f = 0u8;
        if res & sign != 0 {
            f |= flag::S;
        }
        if res == 0 {
            f |= flag::Z;
        }
        // Half-carry: carry out of bit 3 (byte) or bit 11 (word/long per Toshiba manual).
        let h_bit = match size {
            OpSize::Byte => 0x10u32,
            OpSize::Word | OpSize::Long => 0x1000u32,
        };
        if (ua ^ ub ^ res) & h_bit != 0 {
            f |= flag::H;
        }
        if ((ua ^ res) & (ub ^ res) & sign) != 0 {
            f |= flag::V;
        }
        if sum > u64::from(mask) {
            f |= flag::C;
        }
        self.set_flags(f);
        res
    }

    #[inline]
    fn alu_sub(&mut self, a: u32, b: u32, borrow_in: u32, size: OpSize) -> u32 {
        let mask = size.mask();
        let sign = size.sign_bit();
        let ua = a & mask;
        let ub = b & mask;
        let diff = (ua as i64) - (ub as i64) - (borrow_in as i64);
        let res = (diff as u32) & mask;
        let mut f = flag::N;
        if res & sign != 0 {
            f |= flag::S;
        }
        if res == 0 {
            f |= flag::Z;
        }
        let h_bit = match size {
            OpSize::Byte => 0x10u32,
            OpSize::Word | OpSize::Long => 0x1000u32,
        };
        if (ua ^ ub ^ res) & h_bit != 0 {
            f |= flag::H;
        }
        if ((ua ^ ub) & (ua ^ res) & sign) != 0 {
            f |= flag::V;
        }
        if diff < 0 {
            f |= flag::C;
        }
        self.set_flags(f);
        res
    }

    #[inline]
    fn alu_inc(&mut self, a: u32, n: u32, size: OpSize) -> u32 {
        let mask = size.mask();
        let res = a.wrapping_add(n) & mask;
        if size == OpSize::Long {
            // 32-bit INC does not modify flags on TLCS-900/H.
            return res;
        }
        let sign = size.sign_bit();
        let ua = a & mask;
        let ub = n & mask;
        let mut f = self.flags() & flag::C;
        if res & sign != 0 {
            f |= flag::S;
        }
        if res == 0 {
            f |= flag::Z;
        }
        let h_bit = if size == OpSize::Byte { 0x10 } else { 0x1000 };
        if (ua ^ ub ^ res) & h_bit != 0 {
            f |= flag::H;
        }
        if ((ua ^ res) & (ub ^ res) & sign) != 0 {
            f |= flag::V;
        }
        self.set_flags(f);
        res
    }

    #[inline]
    fn alu_dec(&mut self, a: u32, n: u32, size: OpSize) -> u32 {
        let mask = size.mask();
        let res = a.wrapping_sub(n) & mask;
        if size == OpSize::Long {
            // 32-bit DEC does not modify flags on TLCS-900/H.
            return res;
        }
        let sign = size.sign_bit();
        let ua = a & mask;
        let ub = n & mask;
        let mut f = (self.flags() & flag::C) | flag::N;
        if res & sign != 0 {
            f |= flag::S;
        }
        if res == 0 {
            f |= flag::Z;
        }
        let h_bit = if size == OpSize::Byte { 0x10 } else { 0x1000 };
        if (ua ^ ub ^ res) & h_bit != 0 {
            f |= flag::H;
        }
        if ((ua ^ ub) & (ua ^ res) & sign) != 0 {
            f |= flag::V;
        }
        self.set_flags(f);
        res
    }

    #[inline]
    fn alu_logic(&mut self, res: u32, size: OpSize, set_h: bool) -> u32 {
        let res = res & size.mask();
        let mut f = if set_h { flag::H } else { 0 };
        if res & size.sign_bit() != 0 {
            f |= flag::S;
        }
        if res == 0 {
            f |= flag::Z;
        }
        if size != OpSize::Long && (res.count_ones() & 1) == 0 {
            f |= flag::V;
        }
        self.set_flags(f);
        res
    }

    #[inline]
    fn alu_shift(&mut self, op: u8, val: u32, count: u32, size: OpSize) -> u32 {
        let bits = size.bits();
        let mask = size.mask();
        let sign = size.sign_bit();
        let mut v = val & mask;
        let mut c = self.flag(flag::C);
        let n = if count == 0 { 16 } else { count };
        for _ in 0..n {
            match op & 7 {
                // RLC
                0 => {
                    c = (v & sign) != 0;
                    v = ((v << 1) | u32::from(c)) & mask;
                }
                // RRC
                1 => {
                    c = (v & 1) != 0;
                    v = (v >> 1) | if c { sign } else { 0 };
                }
                // RL
                2 => {
                    let old_c = c;
                    c = (v & sign) != 0;
                    v = ((v << 1) | u32::from(old_c)) & mask;
                }
                // RR
                3 => {
                    let old_c = c;
                    c = (v & 1) != 0;
                    v = (v >> 1) | if old_c { sign } else { 0 };
                }
                // SLA
                4 => {
                    c = (v & sign) != 0;
                    v = (v << 1) & mask;
                }
                // SRA
                5 => {
                    let msb = v & sign;
                    c = (v & 1) != 0;
                    v = (v >> 1) | msb;
                }
                // SLL
                6 => {
                    c = (v & sign) != 0;
                    v = (v << 1) & mask;
                }
                // SRL
                7 => {
                    c = (v & 1) != 0;
                    v >>= 1;
                }
                _ => unreachable!(),
            }
        }
        let mut f = if c { flag::C } else { 0 };
        if v & sign != 0 {
            f |= flag::S;
        }
        if v == 0 {
            f |= flag::Z;
        }
        if bits <= 16 && (v.count_ones() & 1) == 0 {
            f |= flag::V;
        }
        self.set_flags(f);
        v
    }

    fn exec_mul(&mut self, dst_ext: u8, src: u32, size: OpSize, signed: bool) {
        match size {
            OpSize::Byte => {
                let lhs = u32::from(self.read_r16_ext(dst_ext) & 0xFF);
                let res = if signed {
                    ((lhs as u8 as i8 as i16).wrapping_mul(src as u8 as i8 as i16)) as u16
                } else {
                    (lhs as u16).wrapping_mul(src as u8 as u16)
                };
                self.write_r16_ext(dst_ext, res);
            }
            OpSize::Word => {
                let lhs = self.read_r32_ext(dst_ext) & 0xFFFF;
                let res = if signed {
                    ((lhs as u16 as i16 as i32).wrapping_mul(src as u16 as i16 as i32)) as u32
                } else {
                    lhs.wrapping_mul(src & 0xFFFF)
                };
                self.write_r32_ext(dst_ext, res);
            }
            OpSize::Long => {}
        }
    }

    fn exec_div(&mut self, dst_ext: u8, src: u32, size: OpSize, signed: bool) {
        match size {
            OpSize::Byte => {
                let dividend = self.read_r16_ext(dst_ext);
                let divisor = src as u8;
                if divisor == 0 {
                    self.set_flag(flag::V, true);
                    return;
                }
                if signed {
                    let num = dividend as i16 as i32;
                    let den = divisor as i8 as i32;
                    let q = num / den;
                    let r = num % den;
                    if !(-128..=127).contains(&q) {
                        self.set_flag(flag::V, true);
                    } else {
                        self.set_flag(flag::V, false);
                        let packed = ((r as u8 as u16) << 8) | (q as u8 as u16);
                        self.write_r16_ext(dst_ext, packed);
                    }
                } else {
                    let q = dividend / u16::from(divisor);
                    let r = dividend % u16::from(divisor);
                    if q > 0xFF {
                        self.set_flag(flag::V, true);
                    } else {
                        self.set_flag(flag::V, false);
                        let packed = ((r & 0xFF) << 8) | (q & 0xFF);
                        self.write_r16_ext(dst_ext, packed);
                    }
                }
            }
            OpSize::Word => {
                let dividend = self.read_r32_ext(dst_ext);
                let divisor = src as u16;
                if divisor == 0 {
                    self.set_flag(flag::V, true);
                    return;
                }
                if signed {
                    let num = dividend as i32 as i64;
                    let den = divisor as i16 as i64;
                    let q = num / den;
                    let r = num % den;
                    if !(-32768..=32767).contains(&q) {
                        self.set_flag(flag::V, true);
                    } else {
                        self.set_flag(flag::V, false);
                        let packed = ((r as u16 as u32) << 16) | (q as u16 as u32);
                        self.write_r32_ext(dst_ext, packed);
                    }
                } else {
                    let q = dividend / u32::from(divisor);
                    let r = dividend % u32::from(divisor);
                    if q > 0xFFFF {
                        self.set_flag(flag::V, true);
                    } else {
                        self.set_flag(flag::V, false);
                        let packed = ((r & 0xFFFF) << 16) | (q & 0xFFFF);
                        self.write_r32_ext(dst_ext, packed);
                    }
                }
            }
            OpSize::Long => {}
        }
    }

    fn exec_daa(&mut self, val: u8) -> u8 {
        let mut a = val;
        let old_c = self.flag(flag::C);
        let old_h = self.flag(flag::H);
        let old_n = self.flag(flag::N);
        let mut adj = 0u8;
        let mut new_c = old_c;
        if old_h || (a & 0x0F) > 9 {
            adj |= 0x06;
        }
        if old_c || a > 0x99 {
            adj |= 0x60;
            new_c = true;
        }
        let new_h;
        if old_n {
            new_h = old_h && (a & 0x0F) < 6;
            a = a.wrapping_sub(adj);
        } else {
            new_h = (a & 0x0F) > 9;
            a = a.wrapping_add(adj);
        }
        let mut f = if old_n { flag::N } else { 0 };
        if a & 0x80 != 0 {
            f |= flag::S;
        }
        if a == 0 {
            f |= flag::Z;
        }
        if new_h {
            f |= flag::H;
        }
        if (a.count_ones() & 1) == 0 {
            f |= flag::V;
        }
        if new_c {
            f |= flag::C;
        }
        self.set_flags(f);
        a
    }

    // -----------------------------------------------------------------------
    // Extended effective-address decoding
    // -----------------------------------------------------------------------

    /// Decode an extended memory addressing mode (`mode = op1 & 0x07` for
    /// `0xC0..=0xC5`, `0xD0..=0xD5`, `0xE0..=0xE5`, `0xF0..=0xF5`).
    fn decode_ext_addr<B: Bus>(&mut self, bus: &mut B, mode: u8) -> (u32, u32) {
        match mode & 0x07 {
            // (#8)
            0 => (u32::from(self.fetch8(bus)), 2),
            // (#16)
            1 => (u32::from(self.fetch16(bus)), 3),
            // (#24)
            2 => (self.fetch24(bus), 4),
            // Register indirect sub-modes
            3 => {
                let m = self.fetch8(bus);
                match m & 0x03 {
                    // (R32)
                    0 => (self.read_r32_ext(m & 0xFC) & ADDR_MASK, 3),
                    // (R32 + d16)
                    1 => {
                        let d16 = self.fetch16(bus) as i16 as i32 as u32;
                        (self.read_r32_ext(m & 0xFC).wrapping_add(d16) & ADDR_MASK, 5)
                    }
                    // (R32 + R8) or (R32 + R16)
                    3 => {
                        let base_code = self.fetch8(bus);
                        let idx_code = self.fetch8(bus);
                        let base = self.read_r32_ext(base_code);
                        let offset = if m == 0x03 {
                            self.read_r8_ext(idx_code) as i8 as i32 as u32
                        } else {
                            self.read_r16_ext(idx_code) as i16 as i32 as u32
                        };
                        (base.wrapping_add(offset) & ADDR_MASK, 5)
                    }
                    _ => (0, 3),
                }
            }
            // (-R32) pre-decrement
            4 => {
                let m = self.fetch8(bus);
                let step = 1u32 << (m & 0x03).min(2);
                let code = m & 0xFC;
                let addr = self.read_r32_ext(code).wrapping_sub(step);
                self.write_r32_ext(code, addr);
                (addr & ADDR_MASK, 4)
            }
            // (R32+) post-increment
            5 => {
                let m = self.fetch8(bus);
                let step = 1u32 << (m & 0x03).min(2);
                let code = m & 0xFC;
                let addr = self.read_r32_ext(code);
                self.write_r32_ext(code, addr.wrapping_add(step));
                (addr & ADDR_MASK, 4)
            }
            _ => (0, 2),
        }
    }

    // -----------------------------------------------------------------------
    // Single-instruction execution
    // -----------------------------------------------------------------------

    /// Execute one TLCS-900/H instruction and return the elapsed clock cycles.
    pub fn step<B: Bus>(&mut self, bus: &mut B) -> u32 {
        if self.halted {
            self.cycles = self.cycles.wrapping_add(4);
            return 4;
        }

        if self.pc >= 0x00FF_0000
            && let Some(c) = bus.on_bios_call(self.pc, self)
        {
            self.cycles = self.cycles.wrapping_add(u64::from(c));
            return c;
        }

        let op = self.fetch8(bus);
        let cycles = match op {
            // NOP / NORMAL / MAX
            0x00 | 0x01 | 0x04 => 2,
            // PUSH SR
            0x02 => {
                let sr = self.sr;
                self.push16(bus, sr);
                4
            }
            // POP SR
            0x03 => {
                let sr = self.pop16(bus);
                self.set_sr(sr);
                6
            }
            // HALT
            0x05 => {
                self.halted = true;
                4
            }
            // EI #3 (DI when #3 == 7)
            0x06 => {
                let imm = self.fetch8(bus);
                self.set_iff(imm & 0x07);
                4
            }
            // RETI
            0x07 => {
                let sr = self.pop16(bus);
                let pc = self.pop32(bus) & ADDR_MASK;
                self.set_sr(sr);
                self.pc = pc;
                self.intnest = self.intnest.saturating_sub(1);
                12
            }
            // LD (#8), #8
            0x08 => {
                let addr = u32::from(self.fetch8(bus));
                let val = self.fetch8(bus);
                bus.write8(addr, val);
                5
            }
            // PUSH #8
            0x09 => {
                let val = self.fetch8(bus);
                self.push8(bus, val);
                4
            }
            // LDW (#8), #16
            0x0A => {
                let addr = u32::from(self.fetch8(bus));
                let val = self.fetch16(bus);
                bus.write16(addr, val);
                6
            }
            // PUSHW #16
            0x0B => {
                let val = self.fetch16(bus);
                self.push16(bus, val);
                5
            }
            // INCF
            0x0C => {
                let rfp = (self.rfp() as u8).wrapping_add(1) & 0x03;
                self.set_rfp(rfp);
                2
            }
            // DECF
            0x0D => {
                let rfp = (self.rfp() as u8).wrapping_sub(1) & 0x03;
                self.set_rfp(rfp);
                2
            }
            // RET
            0x0E => {
                self.pc = self.pop32(bus) & ADDR_MASK;
                9
            }
            // RETD d16
            0x0F => {
                let d16 = self.fetch16(bus) as i16 as i32 as u32;
                self.pc = self.pop32(bus) & ADDR_MASK;
                let sp = self.xsp().wrapping_add(d16);
                self.set_xsp(sp);
                11
            }
            // RCF
            0x10 => {
                let f = self.flags() & !(flag::C | flag::N | flag::H);
                self.set_flags(f);
                2
            }
            // SCF
            0x11 => {
                let f = (self.flags() & !(flag::N | flag::H)) | flag::C;
                self.set_flags(f);
                2
            }
            // CCF
            0x12 => {
                let old_c = self.flag(flag::C);
                let mut f = self.flags() & !(flag::C | flag::N | flag::H);
                if old_c {
                    f |= flag::H;
                } else {
                    f |= flag::C;
                }
                self.set_flags(f);
                2
            }
            // ZCF
            0x13 => {
                let z = self.flag(flag::Z);
                let mut f = self.flags() & !(flag::C | flag::N | flag::H);
                if !z {
                    f |= flag::C;
                }
                self.set_flags(f);
                2
            }
            // PUSH A
            0x14 => {
                let a = self.read_reg_short(1, OpSize::Byte) as u8;
                self.push8(bus, a);
                4
            }
            // POP A
            0x15 => {
                let a = self.pop8(bus);
                self.write_reg_short(1, OpSize::Byte, u32::from(a));
                4
            }
            // EX F, F'
            0x16 => {
                let cur = self.flags();
                let alt = self.f_prime;
                self.set_flags(alt);
                self.f_prime = cur;
                2
            }
            // LDF #3
            0x17 => {
                let imm = self.fetch8(bus);
                self.set_rfp(imm & 0x03);
                3
            }
            // PUSH F
            0x18 => {
                let f = self.flags();
                self.push8(bus, f);
                4
            }
            // POP F
            0x19 => {
                let f = self.pop8(bus);
                self.set_flags(f);
                4
            }
            // JP #16
            0x1A => {
                self.pc = u32::from(self.fetch16(bus));
                6
            }
            // JP #24
            0x1B => {
                self.pc = self.fetch24(bus);
                7
            }
            // CALL #16
            0x1C => {
                let target = u32::from(self.fetch16(bus));
                let ret = self.pc;
                self.push32(bus, ret);
                self.pc = target;
                10
            }
            // CALL #24
            0x1D => {
                let target = self.fetch24(bus);
                let ret = self.pc;
                self.push32(bus, ret);
                self.pc = target;
                11
            }
            // CALR d16
            0x1E => {
                let d16 = self.fetch16(bus) as i16 as i32 as u32;
                let ret = self.pc;
                self.push32(bus, ret);
                self.pc = ret.wrapping_add(d16) & ADDR_MASK;
                11
            }
            // LD r8, #8
            0x20..=0x27 => {
                let imm = self.fetch8(bus);
                self.write_reg_short(op & 7, OpSize::Byte, u32::from(imm));
                3
            }
            // PUSH r16
            0x28..=0x2F => {
                let v = self.read_reg_short(op & 7, OpSize::Word) as u16;
                self.push16(bus, v);
                4
            }
            // LD r16, #16
            0x30..=0x37 => {
                let imm = self.fetch16(bus);
                self.write_reg_short(op & 7, OpSize::Word, u32::from(imm));
                4
            }
            // PUSH r32
            0x38..=0x3F => {
                let v = self.read_reg_short(op & 7, OpSize::Long);
                self.push32(bus, v);
                6
            }
            // LD r32, #32
            0x40..=0x47 => {
                let imm = self.fetch32(bus);
                self.write_reg_short(op & 7, OpSize::Long, imm);
                6
            }
            // POP r16
            0x48..=0x4F => {
                let v = self.pop16(bus);
                self.write_reg_short(op & 7, OpSize::Word, u32::from(v));
                5
            }
            // POP r32
            0x58..=0x5F => {
                let v = self.pop32(bus);
                self.write_reg_short(op & 7, OpSize::Long, v);
                7
            }
            // JR cc, d8
            0x60..=0x6F => {
                let d8 = self.fetch8(bus) as i8 as i32 as u32;
                if self.cond(op & 0x0F) {
                    self.pc = self.pc.wrapping_add(d8) & ADDR_MASK;
                    6
                } else {
                    3
                }
            }
            // JRL cc, d16
            0x70..=0x7F => {
                let d16 = self.fetch16(bus) as i16 as i32 as u32;
                if self.cond(op & 0x0F) {
                    self.pc = self.pc.wrapping_add(d16) & ADDR_MASK;
                    7
                } else {
                    4
                }
            }
            // src8 (r32) / (r32 + d8)
            0x80..=0x87 => {
                let r = op & 7;
                let ea = self.read_reg_short(r, OpSize::Long) & ADDR_MASK;
                self.exec_src(bus, ea, OpSize::Byte, Some(r)) + 2
            }
            0x88..=0x8F => {
                let r = op & 7;
                let d8 = self.fetch8(bus) as i8 as i32 as u32;
                let ea = self.read_reg_short(r, OpSize::Long).wrapping_add(d8) & ADDR_MASK;
                self.exec_src(bus, ea, OpSize::Byte, None) + 3
            }
            // src16 (r32) / (r32 + d8)
            0x90..=0x97 => {
                let r = op & 7;
                let ea = self.read_reg_short(r, OpSize::Long) & ADDR_MASK;
                self.exec_src(bus, ea, OpSize::Word, Some(r)) + 2
            }
            0x98..=0x9F => {
                let r = op & 7;
                let d8 = self.fetch8(bus) as i8 as i32 as u32;
                let ea = self.read_reg_short(r, OpSize::Long).wrapping_add(d8) & ADDR_MASK;
                self.exec_src(bus, ea, OpSize::Word, None) + 3
            }
            // src32 (r32) / (r32 + d8)
            0xA0..=0xA7 => {
                let r = op & 7;
                let ea = self.read_reg_short(r, OpSize::Long) & ADDR_MASK;
                self.exec_src(bus, ea, OpSize::Long, Some(r)) + 2
            }
            0xA8..=0xAF => {
                let r = op & 7;
                let d8 = self.fetch8(bus) as i8 as i32 as u32;
                let ea = self.read_reg_short(r, OpSize::Long).wrapping_add(d8) & ADDR_MASK;
                self.exec_src(bus, ea, OpSize::Long, None) + 3
            }
            // dst (r32) / (r32 + d8)
            0xB0..=0xB7 => {
                let r = op & 7;
                let ea = self.read_reg_short(r, OpSize::Long) & ADDR_MASK;
                self.exec_dst(bus, ea, op == 0xB0) + 2
            }
            0xB8..=0xBF => {
                let r = op & 7;
                let d8 = self.fetch8(bus) as i8 as i32 as u32;
                let ea = self.read_reg_short(r, OpSize::Long).wrapping_add(d8) & ADDR_MASK;
                self.exec_dst(bus, ea, false) + 3
            }
            // src8 extended addressing
            0xC0..=0xC5 => {
                let (ea, extra) = self.decode_ext_addr(bus, op);
                self.exec_src(bus, ea, OpSize::Byte, None) + extra
            }
            // reg8 extended / short
            0xC7 => {
                let ext = self.fetch8(bus);
                self.exec_reg(bus, ext, OpSize::Byte) + 2
            }
            0xC8..=0xCF => {
                let r = op & 7;
                self.exec_reg(bus, Self::short_r8_to_ext(r), OpSize::Byte) + 1
            }
            // src16 extended addressing
            0xD0..=0xD5 => {
                let (ea, extra) = self.decode_ext_addr(bus, op);
                self.exec_src(bus, ea, OpSize::Word, None) + extra
            }
            // reg16 extended / short
            0xD7 => {
                let ext = self.fetch8(bus);
                self.exec_reg(bus, ext, OpSize::Word) + 2
            }
            0xD8..=0xDF => {
                let r = op & 7;
                self.exec_reg(bus, Self::short_r16_to_ext(r), OpSize::Word) + 1
            }
            // src32 extended addressing
            0xE0..=0xE5 => {
                let (ea, extra) = self.decode_ext_addr(bus, op);
                self.exec_src(bus, ea, OpSize::Long, None) + extra
            }
            // reg32 extended / short
            0xE7 => {
                let ext = self.fetch8(bus);
                self.exec_reg(bus, ext, OpSize::Long) + 2
            }
            0xE8..=0xEF => {
                let r = op & 7;
                self.exec_reg(bus, Self::short_r16_to_ext(r), OpSize::Long) + 1
            }
            // dst extended addressing
            0xF0..=0xF5 => {
                let (ea, extra) = self.decode_ext_addr(bus, op);
                self.exec_dst(bus, ea, false) + extra
            }
            // LDX (#8), #8 (6-byte format: F7 00 addr 00 val 00)
            0xF7 => {
                let _z0 = self.fetch8(bus);
                let addr = u32::from(self.fetch8(bus));
                let _z1 = self.fetch8(bus);
                let val = self.fetch8(bus);
                let _z2 = self.fetch8(bus);
                bus.write8(addr, val);
                6
            }
            // SWI #3
            0xF8..=0xFF => {
                let num = op & 7;
                if bus.on_swi(num, self) {
                    16
                } else {
                    let ret = self.pc;
                    let sr = self.sr;
                    self.push32(bus, ret);
                    self.push16(bus, sr);
                    let vec = 0x00FF_FF00 + u32::from(num) * 4;
                    self.pc = bus.read32(vec) & ADDR_MASK;
                    16
                }
            }
            // Reserved opcodes act as NOPs.
            _ => {
                self.last_unhandled = Some((self.pc.wrapping_sub(1) & ADDR_MASK, op, 0));
                2
            }
        };

        self.cycles = self.cycles.wrapping_add(u64::from(cycles));
        cycles
    }

    // -----------------------------------------------------------------------
    // Secondary opcode dispatch: reg (`C7..CF`, `D7..DF`, `E7..EF`)
    // -----------------------------------------------------------------------

    /// Execute a `reg`-prefixed secondary opcode.
    ///
    /// `ext` is the register code of width `size`. For `MUL/MULS/DIV/DIVS rr, #imm`
    /// (`0x08..=0x0B`), the enclosing double-width destination register is
    /// `ext & 0xFE` (16-bit pair for byte ops, e.g. `0xC9` = `A` -> `WA`) or
    /// `ext & 0xFC` (32-bit register for word ops, e.g. `0xD8` = `WA` -> `XWA`).
    fn exec_reg<B: Bus>(&mut self, bus: &mut B, ext: u8, size: OpSize) -> u32 {
        let wide_ext = if size == OpSize::Byte { ext & 0xFE } else { ext & 0xFC };
        let op2 = self.fetch8(bus);
        match op2 {
            // LD r, #imm
            0x03 => {
                let imm = self.fetch_sized(bus, size);
                self.write_reg_ext(ext, size, imm);
                3 + size.bytes()
            }
            // PUSH r
            0x04 => {
                let v = self.read_reg_ext(ext, size);
                match size {
                    OpSize::Byte => self.push8(bus, v as u8),
                    OpSize::Word => self.push16(bus, v as u16),
                    OpSize::Long => self.push32(bus, v),
                }
                4 + size.bytes()
            }
            // POP r
            0x05 => {
                let v = match size {
                    OpSize::Byte => u32::from(self.pop8(bus)),
                    OpSize::Word => u32::from(self.pop16(bus)),
                    OpSize::Long => self.pop32(bus),
                };
                self.write_reg_ext(ext, size, v);
                4 + size.bytes()
            }
            // CPL r (8/16)
            0x06 => {
                let v = (!self.read_reg_ext(ext, size)) & size.mask();
                self.write_reg_ext(ext, size, v);
                let f = self.flags() | flag::H | flag::N;
                self.set_flags(f);
                3
            }
            // NEG r (8/16)
            0x07 => {
                let v = self.read_reg_ext(ext, size);
                let res = self.alu_sub(0, v, 0, size);
                self.write_reg_ext(ext, size, res);
                4
            }
            // MUL rr, #imm
            0x08 => {
                let imm = self.fetch_sized(bus, size);
                self.exec_mul(wide_ext, imm, size, false);
                14
            }
            // MULS rr, #imm
            0x09 => {
                let imm = self.fetch_sized(bus, size);
                self.exec_mul(wide_ext, imm, size, true);
                14
            }
            // DIV rr, #imm
            0x0A => {
                let imm = self.fetch_sized(bus, size);
                self.exec_div(wide_ext, imm, size, false);
                22
            }
            // DIVS rr, #imm
            0x0B => {
                let imm = self.fetch_sized(bus, size);
                self.exec_div(wide_ext, imm, size, true);
                24
            }
            // LINK r32, d16
            0x0C => {
                let d16 = self.fetch16(bus) as i16 as i32 as u32;
                let rval = self.read_r32_ext(ext);
                self.push32(bus, rval);
                let sp = self.xsp();
                self.write_r32_ext(ext, sp);
                self.set_xsp(sp.wrapping_add(d16));
                9
            }
            // UNLK r32
            0x0D => {
                let rval = self.read_r32_ext(ext);
                self.set_xsp(rval);
                let popped = self.pop32(bus);
                self.write_r32_ext(ext, popped);
                8
            }
            // BS1F A, r16
            0x0E => {
                let v = self.read_r16_ext(ext);
                if v == 0 {
                    self.set_flag(flag::V, true);
                } else {
                    self.set_flag(flag::V, false);
                    self.write_reg_short(1, OpSize::Byte, v.trailing_zeros());
                }
                4
            }
            // BS1B A, r16
            0x0F => {
                let v = self.read_r16_ext(ext);
                if v == 0 {
                    self.set_flag(flag::V, true);
                } else {
                    self.set_flag(flag::V, false);
                    self.write_reg_short(1, OpSize::Byte, 15 - v.leading_zeros());
                }
                4
            }
            // DAA r8
            0x10 => {
                let v = self.read_r8_ext(ext);
                let res = self.exec_daa(v);
                self.write_r8_ext(ext, res);
                5
            }
            // EXTZ r (16/32)
            0x12 => {
                match size {
                    OpSize::Word => {
                        let v = self.read_r16_ext(ext) & 0x00FF;
                        self.write_r16_ext(ext, v);
                    }
                    OpSize::Long => {
                        let v = self.read_r32_ext(ext) & 0x0000_FFFF;
                        self.write_r32_ext(ext, v);
                    }
                    OpSize::Byte => {}
                }
                3
            }
            // EXTS r (16/32)
            0x13 => {
                match size {
                    OpSize::Word => {
                        let v = self.read_r16_ext(ext) as u8 as i8 as i16 as u16;
                        self.write_r16_ext(ext, v);
                    }
                    OpSize::Long => {
                        let v = self.read_r32_ext(ext) as u16 as i16 as i32 as u32;
                        self.write_r32_ext(ext, v);
                    }
                    OpSize::Byte => {}
                }
                3
            }
            // PAA r (16/32)
            0x14 => {
                let v = self.read_reg_ext(ext, size);
                if v & 1 != 0 {
                    self.write_reg_ext(ext, size, v.wrapping_add(1));
                }
                3
            }
            // MIRR r16
            0x16 => {
                let v = self.read_r16_ext(ext).reverse_bits();
                self.write_r16_ext(ext, v);
                4
            }
            // MULA r32 (signed MAC: r32 += (i16)(XDE) * (i16)(XHL); XHL -= 2)
            0x19 => {
                let xde = self.read_reg_short(2, OpSize::Long) & ADDR_MASK;
                let xhl = self.read_reg_short(3, OpSize::Long) & ADDR_MASK;
                let a = bus.read16(xde) as i16 as i32;
                let b = bus.read16(xhl) as i16 as i32;
                let prod = a.wrapping_mul(b);
                let cur = self.read_r32_ext(ext) as i32;
                let sum = cur.wrapping_add(prod);
                self.write_r32_ext(ext, sum as u32);
                self.write_reg_short(3, OpSize::Long, xhl.wrapping_sub(2));
                // Flags: S, Z, V (signed overflow of 32-bit accumulate), H/N/C cleared
                let mut f = 0u8;
                if sum < 0 {
                    f |= flag::S;
                }
                if sum == 0 {
                    f |= flag::Z;
                }
                if cur.checked_add(prod).is_none() {
                    f |= flag::V;
                }
                self.set_flags(f);
                22
            }
            // DJNZ r, d8 (8/16)
            0x1C => {
                let d8 = self.fetch8(bus) as i8 as i32 as u32;
                let v = self.read_reg_ext(ext, size).wrapping_sub(1) & size.mask();
                self.write_reg_ext(ext, size, v);
                if v != 0 {
                    self.pc = self.pc.wrapping_add(d8) & ADDR_MASK;
                    7
                } else {
                    4
                }
            }
            // ANDCF / ORCF / XORCF / LDCF / STCF #4, r (2-byte op + 1-byte #4 imm)
            0x20..=0x24 => {
                let imm = self.fetch8(bus);
                let bit_idx = u32::from(imm & 0x0F) % (if size == OpSize::Byte { 8 } else { 16 });
                self.exec_bit_cf_reg(op2 - 0x20, ext, bit_idx, size);
                4
            }
            // ANDCF / ORCF / XORCF / LDCF / STCF A, r (2-byte op, no immediate)
            0x28..=0x2C => {
                let bit_idx = (self.read_reg_short(1, OpSize::Byte) & 0x0F)
                    % (if size == OpSize::Byte { 8 } else { 16 });
                self.exec_bit_cf_reg(op2 - 0x28, ext, bit_idx, size);
                3
            }
            // LDC cr, r
            0x2E => {
                let cr = self.fetch8(bus);
                let v = self.read_reg_ext(ext, size);
                if cr == 0x3C {
                    self.intnest = v as u16;
                } else {
                    bus.write_cr(cr, size, v);
                }
                5
            }
            // LDC r, cr
            0x2F => {
                let cr = self.fetch8(bus);
                let v = if cr == 0x3C { u32::from(self.intnest) } else { bus.read_cr(cr, size) };
                self.write_reg_ext(ext, size, v);
                5
            }
            // RES / SET / CHG / BIT / TSET #4, r
            0x30..=0x34 => {
                let imm = self.fetch8(bus);
                let bit_idx = u32::from(imm & 0x0F) % (if size == OpSize::Byte { 8 } else { 16 });
                let mask = 1u32 << bit_idx;
                let v = self.read_reg_ext(ext, size);
                match op2 {
                    0x30 => self.write_reg_ext(ext, size, v & !mask),
                    0x31 => self.write_reg_ext(ext, size, v | mask),
                    0x32 => self.write_reg_ext(ext, size, v ^ mask),
                    0x33 => {
                        let mut f = (self.flags() & !(flag::Z | flag::N)) | flag::H;
                        if (v & mask) == 0 {
                            f |= flag::Z;
                        }
                        self.set_flags(f);
                    }
                    0x34 => {
                        let mut f = (self.flags() & !(flag::Z | flag::N)) | flag::H;
                        if (v & mask) == 0 {
                            f |= flag::Z;
                        }
                        self.set_flags(f);
                        self.write_reg_ext(ext, size, v | mask);
                    }
                    _ => unreachable!(),
                }
                4
            }
            // MINC1 / MINC2 / MINC4 #16, r16
            0x38..=0x3A => {
                let mask = self.fetch16(bus);
                let step = 1u16 << (op2 - 0x38);
                let v = self.read_r16_ext(ext);
                let res = (v & !mask) | (v.wrapping_add(step) & mask);
                self.write_r16_ext(ext, res);
                5
            }
            // MDEC1 / MDEC2 / MDEC4 #16, r16
            0x3C..=0x3E => {
                let mask = self.fetch16(bus);
                let step = 1u16 << (op2 - 0x3C);
                let v = self.read_r16_ext(ext);
                let res = (v & !mask) | (v.wrapping_sub(step) & mask);
                self.write_r16_ext(ext, res);
                5
            }
            // MUL / MULS / DIV / DIVS RR, r
            0x40..=0x47 => {
                let src = self.read_reg_ext(ext, size);
                self.exec_mul(Self::short_mul_dst_to_ext(op2 & 7, size), src, size, false);
                14
            }
            0x48..=0x4F => {
                let src = self.read_reg_ext(ext, size);
                self.exec_mul(Self::short_mul_dst_to_ext(op2 & 7, size), src, size, true);
                14
            }
            0x50..=0x57 => {
                let src = self.read_reg_ext(ext, size);
                self.exec_div(Self::short_mul_dst_to_ext(op2 & 7, size), src, size, false);
                22
            }
            0x58..=0x5F => {
                let src = self.read_reg_ext(ext, size);
                self.exec_div(Self::short_mul_dst_to_ext(op2 & 7, size), src, size, true);
                24
            }
            // INC #3, r
            0x60..=0x67 => {
                let n = if op2 & 7 == 0 { 8 } else { u32::from(op2 & 7) };
                let v = self.read_reg_ext(ext, size);
                let res = self.alu_inc(v, n, size);
                self.write_reg_ext(ext, size, res);
                3
            }
            // DEC #3, r
            0x68..=0x6F => {
                let n = if op2 & 7 == 0 { 8 } else { u32::from(op2 & 7) };
                let v = self.read_reg_ext(ext, size);
                let res = self.alu_dec(v, n, size);
                self.write_reg_ext(ext, size, res);
                3
            }
            // SCC cc, r
            0x70..=0x7F => {
                let v = u32::from(self.cond(op2 & 0x0F));
                self.write_reg_ext(ext, size, v);
                3
            }
            // ADD R, r
            0x80..=0x87 => {
                let r = op2 & 7;
                let a = self.read_reg_short(r, size);
                let b = self.read_reg_ext(ext, size);
                let res = self.alu_add(a, b, 0, size);
                self.write_reg_short(r, size, res);
                3
            }
            // LD R, r
            0x88..=0x8F => {
                let v = self.read_reg_ext(ext, size);
                self.write_reg_short(op2 & 7, size, v);
                2
            }
            // ADC R, r
            0x90..=0x97 => {
                let r = op2 & 7;
                let a = self.read_reg_short(r, size);
                let b = self.read_reg_ext(ext, size);
                let res = self.alu_add(a, b, u32::from(self.flag(flag::C)), size);
                self.write_reg_short(r, size, res);
                3
            }
            // LD r, R
            0x98..=0x9F => {
                let v = self.read_reg_short(op2 & 7, size);
                self.write_reg_ext(ext, size, v);
                2
            }
            // SUB R, r
            0xA0..=0xA7 => {
                let r = op2 & 7;
                let a = self.read_reg_short(r, size);
                let b = self.read_reg_ext(ext, size);
                let res = self.alu_sub(a, b, 0, size);
                self.write_reg_short(r, size, res);
                3
            }
            // LD r, #3
            0xA8..=0xAF => {
                self.write_reg_ext(ext, size, u32::from(op2 & 7));
                2
            }
            // SBC R, r
            0xB0..=0xB7 => {
                let r = op2 & 7;
                let a = self.read_reg_short(r, size);
                let b = self.read_reg_ext(ext, size);
                let res = self.alu_sub(a, b, u32::from(self.flag(flag::C)), size);
                self.write_reg_short(r, size, res);
                3
            }
            // EX R, r
            0xB8..=0xBF => {
                let r = op2 & 7;
                let a = self.read_reg_short(r, size);
                let b = self.read_reg_ext(ext, size);
                self.write_reg_short(r, size, b);
                self.write_reg_ext(ext, size, a);
                4
            }
            // AND R, r
            0xC0..=0xC7 => {
                let r = op2 & 7;
                let res = self.read_reg_short(r, size) & self.read_reg_ext(ext, size);
                let res = self.alu_logic(res, size, true);
                self.write_reg_short(r, size, res);
                3
            }
            // ALU r, #imm
            0xC8 => {
                let imm = self.fetch_sized(bus, size);
                let a = self.read_reg_ext(ext, size);
                let res = self.alu_add(a, imm, 0, size);
                self.write_reg_ext(ext, size, res);
                3 + size.bytes()
            }
            0xC9 => {
                let imm = self.fetch_sized(bus, size);
                let a = self.read_reg_ext(ext, size);
                let res = self.alu_add(a, imm, u32::from(self.flag(flag::C)), size);
                self.write_reg_ext(ext, size, res);
                3 + size.bytes()
            }
            0xCA => {
                let imm = self.fetch_sized(bus, size);
                let a = self.read_reg_ext(ext, size);
                let res = self.alu_sub(a, imm, 0, size);
                self.write_reg_ext(ext, size, res);
                3 + size.bytes()
            }
            0xCB => {
                let imm = self.fetch_sized(bus, size);
                let a = self.read_reg_ext(ext, size);
                let res = self.alu_sub(a, imm, u32::from(self.flag(flag::C)), size);
                self.write_reg_ext(ext, size, res);
                3 + size.bytes()
            }
            0xCC => {
                let imm = self.fetch_sized(bus, size);
                let res = self.read_reg_ext(ext, size) & imm;
                let res = self.alu_logic(res, size, true);
                self.write_reg_ext(ext, size, res);
                3 + size.bytes()
            }
            0xCD => {
                let imm = self.fetch_sized(bus, size);
                let res = self.read_reg_ext(ext, size) ^ imm;
                let res = self.alu_logic(res, size, false);
                self.write_reg_ext(ext, size, res);
                3 + size.bytes()
            }
            0xCE => {
                let imm = self.fetch_sized(bus, size);
                let res = self.read_reg_ext(ext, size) | imm;
                let res = self.alu_logic(res, size, false);
                self.write_reg_ext(ext, size, res);
                3 + size.bytes()
            }
            0xCF => {
                let imm = self.fetch_sized(bus, size);
                let a = self.read_reg_ext(ext, size);
                let _ = self.alu_sub(a, imm, 0, size);
                3 + size.bytes()
            }
            // XOR R, r
            0xD0..=0xD7 => {
                let r = op2 & 7;
                let res = self.read_reg_short(r, size) ^ self.read_reg_ext(ext, size);
                let res = self.alu_logic(res, size, false);
                self.write_reg_short(r, size, res);
                3
            }
            // CP r, #3
            0xD8..=0xDF => {
                let a = self.read_reg_ext(ext, size);
                let _ = self.alu_sub(a, u32::from(op2 & 7), 0, size);
                3
            }
            // OR R, r
            0xE0..=0xE7 => {
                let r = op2 & 7;
                let res = self.read_reg_short(r, size) | self.read_reg_ext(ext, size);
                let res = self.alu_logic(res, size, false);
                self.write_reg_short(r, size, res);
                3
            }
            // Shift / rotate #4, r
            0xE8..=0xEF => {
                let count = u32::from(self.fetch8(bus) & 0x0F);
                let v = self.read_reg_ext(ext, size);
                let res = self.alu_shift(op2 & 7, v, count, size);
                self.write_reg_ext(ext, size, res);
                5
            }
            // CP R, r
            0xF0..=0xF7 => {
                let r = op2 & 7;
                let a = self.read_reg_short(r, size);
                let b = self.read_reg_ext(ext, size);
                let _ = self.alu_sub(a, b, 0, size);
                3
            }
            // Shift / rotate A, r
            0xF8..=0xFF => {
                let count = self.read_reg_short(1, OpSize::Byte) & 0x0F;
                let v = self.read_reg_ext(ext, size);
                let res = self.alu_shift(op2 & 7, v, count, size);
                self.write_reg_ext(ext, size, res);
                5
            }
            _ => {
                self.last_unhandled = Some((self.pc.wrapping_sub(1) & ADDR_MASK, 0xC7, op2));
                2
            }
        }
    }

    fn exec_bit_cf_reg(&mut self, kind: u8, ext: u8, bit_idx: u32, size: OpSize) {
        let mask = 1u32 << bit_idx;
        let v = self.read_reg_ext(ext, size);
        let bit = (v & mask) != 0;
        let c = self.flag(flag::C);
        match kind {
            // ANDCF
            0 => self.set_flag(flag::C, c && bit),
            // ORCF
            1 => self.set_flag(flag::C, c || bit),
            // XORCF
            2 => self.set_flag(flag::C, c ^ bit),
            // LDCF
            3 => self.set_flag(flag::C, bit),
            // STCF
            4 => {
                let nv = if c { v | mask } else { v & !mask };
                self.write_reg_ext(ext, size, nv);
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Secondary opcode dispatch: src memory (`80..AF`, `C0..C5`, `D0..D5`, `E0..E5`)
    // -----------------------------------------------------------------------

    fn exec_src<B: Bus>(
        &mut self,
        bus: &mut B,
        ea: u32,
        size: OpSize,
        indirect_r: Option<u8>,
    ) -> u32 {
        let op2 = self.fetch8(bus);
        match op2 {
            // PUSH (ea)
            0x04 => {
                let v = self.read_mem(bus, ea, size);
                match size {
                    OpSize::Byte => self.push8(bus, v as u8),
                    OpSize::Word => self.push16(bus, v as u16),
                    OpSize::Long => self.push32(bus, v),
                }
                6
            }
            // RLD A, (ea)
            0x06 => {
                let a = self.read_reg_short(1, OpSize::Byte) as u8;
                let m = bus.read8(ea);
                let new_m = (m << 4) | (a & 0x0F);
                let new_a = (a & 0xF0) | (m >> 4);
                bus.write8(ea, new_m);
                self.write_reg_short(1, OpSize::Byte, u32::from(new_a));
                let mut f = self.flags() & flag::C;
                if new_a & 0x80 != 0 {
                    f |= flag::S;
                }
                if new_a == 0 {
                    f |= flag::Z;
                }
                if (new_a.count_ones() & 1) == 0 {
                    f |= flag::V;
                }
                self.set_flags(f);
                10
            }
            // RRD A, (ea)
            0x07 => {
                let a = self.read_reg_short(1, OpSize::Byte) as u8;
                let m = bus.read8(ea);
                let new_m = (m >> 4) | ((a & 0x0F) << 4);
                let new_a = (a & 0xF0) | (m & 0x0F);
                bus.write8(ea, new_m);
                self.write_reg_short(1, OpSize::Byte, u32::from(new_a));
                let mut f = self.flags() & flag::C;
                if new_a & 0x80 != 0 {
                    f |= flag::S;
                }
                if new_a == 0 {
                    f |= flag::Z;
                }
                if (new_a.count_ones() & 1) == 0 {
                    f |= flag::V;
                }
                self.set_flags(f);
                10
            }
            // LDI / LDIR / LDD / LDDR
            0x10..=0x13 => {
                // Default XHL -> XDE; (XIX) uses XIX -> XIY (r=4 -> src=4, dst=5; r=5 -> src=5, dst=4)
                let (src_r, dst_r) = match indirect_r {
                    Some(4) => (4u8, 5u8),
                    Some(5) => (5u8, 4u8),
                    _ => (3u8, 2u8),
                };
                let dec = op2 >= 0x12;
                let repeat = (op2 & 1) != 0;
                let step = size.bytes();
                let mut cycles = 0u32;
                loop {
                    let s_addr = self.read_reg_short(src_r, OpSize::Long);
                    let d_addr = self.read_reg_short(dst_r, OpSize::Long);
                    let val = self.read_mem(bus, s_addr, size);
                    self.write_mem(bus, d_addr, size, val);
                    if dec {
                        self.write_reg_short(src_r, OpSize::Long, s_addr.wrapping_sub(step));
                        self.write_reg_short(dst_r, OpSize::Long, d_addr.wrapping_sub(step));
                    } else {
                        self.write_reg_short(src_r, OpSize::Long, s_addr.wrapping_add(step));
                        self.write_reg_short(dst_r, OpSize::Long, d_addr.wrapping_add(step));
                    }
                    let bc = (self.read_reg_short(1, OpSize::Word) as u16).wrapping_sub(1);
                    self.write_reg_short(1, OpSize::Word, u32::from(bc));
                    cycles += 8;
                    if !repeat || bc == 0 {
                        let mut f = self.flags() & !(flag::H | flag::V | flag::N);
                        if bc != 0 {
                            f |= flag::V;
                        }
                        self.set_flags(f);
                        break;
                    }
                }
                cycles
            }
            // CPI / CPIR / CPD / CPDR
            0x14..=0x17 => {
                let src_r = indirect_r.unwrap_or(3);
                let dec = op2 >= 0x16;
                let repeat = (op2 & 1) != 0;
                let step = size.bytes();
                let acc = match size {
                    OpSize::Byte => self.read_reg_short(1, OpSize::Byte),
                    OpSize::Word => self.read_reg_short(0, OpSize::Word),
                    OpSize::Long => self.read_reg_short(0, OpSize::Long),
                };
                let mut cycles = 0u32;
                loop {
                    let s_addr = self.read_reg_short(src_r, OpSize::Long);
                    let val = self.read_mem(bus, s_addr, size);
                    let old_c = self.flag(flag::C);
                    let _ = self.alu_sub(acc, val, 0, size);
                    self.set_flag(flag::C, old_c);
                    if dec {
                        self.write_reg_short(src_r, OpSize::Long, s_addr.wrapping_sub(step));
                    } else {
                        self.write_reg_short(src_r, OpSize::Long, s_addr.wrapping_add(step));
                    }
                    let bc = (self.read_reg_short(1, OpSize::Word) as u16).wrapping_sub(1);
                    self.write_reg_short(1, OpSize::Word, u32::from(bc));
                    self.set_flag(flag::V, bc != 0);
                    cycles += 8;
                    if !repeat || bc == 0 || self.flag(flag::Z) {
                        break;
                    }
                }
                cycles
            }
            // LD (#16), (ea)
            0x19 => {
                let dst_ea = u32::from(self.fetch16(bus));
                let val = self.read_mem(bus, ea, size);
                self.write_mem(bus, dst_ea, size, val);
                8
            }
            // LD R, (ea)
            0x20..=0x27 => {
                let val = self.read_mem(bus, ea, size);
                self.write_reg_short(op2 & 7, size, val);
                4
            }
            // EX (ea), R
            0x30..=0x37 => {
                let r = op2 & 7;
                let m = self.read_mem(bus, ea, size);
                let rv = self.read_reg_short(r, size);
                self.write_mem(bus, ea, size, rv);
                self.write_reg_short(r, size, m);
                7
            }
            // ALU (ea), #imm
            0x38 => {
                let imm = self.fetch_sized(bus, size);
                let m = self.read_mem(bus, ea, size);
                let res = self.alu_add(m, imm, 0, size);
                self.write_mem(bus, ea, size, res);
                6
            }
            0x39 => {
                let imm = self.fetch_sized(bus, size);
                let m = self.read_mem(bus, ea, size);
                let res = self.alu_add(m, imm, u32::from(self.flag(flag::C)), size);
                self.write_mem(bus, ea, size, res);
                6
            }
            0x3A => {
                let imm = self.fetch_sized(bus, size);
                let m = self.read_mem(bus, ea, size);
                let res = self.alu_sub(m, imm, 0, size);
                self.write_mem(bus, ea, size, res);
                6
            }
            0x3B => {
                let imm = self.fetch_sized(bus, size);
                let m = self.read_mem(bus, ea, size);
                let res = self.alu_sub(m, imm, u32::from(self.flag(flag::C)), size);
                self.write_mem(bus, ea, size, res);
                6
            }
            0x3C => {
                let imm = self.fetch_sized(bus, size);
                let m = self.read_mem(bus, ea, size);
                let res = self.alu_logic(m & imm, size, true);
                self.write_mem(bus, ea, size, res);
                6
            }
            0x3D => {
                let imm = self.fetch_sized(bus, size);
                let m = self.read_mem(bus, ea, size);
                let res = self.alu_logic(m ^ imm, size, false);
                self.write_mem(bus, ea, size, res);
                6
            }
            0x3E => {
                let imm = self.fetch_sized(bus, size);
                let m = self.read_mem(bus, ea, size);
                let res = self.alu_logic(m | imm, size, false);
                self.write_mem(bus, ea, size, res);
                6
            }
            0x3F => {
                let imm = self.fetch_sized(bus, size);
                let m = self.read_mem(bus, ea, size);
                let _ = self.alu_sub(m, imm, 0, size);
                5
            }
            // MUL / MULS / DIV / DIVS RR, (ea)
            0x40..=0x47 => {
                let m = self.read_mem(bus, ea, size);
                self.exec_mul(Self::short_mul_dst_to_ext(op2 & 7, size), m, size, false);
                16
            }
            0x48..=0x4F => {
                let m = self.read_mem(bus, ea, size);
                self.exec_mul(Self::short_mul_dst_to_ext(op2 & 7, size), m, size, true);
                16
            }
            0x50..=0x57 => {
                let m = self.read_mem(bus, ea, size);
                self.exec_div(Self::short_mul_dst_to_ext(op2 & 7, size), m, size, false);
                24
            }
            0x58..=0x5F => {
                let m = self.read_mem(bus, ea, size);
                self.exec_div(Self::short_mul_dst_to_ext(op2 & 7, size), m, size, true);
                26
            }
            // INC #3, (ea)
            0x60..=0x67 => {
                let n = if op2 & 7 == 0 { 8 } else { u32::from(op2 & 7) };
                let m = self.read_mem(bus, ea, size);
                let res = self.alu_inc(m, n, size);
                self.write_mem(bus, ea, size, res);
                6
            }
            // DEC #3, (ea)
            0x68..=0x6F => {
                let n = if op2 & 7 == 0 { 8 } else { u32::from(op2 & 7) };
                let m = self.read_mem(bus, ea, size);
                let res = self.alu_dec(m, n, size);
                self.write_mem(bus, ea, size, res);
                6
            }
            // Shift/rotate (ea) by 1
            0x78..=0x7F => {
                let m = self.read_mem(bus, ea, size);
                let res = self.alu_shift(op2 & 7, m, 1, size);
                self.write_mem(bus, ea, size, res);
                6
            }
            // ALU R, (ea) and ALU (ea), R
            0x80..=0x87 => {
                let r = op2 & 7;
                let a = self.read_reg_short(r, size);
                let b = self.read_mem(bus, ea, size);
                let res = self.alu_add(a, b, 0, size);
                self.write_reg_short(r, size, res);
                5
            }
            0x88..=0x8F => {
                let r = op2 & 7;
                let a = self.read_mem(bus, ea, size);
                let b = self.read_reg_short(r, size);
                let res = self.alu_add(a, b, 0, size);
                self.write_mem(bus, ea, size, res);
                6
            }
            0x90..=0x97 => {
                let r = op2 & 7;
                let a = self.read_reg_short(r, size);
                let b = self.read_mem(bus, ea, size);
                let res = self.alu_add(a, b, u32::from(self.flag(flag::C)), size);
                self.write_reg_short(r, size, res);
                5
            }
            0x98..=0x9F => {
                let r = op2 & 7;
                let a = self.read_mem(bus, ea, size);
                let b = self.read_reg_short(r, size);
                let res = self.alu_add(a, b, u32::from(self.flag(flag::C)), size);
                self.write_mem(bus, ea, size, res);
                6
            }
            0xA0..=0xA7 => {
                let r = op2 & 7;
                let a = self.read_reg_short(r, size);
                let b = self.read_mem(bus, ea, size);
                let res = self.alu_sub(a, b, 0, size);
                self.write_reg_short(r, size, res);
                5
            }
            0xA8..=0xAF => {
                let r = op2 & 7;
                let a = self.read_mem(bus, ea, size);
                let b = self.read_reg_short(r, size);
                let res = self.alu_sub(a, b, 0, size);
                self.write_mem(bus, ea, size, res);
                6
            }
            0xB0..=0xB7 => {
                let r = op2 & 7;
                let a = self.read_reg_short(r, size);
                let b = self.read_mem(bus, ea, size);
                let res = self.alu_sub(a, b, u32::from(self.flag(flag::C)), size);
                self.write_reg_short(r, size, res);
                5
            }
            0xB8..=0xBF => {
                let r = op2 & 7;
                let a = self.read_mem(bus, ea, size);
                let b = self.read_reg_short(r, size);
                let res = self.alu_sub(a, b, u32::from(self.flag(flag::C)), size);
                self.write_mem(bus, ea, size, res);
                6
            }
            0xC0..=0xC7 => {
                let r = op2 & 7;
                let res = self.read_reg_short(r, size) & self.read_mem(bus, ea, size);
                let res = self.alu_logic(res, size, true);
                self.write_reg_short(r, size, res);
                5
            }
            0xC8..=0xCF => {
                let r = op2 & 7;
                let res = self.read_mem(bus, ea, size) & self.read_reg_short(r, size);
                let res = self.alu_logic(res, size, true);
                self.write_mem(bus, ea, size, res);
                6
            }
            0xD0..=0xD7 => {
                let r = op2 & 7;
                let res = self.read_reg_short(r, size) ^ self.read_mem(bus, ea, size);
                let res = self.alu_logic(res, size, false);
                self.write_reg_short(r, size, res);
                5
            }
            0xD8..=0xDF => {
                let r = op2 & 7;
                let res = self.read_mem(bus, ea, size) ^ self.read_reg_short(r, size);
                let res = self.alu_logic(res, size, false);
                self.write_mem(bus, ea, size, res);
                6
            }
            0xE0..=0xE7 => {
                let r = op2 & 7;
                let res = self.read_reg_short(r, size) | self.read_mem(bus, ea, size);
                let res = self.alu_logic(res, size, false);
                self.write_reg_short(r, size, res);
                5
            }
            0xE8..=0xEF => {
                let r = op2 & 7;
                let res = self.read_mem(bus, ea, size) | self.read_reg_short(r, size);
                let res = self.alu_logic(res, size, false);
                self.write_mem(bus, ea, size, res);
                6
            }
            0xF0..=0xF7 => {
                let r = op2 & 7;
                let a = self.read_reg_short(r, size);
                let b = self.read_mem(bus, ea, size);
                let _ = self.alu_sub(a, b, 0, size);
                5
            }
            0xF8..=0xFF => {
                let r = op2 & 7;
                let a = self.read_mem(bus, ea, size);
                let b = self.read_reg_short(r, size);
                let _ = self.alu_sub(a, b, 0, size);
                5
            }
            _ => {
                self.last_unhandled = Some((self.pc.wrapping_sub(1) & ADDR_MASK, 0x80, op2));
                2
            }
        }
    }

    // -----------------------------------------------------------------------
    // Secondary opcode dispatch: dst memory (`B0..BF`, `F0..F5`)
    // -----------------------------------------------------------------------

    fn exec_dst<B: Bus>(&mut self, bus: &mut B, ea: u32, allow_ret_cc: bool) -> u32 {
        let op2 = self.fetch8(bus);
        match op2 {
            // LD (ea), #8
            0x00 => {
                let imm = self.fetch8(bus);
                bus.write8(ea, imm);
                5
            }
            // LDW (ea), #16
            0x02 => {
                let imm = self.fetch16(bus);
                bus.write16(ea, imm);
                6
            }
            // POP.B (ea)
            0x04 => {
                let v = self.pop8(bus);
                bus.write8(ea, v);
                6
            }
            // POP.W (ea)
            0x06 => {
                let v = self.pop16(bus);
                bus.write16(ea, v);
                7
            }
            // LD.B (ea), (#16)
            0x14 => {
                let src = u32::from(self.fetch16(bus));
                let v = bus.read8(src);
                bus.write8(ea, v);
                8
            }
            // LD.W (ea), (#16)
            0x16 => {
                let src = u32::from(self.fetch16(bus));
                let v = bus.read16(src);
                bus.write16(ea, v);
                9
            }
            // LDA R16, ea
            0x20..=0x27 => {
                self.write_reg_short(op2 & 7, OpSize::Word, ea & 0xFFFF);
                3
            }
            // ANDCF / ORCF / XORCF / LDCF / STCF A, (ea)
            0x28..=0x2C => {
                let bit_idx = (self.read_reg_short(1, OpSize::Byte) & 0x07) as u8;
                self.exec_bit_cf_mem(bus, op2 - 0x28, ea, bit_idx);
                6
            }
            // LDA R32, ea
            0x30..=0x37 => {
                self.write_reg_short(op2 & 7, OpSize::Long, ea);
                3
            }
            // LD (ea), R8
            0x40..=0x47 => {
                let v = self.read_reg_short(op2 & 7, OpSize::Byte) as u8;
                bus.write8(ea, v);
                4
            }
            // LD (ea), R16
            0x50..=0x57 => {
                let v = self.read_reg_short(op2 & 7, OpSize::Word) as u16;
                bus.write16(ea, v);
                5
            }
            // LD (ea), R32
            0x60..=0x67 => {
                let v = self.read_reg_short(op2 & 7, OpSize::Long);
                bus.write32(ea, v);
                6
            }
            // ANDCF / ORCF / XORCF / LDCF / STCF #3, (ea)
            0x80..=0x87 => {
                self.exec_bit_cf_mem(bus, 0, ea, op2 & 7);
                6
            }
            0x88..=0x8F => {
                self.exec_bit_cf_mem(bus, 1, ea, op2 & 7);
                6
            }
            0x90..=0x97 => {
                self.exec_bit_cf_mem(bus, 2, ea, op2 & 7);
                6
            }
            0x98..=0x9F => {
                self.exec_bit_cf_mem(bus, 3, ea, op2 & 7);
                6
            }
            0xA0..=0xA7 => {
                self.exec_bit_cf_mem(bus, 4, ea, op2 & 7);
                6
            }
            // TSET #3, (ea)
            0xA8..=0xAF => {
                let mask = 1u8 << (op2 & 7);
                let v = bus.read8(ea);
                let mut f = (self.flags() & !(flag::Z | flag::N)) | flag::H;
                if (v & mask) == 0 {
                    f |= flag::Z;
                }
                self.set_flags(f);
                bus.write8(ea, v | mask);
                7
            }
            // RES #3, (ea)
            0xB0..=0xB7 => {
                let mask = 1u8 << (op2 & 7);
                let v = bus.read8(ea);
                bus.write8(ea, v & !mask);
                6
            }
            // SET #3, (ea)
            0xB8..=0xBF => {
                let mask = 1u8 << (op2 & 7);
                let v = bus.read8(ea);
                bus.write8(ea, v | mask);
                6
            }
            // CHG #3, (ea)
            0xC0..=0xC7 => {
                let mask = 1u8 << (op2 & 7);
                let v = bus.read8(ea);
                bus.write8(ea, v ^ mask);
                6
            }
            // BIT #3, (ea)
            0xC8..=0xCF => {
                let mask = 1u8 << (op2 & 7);
                let v = bus.read8(ea);
                let mut f = (self.flags() & !(flag::Z | flag::N)) | flag::H;
                if (v & mask) == 0 {
                    f |= flag::Z;
                }
                self.set_flags(f);
                5
            }
            // JP cc, ea
            0xD0..=0xDF => {
                if self.cond(op2 & 0x0F) {
                    self.pc = ea & ADDR_MASK;
                    6
                } else {
                    4
                }
            }
            // CALL cc, ea
            0xE0..=0xEF => {
                if self.cond(op2 & 0x0F) {
                    let ret = self.pc;
                    self.push32(bus, ret);
                    self.pc = ea & ADDR_MASK;
                    10
                } else {
                    4
                }
            }
            // RET cc (encoded as 0xB0 0xF0..0xFF)
            0xF0..=0xFF if allow_ret_cc => {
                if self.cond(op2 & 0x0F) {
                    self.pc = self.pop32(bus) & ADDR_MASK;
                    9
                } else {
                    4
                }
            }
            _ => {
                self.last_unhandled = Some((self.pc.wrapping_sub(1) & ADDR_MASK, 0xB0, op2));
                2
            }
        }
    }

    fn exec_bit_cf_mem<B: Bus>(&mut self, bus: &mut B, kind: u8, ea: u32, bit_idx: u8) {
        let mask = 1u8 << (bit_idx & 7);
        let v = bus.read8(ea);
        let bit = (v & mask) != 0;
        let c = self.flag(flag::C);
        match kind {
            0 => self.set_flag(flag::C, c && bit),
            1 => self.set_flag(flag::C, c || bit),
            2 => self.set_flag(flag::C, c ^ bit),
            3 => self.set_flag(flag::C, bit),
            4 => {
                let nv = if c { v | mask } else { v & !mask };
                bus.write8(ea, nv);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FlatBus {
        ram: Vec<u8>,
        crs: [u32; 64],
    }

    impl FlatBus {
        fn new(size: usize) -> Self {
            Self { ram: vec![0; size], crs: [0; 64] }
        }

        fn load(&mut self, addr: usize, code: &[u8]) {
            self.ram[addr..addr + code.len()].copy_from_slice(code);
        }
    }

    impl Bus for FlatBus {
        fn read8(&mut self, addr: u32) -> u8 {
            let idx = (addr as usize) % self.ram.len();
            self.ram[idx]
        }

        fn write8(&mut self, addr: u32, val: u8) {
            let idx = (addr as usize) % self.ram.len();
            self.ram[idx] = val;
        }

        fn read_cr(&self, cr: u8, _size: OpSize) -> u32 {
            self.crs[(cr as usize) & 63]
        }

        fn write_cr(&mut self, cr: u8, _size: OpSize, val: u32) {
            self.crs[(cr as usize) & 63] = val;
        }
    }

    #[test]
    fn register_banks_and_extended_codes_map_correctly() {
        let mut cpu = Tlcs900h::new();
        cpu.set_rfp(1);
        // Bank 1 WA = 0x1234 -> W=0x12, A=0x34
        cpu.write_reg_short(0, OpSize::Word, 0x1234);
        assert_eq!(cpu.read_reg_short(0, OpSize::Byte), 0x12); // W
        assert_eq!(cpu.read_reg_short(1, OpSize::Byte), 0x34); // A
        assert_eq!(cpu.read_r8_ext(0xE0), 0x34); // current bank A
        assert_eq!(cpu.read_r8_ext(0xE1), 0x12); // current bank W
        assert_eq!(cpu.read_r16_ext(0x10), 0x1234); // absolute bank 1 WA

        // Bank 0 via previous bank (0xD0)
        cpu.write_r16_ext(0x00, 0xABCD);
        assert_eq!(cpu.read_r16_ext(0xD0), 0xABCD);

        // Fixed XIX at 0xF0
        cpu.write_r32_ext(0xF0, 0x0020_1234);
        assert_eq!(cpu.read_reg_short(4, OpSize::Long), 0x0020_1234);
        assert_eq!(cpu.read_r16_ext(0xF0), 0x1234);
        assert_eq!(cpu.read_r16_ext(0xF2), 0x0020);
    }

    #[test]
    fn basic_loads_arithmetic_and_flags_work() {
        let mut bus = FlatBus::new(0x10000);
        let mut cpu = Tlcs900h::new();
        cpu.pc = 0x100;
        // LD A, 0x7F; ADD A, 0x01; SUB A, 0x80
        bus.load(
            0x100,
            &[
                0x21, 0x7F, // LD A, 0x7F
                0xC9, 0xC8, 0x01, // ADD A, 1 -> 0x80 (S=1, V=1, H=1, Z=0, C=0)
                0xC9, 0xCA, 0x80, // SUB A, 0x80 -> 0x00 (Z=1, N=1, S=0, C=0)
            ],
        );
        cpu.step(&mut bus);
        assert_eq!(cpu.read_reg_short(1, OpSize::Byte), 0x7F);

        cpu.step(&mut bus);
        assert_eq!(cpu.read_reg_short(1, OpSize::Byte), 0x80);
        assert!(cpu.flag(flag::S));
        assert!(cpu.flag(flag::V));
        assert!(cpu.flag(flag::H));
        assert!(!cpu.flag(flag::C));

        cpu.step(&mut bus);
        assert_eq!(cpu.read_reg_short(1, OpSize::Byte), 0x00);
        assert!(cpu.flag(flag::Z));
        assert!(cpu.flag(flag::N));
        assert!(!cpu.flag(flag::S));
    }

    #[test]
    fn mul_muls_div_and_divs_compute_exact_results() {
        let mut bus = FlatBus::new(0x10000);
        let mut cpu = Tlcs900h::new();
        cpu.pc = 0x100;
        // LD WA, 12; MUL WA, #8 (0xC9 = A -> WA, 10) -> 120; DIV WA, #8 (7) -> Q=17 (0x11), R=1 (0x01) -> 0x0111
        bus.load(
            0x100,
            &[
                0x30, 0x0C, 0x00, // LD WA, 12
                0xC9, 0x08, 0x0A, // MUL WA, 10 (prefix C9 = A -> WA)
                0xC9, 0x0A, 0x07, // DIV WA, 7
                0xC9, 0x0A, 0x00, // DIV WA, 0 -> V=1
            ],
        );
        cpu.step(&mut bus);
        cpu.step(&mut bus);
        assert_eq!(cpu.read_reg_short(0, OpSize::Word), 120);
        cpu.step(&mut bus);
        assert_eq!(cpu.read_reg_short(0, OpSize::Word), 0x0111);
        assert!(!cpu.flag(flag::V));
        cpu.step(&mut bus);
        assert!(cpu.flag(flag::V));
    }

    #[test]
    fn ldir_copies_block_and_clears_v_flag() {
        let mut bus = FlatBus::new(0x10000);
        let mut cpu = Tlcs900h::new();
        bus.load(0x2000, &[0x11, 0x22, 0x33, 0x44]);
        cpu.write_reg_short(3, OpSize::Long, 0x2000); // XHL = src
        cpu.write_reg_short(2, OpSize::Long, 0x3000); // XDE = dst
        cpu.write_reg_short(1, OpSize::Word, 4); // BC = count
        cpu.pc = 0x100;
        bus.load(0x100, &[0x83, 0x11]); // LDIR (XHL)
        cpu.step(&mut bus);
        assert_eq!(&bus.ram[0x3000..0x3004], &[0x11, 0x22, 0x33, 0x44]);
        assert_eq!(cpu.read_reg_short(1, OpSize::Word), 0);
        assert!(!cpu.flag(flag::V));
    }

    #[test]
    fn call_ret_and_interrupt_stack_round_trip() {
        let mut bus = FlatBus::new(0x10000);
        let mut cpu = Tlcs900h::new();
        cpu.set_xsp(0x8000);
        cpu.set_iff(0);
        cpu.pc = 0x100;
        // Interrupt vector at 0x000400 -> handler at 0x000500 (RETI)
        bus.write32(0x0400, 0x0000_0500);
        bus.load(0x500, &[0x07]); // RETI
        bus.load(0x100, &[0x1C, 0x00, 0x02]); // CALL 0x0200
        bus.load(0x200, &[0x0E]); // RET

        cpu.step(&mut bus);
        assert_eq!(cpu.pc, 0x200);
        assert_eq!(cpu.xsp(), 0x7FFC);

        // Trigger level-4 interrupt mid-subroutine
        let c = cpu.accept_interrupt(&mut bus, 4, 0x0400);
        assert_eq!(c, 18);
        assert_eq!(cpu.pc, 0x500);
        assert_eq!(cpu.iff(), 5);
        assert_eq!(cpu.intnest, 1);

        cpu.step(&mut bus); // RETI
        assert_eq!(cpu.pc, 0x200);
        assert_eq!(cpu.iff(), 0);
        assert_eq!(cpu.intnest, 0);

        cpu.step(&mut bus); // RET
        assert_eq!(cpu.pc, 0x103);
        assert_eq!(cpu.xsp(), 0x8000);
    }

    #[test]
    fn indexed_and_post_increment_addressing_modes_work() {
        let mut bus = FlatBus::new(0x10000);
        let mut cpu = Tlcs900h::new();
        bus.load(0x1000, &[0xAA, 0xBB, 0xCC, 0xDD]);
        cpu.write_r32_ext(0xF0, 0x1000); // XIX = 0x1000
        cpu.pc = 0x100;
        // LD A, (XIX+)  -> 0xC5 (src8 post-inc), 0xF0 (XIX, step=1), 0x21 (LD A, mem)
        // LD W, (XIX+)  -> 0xC5, 0xF0, 0x20 (LD W, mem)
        bus.load(0x100, &[0xC5, 0xF0, 0x21, 0xC5, 0xF0, 0x20]);
        cpu.step(&mut bus);
        assert_eq!(cpu.read_reg_short(1, OpSize::Byte), 0xAA);
        assert_eq!(cpu.read_r32_ext(0xF0), 0x1001);
        cpu.step(&mut bus);
        assert_eq!(cpu.read_reg_short(0, OpSize::Byte), 0xBB);
        assert_eq!(cpu.read_r32_ext(0xF0), 0x1002);
    }

    #[test]
    fn ldc_and_bit_ops_work() {
        let mut bus = FlatBus::new(0x10000);
        let mut cpu = Tlcs900h::new();
        cpu.pc = 0x100;
        // LD XWA, 0x00201234; LDC DMAS0 (0x00), XWA; LDC XBC, DMAS0
        bus.load(
            0x100,
            &[
                0x40, 0x34, 0x12, 0x20, 0x00, // LD XWA, 0x00201234
                0xE8, 0x2E, 0x00, // LDC DMAS0, XWA
                0xE9, 0x2F, 0x00, // LDC XBC, DMAS0
            ],
        );
        cpu.step(&mut bus);
        cpu.step(&mut bus);
        cpu.step(&mut bus);
        assert_eq!(cpu.read_reg_short(1, OpSize::Long), 0x0020_1234);
    }

    #[test]
    fn daa_and_shift_instructions_match_spec() {
        let mut bus = FlatBus::new(0x10000);
        let mut cpu = Tlcs900h::new();
        cpu.pc = 0x100;
        // LD A, 0x15; ADD A, 0x27 -> 0x3C; DAA A -> 0x42
        bus.load(
            0x100,
            &[
                0x21, 0x15, // LD A, 0x15
                0xC9, 0xC8, 0x27, // ADD A, 0x27
                0xC9, 0x10, // DAA A
                0xC9, 0xEE, 0x02, // SLL 2, A -> 0x08, C=1
            ],
        );
        cpu.step(&mut bus);
        cpu.step(&mut bus);
        cpu.step(&mut bus);
        assert_eq!(cpu.read_reg_short(1, OpSize::Byte), 0x42);
        assert!(!cpu.flag(flag::C));

        cpu.step(&mut bus);
        assert_eq!(cpu.read_reg_short(1, OpSize::Byte), 0x08);
        assert!(cpu.flag(flag::C));
    }

    #[test]
    fn ldcf_immediate_and_register_a_encodings_have_exact_lengths() {
        let mut bus = FlatBus::new(0x10000);
        let mut cpu = Tlcs900h::new();
        cpu.pc = 0x100;
        // E = 0x08 (bit 3 set), A = 3
        cpu.write_reg_short(5, OpSize::Byte, 0x08);
        cpu.write_reg_short(1, OpSize::Byte, 3);
        // CD 23 03 = LDCF #3, E (3 bytes) -> C=1
        // CD 2B    = LDCF A, E  (2 bytes) -> C=1
        // CD 23 02 = LDCF #2, E (3 bytes) -> C=0
        bus.load(0x100, &[0xCD, 0x23, 0x03, 0xCD, 0x2B, 0xCD, 0x23, 0x02]);
        cpu.step(&mut bus);
        assert_eq!(cpu.pc, 0x103);
        assert!(cpu.flag(flag::C));
        cpu.set_flag(flag::C, false);
        cpu.step(&mut bus);
        assert_eq!(cpu.pc, 0x105);
        assert!(cpu.flag(flag::C));
        cpu.step(&mut bus);
        assert_eq!(cpu.pc, 0x108);
        assert!(!cpu.flag(flag::C));
    }

    #[test]
    fn byte_mul_and_div_use_current_bank_word_pair_codes() {
        let mut bus = FlatBus::new(0x10000);
        let mut cpu = Tlcs900h::new();
        cpu.set_xsp(0x6C00);
        cpu.pc = 0x100;
        // L = 12, E = 15, WA = -100 (0xFF9C)
        cpu.write_reg_short(7, OpSize::Byte, 12);
        cpu.write_reg_short(5, OpSize::Byte, 15);
        cpu.write_reg_short(0, OpSize::Word, (-100i16) as u16 as u32);
        // CD 47 = MUL HL, E  (must target HL=0xEC, NOT SP!)
        // CD 59 = DIVS WA, E (must target WA=0xE0, NOT BC!)
        bus.load(0x100, &[0xCD, 0x47, 0xCD, 0x59]);
        cpu.step(&mut bus);
        assert_eq!(cpu.read_reg_short(3, OpSize::Word), 180);
        assert_eq!(cpu.xsp(), 0x6C00);
        cpu.step(&mut bus);
        // -100 / 15 = quotient -6 (0xFA), remainder -10 (0xF6)
        assert_eq!(cpu.read_reg_short(1, OpSize::Byte), (-6i8) as u8 as u32);
        assert_eq!(cpu.read_reg_short(0, OpSize::Byte), (-10i8) as u8 as u32);
    }
}
