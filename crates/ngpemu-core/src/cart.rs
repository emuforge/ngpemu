//! Neo Geo Pocket / Color cartridge ROM mapping and JEDEC NOR Flash storage.
//!
//! Cartridges contain one or two Toshiba/AMD-compatible NOR Flash chips mapped
//! at CS0 (`$200000..=$3FFFFF`, up to 2 MiB) and CS1 (`$800000..=$9FFFFF`, up
//! to 2 MiB, total 32 Mbit / 4 MiB). Games persist save data directly into
//! cartridge Flash blocks via JEDEC command sequences or BIOS flash calls.
//!
//! To keep player ROM files untouched, `Cartridge` maintains the active Flash
//! contents in memory and exports only modified 4 KiB pages as a compact
//! `NGPF` overlay save file.

use std::fmt;

/// Maximum supported cartridge ROM size (4 MiB = 32 Mbit across CS0 + CS1).
pub const MAX_ROM_SIZE: usize = 4 * 1024 * 1024;
/// Size of a single Flash chip-select window (2 MiB = 16 Mbit).
pub const CS_WINDOW: usize = 2 * 1024 * 1024;
/// Minimum valid cartridge size (at least the 48-byte header).
pub const MIN_ROM_SIZE: usize = 0x30;
/// Page size for compact sparse Flash save overlays.
const SAVE_PAGE_SIZE: usize = 4096;
/// Magic header for `ngpemu` sparse Flash save overlays.
const SAVE_MAGIC: &[u8; 4] = b"NGPF";

/// Errors returned when loading a cartridge image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// Image is smaller than the cartridge header.
    TooSmall(usize),
    /// Image exceeds the 4 MiB hardware limit.
    TooLarge(usize),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooSmall(n) => write!(f, "cartridge image too small ({n} bytes)"),
            Self::TooLarge(n) => write!(f, "cartridge image too large ({n} bytes, max 4 MiB)"),
        }
    }
}

impl std::error::Error for LoadError {}

/// Parsed 48-byte Neo Geo Pocket / Color cartridge header (`$200000..$200030`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CartHeader {
    /// Entry point address read from `$20001C..$200020`.
    pub entry_point: u32,
    /// Software catalog ID (`$200020..$200022`).
    pub software_id: u16,
    /// Software sub-code / version (`$200022`).
    pub sub_code: u8,
    /// Compatible system byte (`$200023`: `0x00` = mono NGP, `0x10` = NGPC color).
    pub system_code: u8,
    /// Trimmed ASCII title (`$200024..$200030`).
    pub title: String,
    /// True if `$200023 & 0x10 != 0` (supports NGPC color mode).
    pub is_color: bool,
}

impl CartHeader {
    /// Parse the cartridge header from raw ROM bytes.
    pub fn parse(rom: &[u8]) -> Result<Self, LoadError> {
        if rom.len() < MIN_ROM_SIZE {
            return Err(LoadError::TooSmall(rom.len()));
        }
        if rom.len() > MAX_ROM_SIZE {
            return Err(LoadError::TooLarge(rom.len()));
        }
        let entry_point =
            u32::from_le_bytes([rom[0x1C], rom[0x1D], rom[0x1E], rom[0x1F]]) & 0x00FF_FFFF;
        let software_id = u16::from_le_bytes([rom[0x20], rom[0x21]]);
        let sub_code = rom[0x22];
        let system_code = rom[0x23];
        let title_raw = &rom[0x24..0x30];
        let title: String = title_raw
            .iter()
            .copied()
            .take_while(|&b| b != 0)
            .map(|b| if (0x20..=0x7E).contains(&b) { b as char } else { ' ' })
            .collect::<String>()
            .trim()
            .to_string();
        Ok(Self {
            entry_point,
            software_id,
            sub_code,
            system_code,
            title,
            is_color: (system_code & 0x10) != 0,
        })
    }
}

/// JEDEC NOR Flash command state machine state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum FlashState {
    /// Normal ROM read-array mode.
    #[default]
    ReadArray = 0,
    /// Saw `0xAA` at `$5555`.
    Unlock1 = 1,
    /// Saw `0x55` at `$2AAA`.
    Unlock2 = 2,
    /// Auto-select / manufacturer + device ID read mode (`0x90`).
    AutoSelect = 3,
    /// Ready to program the next written byte (`0xA0`).
    ProgramByte = 4,
    /// Saw erase setup `0x80`.
    EraseSetup = 5,
    /// Saw `0xAA` at `$5555` after erase setup.
    EraseUnlock1 = 6,
    /// Saw `0x55` at `$2AAA` after erase setup; waiting for `0x10` or `0x30`.
    EraseUnlock2 = 7,
    /// Block-protect setup (`0x9A`).
    Protect = 8,
}

impl FlashState {
    /// Convert a serialized byte back into a `FlashState`.
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Unlock1,
            2 => Self::Unlock2,
            3 => Self::AutoSelect,
            4 => Self::ProgramByte,
            5 => Self::EraseSetup,
            6 => Self::EraseUnlock1,
            7 => Self::EraseUnlock2,
            8 => Self::Protect,
            _ => Self::ReadArray,
        }
    }
}

/// A single NOR Flash chip (CS0 or CS1).
#[derive(Clone, Debug)]
pub struct FlashChip {
    /// Original immutable ROM image padded to the chip's power-of-two capacity.
    base: Vec<u8>,
    /// Live Flash contents (mutable by JEDEC program/erase commands).
    data: Vec<u8>,
    /// Power-of-two index mask (`data.len().saturating_sub(1)`).
    mask: usize,
    /// Current JEDEC command state.
    pub state: FlashState,
    /// Toshiba manufacturer ID (`0x98`) and capacity-matched device ID.
    device_id: u8,
    /// Block start offsets in ascending order (Toshiba top-boot sector layout).
    blocks: Vec<(usize, usize)>,
}

impl FlashChip {
    /// Create a Flash chip from raw ROM bytes (0 bytes = absent chip).
    pub fn new(raw: &[u8]) -> Self {
        if raw.is_empty() {
            return Self {
                base: Vec::new(),
                data: Vec::new(),
                mask: 0,
                state: FlashState::ReadArray,
                device_id: 0,
                blocks: Vec::new(),
            };
        }
        // Standard NGP Flash chip sizes: 4 Mbit (512 KiB), 8 Mbit (1 MiB), 16 Mbit (2 MiB).
        let (cap, device_id) = if raw.len() <= 512 * 1024 {
            (512 * 1024, 0xAB)
        } else if raw.len() <= 1024 * 1024 {
            (1024 * 1024, 0x2C)
        } else {
            (2 * 1024 * 1024, 0x2F)
        };
        let mut base = vec![0xFFu8; cap];
        let copy_len = raw.len().min(cap);
        base[..copy_len].copy_from_slice(&raw[..copy_len]);
        let blocks = build_toshiba_blocks(cap);
        let data = base.clone();
        Self { base, data, mask: cap - 1, state: FlashState::ReadArray, device_id, blocks }
    }

    /// True if a Flash chip is populated on this chip-select line.
    #[inline]
    pub fn is_present(&self) -> bool {
        !self.data.is_empty()
    }

    /// Capacity of this Flash chip in bytes.
    #[inline]
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// True if empty (absent).
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Direct read slice when the chip is not in `AutoSelect` mode (empty otherwise).
    #[inline(always)]
    pub fn fast_rom_slice(&self) -> &[u8] {
        if self.state != FlashState::AutoSelect { &self.data } else { &[] }
    }

    /// Read a byte from this Flash chip at chip-relative `offset`.
    #[inline]
    pub fn read8(&self, offset: usize) -> u8 {
        if self.state != FlashState::AutoSelect && !self.data.is_empty() {
            return self.data[offset & self.mask];
        }
        self.read8_slow(offset)
    }

    #[cold]
    fn read8_slow(&self, offset: usize) -> u8 {
        if self.data.is_empty() {
            return 0xFF;
        }
        match offset & 0x03 {
            0 => 0x98,           // Toshiba manufacturer ID
            1 => self.device_id, // Capacity device ID
            2 => 0x00,           // Block protection status (unprotected)
            3 => 0x80,           // Toshiba boot-block status byte
            _ => unreachable!(),
        }
    }

    /// Write a byte to this Flash chip (executes JEDEC command sequences).
    pub fn write8(&mut self, offset: usize, val: u8) {
        if self.data.is_empty() {
            return;
        }
        let idx = offset & (self.data.len() - 1);
        let cmd_addr = offset & 0x7FFF;

        if self.state == FlashState::ProgramByte {
            // NOR Flash programming clears bits (`&=`).
            self.data[idx] &= val;
            self.state = FlashState::ReadArray;
            return;
        }

        if self.state == FlashState::Protect {
            self.state = FlashState::ReadArray;
            return;
        }

        if val == 0xF0 {
            self.state = FlashState::ReadArray;
            return;
        }

        match self.state {
            FlashState::ReadArray | FlashState::AutoSelect => {
                if cmd_addr == 0x5555 && val == 0xAA {
                    self.state = FlashState::Unlock1;
                } else {
                    self.state = FlashState::ReadArray;
                }
            }
            FlashState::Unlock1 => {
                if cmd_addr == 0x2AAA && val == 0x55 {
                    self.state = FlashState::Unlock2;
                } else {
                    self.state = FlashState::ReadArray;
                }
            }
            FlashState::Unlock2 => {
                if cmd_addr == 0x5555 {
                    self.state = match val {
                        0x90 => FlashState::AutoSelect,
                        0xA0 => FlashState::ProgramByte,
                        0x80 => FlashState::EraseSetup,
                        0x9A => FlashState::Protect,
                        _ => FlashState::ReadArray,
                    };
                } else {
                    self.state = FlashState::ReadArray;
                }
            }
            FlashState::EraseSetup => {
                if cmd_addr == 0x5555 && val == 0xAA {
                    self.state = FlashState::EraseUnlock1;
                } else {
                    self.state = FlashState::ReadArray;
                }
            }
            FlashState::EraseUnlock1 => {
                if cmd_addr == 0x2AAA && val == 0x55 {
                    self.state = FlashState::EraseUnlock2;
                } else {
                    self.state = FlashState::ReadArray;
                }
            }
            FlashState::EraseUnlock2 => {
                if cmd_addr == 0x5555 && val == 0x10 {
                    // Chip erase
                    self.data.fill(0xFF);
                } else if val == 0x30 {
                    // Block/sector erase containing `idx`
                    self.erase_block_containing(idx);
                }
                self.state = FlashState::ReadArray;
            }
            FlashState::ProgramByte | FlashState::Protect => unreachable!(),
        }
    }

    /// Erase the Toshiba boot-block sector containing byte `offset`.
    pub fn erase_block_containing(&mut self, offset: usize) {
        for &(start, size) in &self.blocks {
            if offset >= start && offset < start + size {
                self.data[start..start + size].fill(0xFF);
                return;
            }
        }
    }

    /// Erase Toshiba Flash block by zero-based block index (used by BIOS `VECT_FLASHERS`).
    pub fn erase_block_by_index(&mut self, block_index: usize) -> bool {
        if let Some(&(start, size)) = self.blocks.get(block_index) {
            self.data[start..start + size].fill(0xFF);
            true
        } else {
            false
        }
    }

    /// Erase all Flash blocks on this chip (used by BIOS `VECT_FLASHALLERS`).
    pub fn erase_all(&mut self) {
        self.data.fill(0xFF);
    }

    /// Program bytes directly into Flash at `offset` (used by BIOS `VECT_FLASHWRITE`).
    pub fn program_bytes(&mut self, offset: usize, bytes: &[u8]) {
        if self.data.is_empty() {
            return;
        }
        let mask = self.data.len() - 1;
        for (i, &b) in bytes.iter().enumerate() {
            let idx = (offset + i) & mask;
            self.data[idx] &= b;
        }
    }

    /// Reset Flash contents back to the original ROM image.
    pub fn reset_to_rom(&mut self) {
        self.data.copy_from_slice(&self.base);
        self.state = FlashState::ReadArray;
    }

    /// Collect all 4 KiB pages that differ from the original ROM image.
    pub fn dirty_pages(&self) -> Vec<(u32, &[u8])> {
        let mut out = Vec::new();
        for (page_idx, (cur, orig)) in self
            .data
            .as_chunks::<SAVE_PAGE_SIZE>()
            .0
            .iter()
            .zip(self.base.as_chunks::<SAVE_PAGE_SIZE>().0.iter())
            .enumerate()
        {
            if cur != orig {
                out.push((page_idx as u32, cur.as_slice()));
            }
        }
        out
    }

    /// Apply a 4 KiB overlay page.
    pub fn apply_page(&mut self, page_idx: u32, bytes: &[u8]) {
        let start = (page_idx as usize) * SAVE_PAGE_SIZE;
        if start + SAVE_PAGE_SIZE <= self.data.len() && bytes.len() == SAVE_PAGE_SIZE {
            self.data[start..start + SAVE_PAGE_SIZE].copy_from_slice(bytes);
        }
    }
}

/// Build Toshiba top-boot Flash sector table (`64 KiB` blocks, with the final
/// `64 KiB` divided into `32 KiB + 8 KiB + 8 KiB + 16 KiB`).
fn build_toshiba_blocks(cap: usize) -> Vec<(usize, usize)> {
    let mut blocks = Vec::new();
    let main_end = cap.saturating_sub(64 * 1024);
    let mut off = 0;
    while off < main_end {
        blocks.push((off, 64 * 1024));
        off += 64 * 1024;
    }
    if cap >= 64 * 1024 {
        blocks.push((main_end, 32 * 1024));
        blocks.push((main_end + 32 * 1024, 8 * 1024));
        blocks.push((main_end + 40 * 1024, 8 * 1024));
        blocks.push((main_end + 48 * 1024, 16 * 1024));
    }
    blocks
}

/// Loaded Neo Geo Pocket / Color cartridge (CS0 + optional CS1 Flash chips).
#[derive(Clone, Debug)]
pub struct Cartridge {
    /// Parsed cartridge header.
    pub header: CartHeader,
    /// Primary Flash chip mapped at `$200000..=$3FFFFF`.
    pub cs0: FlashChip,
    /// Secondary Flash chip mapped at `$800000..=$9FFFFF` (present for >2 MiB ROMs).
    pub cs1: FlashChip,
    /// Cached serialized save overlay (updated lazily when `save_data` is requested).
    save_cache: Vec<u8>,
    /// True when Flash has changed since `save_cache` was built.
    save_dirty: bool,
}

impl Cartridge {
    /// Load a cartridge from raw ROM bytes.
    pub fn load(rom: &[u8]) -> Result<Self, LoadError> {
        let header = CartHeader::parse(rom)?;
        let cs0_len = rom.len().min(CS_WINDOW);
        let cs0 = FlashChip::new(&rom[..cs0_len]);
        let cs1 = if rom.len() > CS_WINDOW {
            FlashChip::new(&rom[CS_WINDOW..])
        } else {
            FlashChip::new(&[])
        };
        Ok(Self { header, cs0, cs1, save_cache: Vec::new(), save_dirty: false })
    }

    /// Read a byte from CS0 (`$200000..=$3FFFFF`).
    #[inline]
    pub fn read_cs0(&self, offset: u32) -> u8 {
        self.cs0.read8(offset as usize)
    }

    /// Fast little-endian 16-bit read from CS0 when in `ReadArray` mode.
    #[inline]
    pub fn read_cs0_u16_fast(&self, offset: u32) -> Option<u16> {
        if self.cs0.state == FlashState::ReadArray && !self.cs0.data.is_empty() {
            let mask = self.cs0.data.len() - 1;
            let idx = (offset as usize) & mask;
            if idx < mask {
                return Some(u16::from_le_bytes([self.cs0.data[idx], self.cs0.data[idx + 1]]));
            }
        }
        None
    }

    /// Fast little-endian 32-bit read from CS0 when in `ReadArray` mode.
    #[inline]
    pub fn read_cs0_u32_fast(&self, offset: u32) -> Option<u32> {
        if self.cs0.state == FlashState::ReadArray && !self.cs0.data.is_empty() {
            let mask = self.cs0.data.len() - 1;
            let idx = (offset as usize) & mask;
            if idx + 3 <= mask {
                return Some(u32::from_le_bytes([
                    self.cs0.data[idx],
                    self.cs0.data[idx + 1],
                    self.cs0.data[idx + 2],
                    self.cs0.data[idx + 3],
                ]));
            }
        }
        None
    }

    /// Write a byte to CS0 (`$200000..=$3FFFFF`).
    #[inline]
    pub fn write_cs0(&mut self, offset: u32, val: u8) {
        self.cs0.write8(offset as usize, val);
        self.save_dirty = true;
    }

    /// Read a byte from CS1 (`$800000..=$9FFFFF`).
    #[inline]
    pub fn read_cs1(&self, offset: u32) -> u8 {
        self.cs1.read8(offset as usize)
    }

    /// Write a byte to CS1 (`$800000..=$9FFFFF`).
    #[inline]
    pub fn write_cs1(&mut self, offset: u32, val: u8) {
        self.cs1.write8(offset as usize, val);
        self.save_dirty = true;
    }

    /// Program bytes into chip `chip` (`0` = CS0, `1` = CS1) at `offset`.
    pub fn bios_flash_write(&mut self, chip: u8, offset: usize, bytes: &[u8]) {
        match chip {
            0 => self.cs0.program_bytes(offset, bytes),
            1 => self.cs1.program_bytes(offset, bytes),
            _ => {}
        }
        self.save_dirty = true;
    }

    /// Erase block `block` on chip `chip` (`0` = CS0, `1` = CS1).
    pub fn bios_flash_erase_block(&mut self, chip: u8, block: usize) -> bool {
        let ok = match chip {
            0 => self.cs0.erase_block_by_index(block),
            1 => self.cs1.erase_block_by_index(block),
            _ => false,
        };
        if ok {
            self.save_dirty = true;
        }
        ok
    }

    /// Erase all blocks on chip `chip` (`0` = CS0, `1` = CS1).
    pub fn bios_flash_erase_all(&mut self, chip: u8) {
        match chip {
            0 => self.cs0.erase_all(),
            1 => self.cs1.erase_all(),
            _ => {}
        }
        self.save_dirty = true;
    }

    /// Immutable view of the current `NGPF` save overlay (kept up to date after
    /// each frame and Flash write).
    #[inline]
    pub fn save_data_ref(&self) -> &[u8] {
        &self.save_cache
    }

    /// Refresh the cached `NGPF` save overlay if Flash memory was modified.
    #[inline]
    pub fn flush_save_cache(&mut self) {
        if self.save_dirty {
            self.rebuild_save_cache();
        }
    }

    /// Serialize modified Flash pages into the compact `NGPF` overlay format.
    /// Returns an empty slice if no Flash bytes differ from the ROM image.
    pub fn save_data(&mut self) -> &[u8] {
        self.flush_save_cache();
        &self.save_cache
    }

    /// Rebuild `save_cache` from dirty Flash pages.
    fn rebuild_save_cache(&mut self) {
        self.save_cache.clear();
        let mut pages: Vec<(u8, u32, &[u8])> = Vec::new();
        for (idx, data) in self.cs0.dirty_pages() {
            pages.push((0, idx, data));
        }
        for (idx, data) in self.cs1.dirty_pages() {
            pages.push((1, idx, data));
        }
        if !pages.is_empty() {
            self.save_cache.extend_from_slice(SAVE_MAGIC);
            self.save_cache.extend_from_slice(&1u16.to_le_bytes()); // version 1
            self.save_cache.extend_from_slice(&(pages.len() as u16).to_le_bytes());
            for (chip, page_idx, data) in pages {
                self.save_cache.push(chip);
                self.save_cache.extend_from_slice(&page_idx.to_le_bytes());
                self.save_cache.extend_from_slice(data);
            }
        }
        self.save_dirty = false;
    }

    /// Load a previously saved `NGPF` Flash overlay (silently ignores corrupt
    /// or incompatible overlays so a damaged save never panics).
    pub fn load_save(&mut self, saved: &[u8]) {
        self.cs0.reset_to_rom();
        self.cs1.reset_to_rom();
        if saved.len() < 8 || &saved[0..4] != SAVE_MAGIC {
            self.save_cache.clear();
            self.save_dirty = false;
            return;
        }
        let version = u16::from_le_bytes([saved[4], saved[5]]);
        if version != 1 {
            return;
        }
        let count = usize::from(u16::from_le_bytes([saved[6], saved[7]]));
        let entry_len = 1 + 4 + SAVE_PAGE_SIZE;
        if saved.len() < 8 + count * entry_len {
            return;
        }
        let mut pos = 8;
        for _ in 0..count {
            let chip = saved[pos];
            let page_idx = u32::from_le_bytes([
                saved[pos + 1],
                saved[pos + 2],
                saved[pos + 3],
                saved[pos + 4],
            ]);
            let data = &saved[pos + 5..pos + 5 + SAVE_PAGE_SIZE];
            match chip {
                0 => self.cs0.apply_page(page_idx, data),
                1 => self.cs1.apply_page(page_idx, data),
                _ => {}
            }
            pos += entry_len;
        }
        self.save_dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_rom(size: usize, color: bool) -> Vec<u8> {
        let mut rom = vec![0xFFu8; size];
        rom[0..28].copy_from_slice(b"COPYRIGHT BY SNK CORPORATION");
        rom[0x1C..0x20].copy_from_slice(&0x0020_0040u32.to_le_bytes());
        rom[0x20..0x22].copy_from_slice(&0x0042u16.to_le_bytes());
        rom[0x22] = 0x01;
        rom[0x23] = if color { 0x10 } else { 0x00 };
        rom[0x24..0x30].copy_from_slice(b"TEST GAME   ");
        rom
    }

    #[test]
    fn header_parses_entry_point_title_and_color_flag() {
        let rom = make_test_rom(512 * 1024, true);
        let cart = Cartridge::load(&rom).unwrap();
        assert_eq!(cart.header.entry_point, 0x0020_0040);
        assert_eq!(cart.header.software_id, 0x0042);
        assert_eq!(cart.header.title, "TEST GAME");
        assert!(cart.header.is_color);
        assert!(!cart.cs1.is_present());
    }

    #[test]
    fn jedec_flash_id_program_erase_and_save_overlay_round_trip() {
        let rom = make_test_rom(512 * 1024, true);
        let mut cart = Cartridge::load(&rom).unwrap();

        // Enter auto-select mode and verify Toshiba 4 Mbit ID
        cart.write_cs0(0x5555, 0xAA);
        cart.write_cs0(0x2AAA, 0x55);
        cart.write_cs0(0x5555, 0x90);
        assert_eq!(cart.read_cs0(0), 0x98);
        assert_eq!(cart.read_cs0(1), 0xAB);
        cart.write_cs0(0, 0xF0);

        // Program a byte at offset 0x70000 (currently 0xFF)
        cart.write_cs0(0x5555, 0xAA);
        cart.write_cs0(0x2AAA, 0x55);
        cart.write_cs0(0x5555, 0xA0);
        cart.write_cs0(0x70000, 0x5A);
        assert_eq!(cart.read_cs0(0x70000), 0x5A);

        // Export save overlay and reload into fresh cartridge
        let saved = cart.save_data().to_vec();
        assert!(!saved.is_empty());
        let mut cart2 = Cartridge::load(&rom).unwrap();
        assert_eq!(cart2.read_cs0(0x70000), 0xFF);
        cart2.load_save(&saved);
        assert_eq!(cart2.read_cs0(0x70000), 0x5A);

        // Sector erase clears 0x70000 back to 0xFF
        cart2.write_cs0(0x5555, 0xAA);
        cart2.write_cs0(0x2AAA, 0x55);
        cart2.write_cs0(0x5555, 0x80);
        cart2.write_cs0(0x5555, 0xAA);
        cart2.write_cs0(0x2AAA, 0x55);
        cart2.write_cs0(0x70000, 0x30);
        assert_eq!(cart2.read_cs0(0x70000), 0xFF);
    }

    #[test]
    fn four_mib_rom_populates_both_cs0_and_cs1() {
        let mut rom = make_test_rom(4 * 1024 * 1024, true);
        rom[CS_WINDOW + 0x10] = 0x77;
        let cart = Cartridge::load(&rom).unwrap();
        assert!(cart.cs1.is_present());
        assert_eq!(cart.read_cs1(0x10), 0x77);
    }
}
