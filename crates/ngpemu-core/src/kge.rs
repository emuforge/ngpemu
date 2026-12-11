//! K1GE (monochrome Neo Geo Pocket) and K2GE (Neo Geo Pocket Color) display
//! controller.
//!
//! Resolution: `160 × 152` pixels, `199` scanlines per frame (`0..152` active
//! display, `152..199` VBlank), `515` TLCS-900/H clock cycles per scanline
//! (`102,485` cycles/frame, ~59.95 Hz at 6.144 MHz).
//!
//! Implemented from public Neo Geo Pocket / Color K1GE & K2GE hardware notes.

/// Visible screen width in pixels.
pub const SCREEN_WIDTH: usize = 160;
/// Visible screen height in pixels.
pub const SCREEN_HEIGHT: usize = 152;
/// Total scanlines per frame (152 active + 47 VBlank).
pub const SCANLINES_PER_FRAME: u16 = 199;
/// TLCS-900/H clock cycles per scanline.
pub const CYCLES_PER_SCANLINE: u32 = 515;
/// TLCS-900/H clock cycles per full frame (`199 * 515 = 102,485`).
pub const CYCLES_PER_FRAME: u32 = (SCANLINES_PER_FRAME as u32) * CYCLES_PER_SCANLINE;
/// Exact frame rate (`6,144,000 / 102,485 ≈ 59.9502 Hz`).
pub const FRAME_RATE: f64 = 6_144_000.0 / (CYCLES_PER_FRAME as f64);

/// Selectable 8-shade palettes for monochrome K1GE mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum MonoPalette {
    /// Neutral grayscale (original NGP reflective LCD look).
    #[default]
    Grayscale = 0,
    /// Warm crimson-tinted palette (NGPC "Red" mono preset).
    Red = 1,
    /// Cool green-tinted palette (NGPC "Green" mono preset).
    Green = 2,
    /// Cool blue-tinted palette (NGPC "Blue" mono preset).
    Blue = 3,
    /// Warm amber monochrome LCD palette.
    Amber = 4,
    /// Classic reflective olive-green monochrome LCD palette.
    Olive = 5,
}

impl MonoPalette {
    /// Decode from a setting index.
    pub const fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::Red,
            2 => Self::Green,
            3 => Self::Blue,
            4 => Self::Amber,
            5 => Self::Olive,
            _ => Self::Grayscale,
        }
    }

    /// Map a 3-bit K1GE grayscale shade (`0` = lightest, `7` = darkest) to 12-bit `0x0BGR`.
    pub const fn shade_to_bgr12(self, shade: u8) -> u16 {
        // K1GE shades: 0 = brightest (white), 7 = darkest (black).
        let level = (7 - (shade & 7)) as u16;
        let v = (level * 15) / 7;
        match self {
            Self::Grayscale => (v << 8) | (v << 4) | v,
            Self::Red => {
                let r = v;
                let g = (v * 10) / 15;
                let b = (v * 9) / 15;
                (b << 8) | (g << 4) | r
            }
            Self::Green => {
                let r = (v * 10) / 15;
                let g = v;
                let b = (v * 10) / 15;
                (b << 8) | (g << 4) | r
            }
            Self::Blue => {
                let r = (v * 9) / 15;
                let g = (v * 11) / 15;
                let b = v;
                (b << 8) | (g << 4) | r
            }
            Self::Amber => {
                let r = v;
                let g = (v * 11) / 15;
                let b = (v * 3) / 15;
                (b << 8) | (g << 4) | r
            }
            Self::Olive => {
                let r = (v * 11) / 15;
                let g = (v * 13) / 15;
                let b = (v * 5) / 15;
                (b << 8) | (g << 4) | r
            }
        }
    }

    /// Precomputed 8-shade lookup table (`0..=7`) for fast K1GE scanline rendering.
    #[inline]
    pub const fn shade_lut(self) -> [u16; 8] {
        [
            self.shade_to_bgr12(0),
            self.shade_to_bgr12(1),
            self.shade_to_bgr12(2),
            self.shade_to_bgr12(3),
            self.shade_to_bgr12(4),
            self.shade_to_bgr12(5),
            self.shade_to_bgr12(6),
            self.shade_to_bgr12(7),
        ]
    }
}

/// Precomputed 12-bit `0x0BGR` to 32-bit `RGBA8888` lookup table.
const BGR12_TO_RGBA: [[u8; 4]; 4096] = {
    let mut table = [[0u8; 4]; 4096];
    let mut c = 0usize;
    while c < 4096 {
        let r = (c & 0x0F) as u8;
        let g = ((c >> 4) & 0x0F) as u8;
        let b = ((c >> 8) & 0x0F) as u8;
        table[c] = [(r << 4) | r, (g << 4) | g, (b << 4) | b, 0xFF];
        c += 1;
    }
    table
};

/// Pre-resolved OAM sprite entry rebuilt lazily whenever OAM or sprite scroll
/// registers (`$8020`, `$8021`, `$8800..$88FF`, `$8C00..$8C3F`) change.
#[derive(Clone, Copy, Debug, Default)]
struct CachedSprite {
    draw_x: u8,
    draw_y: u8,
    sp_prio: u8,
    hflip: bool,
    vflip: bool,
    tile_id: u16,
    k2_pal_off: u16,
    k1_pal_off: u16,
}

/// Convert a 12-bit K2GE color (`0x0BGR`, 4 bits per channel) into `(R, G, B)` 8-bit.
#[inline]
pub const fn bgr12_to_rgb8(c: u16) -> [u8; 3] {
    let r = (c & 0x0F) as u8;
    let g = ((c >> 4) & 0x0F) as u8;
    let b = ((c >> 8) & 0x0F) as u8;
    [(r << 4) | r, (g << 4) | g, (b << 4) | b]
}

/// K1GE / K2GE video display processor state.
#[derive(Clone, Debug)]
pub struct Kge {
    /// Complete 16 KiB KGE address window (`$008000..=$00BFFF`).
    pub vram: Vec<u8>,
    /// True when the console hardware is a Neo Geo Pocket Color (K2GE).
    pub is_color_hw: bool,
    /// Selected monochrome display palette for K1GE mode.
    pub mono_palette: MonoPalette,
    /// Current scanline (`0..=198`).
    pub scanline: u16,
    /// Cycle counter within the current scanline (`0..515`).
    pub line_cycles: u32,
    /// True during VBlank (`scanline >= 152`).
    pub in_vblank: bool,
    /// Character-over flag latched if >64 sprites or overflow on a scanline.
    pub char_over: bool,
    /// Rendered 12-bit RGB framebuffer (`160 × 152` `0x0BGR` values).
    pub framebuffer: Vec<u16>,
    /// True when cached sprite coordinates/bitmasks must be rebuilt before rendering.
    sprites_dirty: bool,
    /// Pre-resolved OAM entries (`0..64`).
    cached_sprites: [CachedSprite; 64],
    /// Per-scanline 64-bit bitmask of visible sprites overlapping scanline `y`.
    scanline_sprite_mask: [u64; SCREEN_HEIGHT],
}

/// Events signaled by `Kge::tick` at scanline boundaries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KgeEvents {
    /// True when a visible scanline completed (HBlank / Timer 0 `TI0` pulse).
    pub hblank: bool,
    /// True when HBlank IRQ should fire (`$8000` bit 6 set).
    pub hblank_irq: bool,
    /// True when VBlank began (`scanline == 152`) and `$8000` bit 7 is set.
    pub vblank_irq: bool,
    /// True when the frame finished (wrapped from scanline 198 to 0).
    pub frame_complete: bool,
}

impl Kge {
    /// Create a freshly initialized K1GE / K2GE video processor.
    pub fn new(is_color_hw: bool) -> Self {
        let mut kge = Self {
            vram: vec![0; 0x4000],
            is_color_hw,
            mono_palette: MonoPalette::default(),
            scanline: 0,
            line_cycles: 0,
            in_vblank: false,
            char_over: false,
            framebuffer: vec![0x0FFF; SCREEN_WIDTH * SCREEN_HEIGHT],
            sprites_dirty: true,
            cached_sprites: [CachedSprite::default(); 64],
            scanline_sprite_mask: [0u64; SCREEN_HEIGHT],
        };
        kge.reset_registers();
        kge
    }

    /// Initialize power-on / post-BIOS default KGE registers.
    pub fn reset_registers(&mut self) {
        self.vram.fill(0);
        // Interrupt control: VBlank enabled by default after BIOS boot.
        self.vram[0x0000] = 0x80;
        // Full-screen display window (0, 0, 160, 152).
        self.vram[0x0002] = 0x00;
        self.vram[0x0003] = 0x00;
        self.vram[0x0004] = SCREEN_WIDTH as u8;
        self.vram[0x0005] = SCREEN_HEIGHT as u8;
        // Frame rate register ($8006) = 0xC6 (198 = max scanline).
        self.vram[0x0006] = 0xC6;
        // K2GE mode select ($87E2): 0x00 = Color (K2GE), 0x80 = Monochrome (K1GE).
        self.vram[0x07E2] = if self.is_color_hw { 0x00 } else { 0x80 };
        // Default K1GE monochrome palettes: shades 1, 3, 5, 7 (classic 4-shade ramp).
        for base in [0x0100usize, 0x0104, 0x0108, 0x010C, 0x0110, 0x0114] {
            self.vram[base + 1] = 2;
            self.vram[base + 2] = 5;
            self.vram[base + 3] = 7;
        }
        // Default K2GE palette 0 for sprites/scrolls so BIOS-only screens are visible.
        for base in [0x0200usize, 0x0280, 0x0300] {
            self.write_vram16(base, 0x0FFF);
            self.write_vram16(base + 2, 0x0AAA);
            self.write_vram16(base + 4, 0x0555);
            self.write_vram16(base + 6, 0x0000);
        }
        self.scanline = 0;
        self.line_cycles = 0;
        self.in_vblank = false;
        self.char_over = false;
        self.framebuffer.fill(0x0FFF);
        self.sprites_dirty = true;
    }

    /// Mark cached sprite positions and per-scanline visibility masks dirty
    /// (called after loading a savestate).
    #[inline]
    pub fn invalidate_sprite_cache(&mut self) {
        self.sprites_dirty = true;
    }

    #[cold]
    fn rebuild_sprite_cache(&mut self) {
        self.sprites_dirty = false;
        self.scanline_sprite_mask.fill(0);
        let vram: &[u8; 0x4000] = self.vram.as_slice().try_into().expect("KGE VRAM is 16 KiB");
        let po_x = vram[0x0020];
        let po_y = vram[0x0021];
        let mut chain_x = 0u8;
        let mut chain_y = 0u8;

        for i in 0..64usize {
            let base = 0x0800 + i * 4;
            let tile_lo = vram[base];
            let attr = vram[base + 1];
            let raw_x = vram[base + 2];
            let raw_y = vram[base + 3];

            let h_chain = (attr & 0x04) != 0;
            let v_chain = (attr & 0x02) != 0;
            let sx = if h_chain { chain_x.wrapping_add(raw_x) } else { raw_x };
            let sy = if v_chain { chain_y.wrapping_add(raw_y) } else { raw_y };
            chain_x = sx;
            chain_y = sy;

            let prio_bits = (attr >> 3) & 0x03;
            if prio_bits == 0 {
                continue;
            }
            let sp_prio = match prio_bits {
                1 => 1u8,
                2 => 3u8,
                _ => 5u8,
            };
            let draw_x = sx.wrapping_add(po_x);
            let draw_y = sy.wrapping_add(po_y);
            let tile_id = u16::from(tile_lo) | (u16::from(attr & 0x01) << 8);
            let k2_pal_off = 0x0200 + u16::from(vram[0x0C00 + i] & 0x0F) * 8;
            let k1_pal_off = 0x0100 + u16::from((attr >> 5) & 0x01) * 4;

            self.cached_sprites[i] = CachedSprite {
                draw_x,
                draw_y,
                sp_prio,
                hflip: (attr & 0x80) != 0,
                vflip: (attr & 0x40) != 0,
                tile_id,
                k2_pal_off,
                k1_pal_off,
            };

            let bit = 1u64 << i;
            for dy in 0..8u8 {
                let y = usize::from(draw_y.wrapping_add(dy));
                if y < SCREEN_HEIGHT {
                    self.scanline_sprite_mask[y] |= bit;
                }
            }
        }
    }

    #[inline]
    fn write_vram16(&mut self, offset: usize, val: u16) {
        self.vram[offset] = val as u8;
        self.vram[offset + 1] = (val >> 8) as u8;
    }

    /// True if currently operating in K2GE 12-bit color mode.
    #[inline]
    pub fn is_color_mode(&self) -> bool {
        self.is_color_hw && (self.vram[0x07E2] & 0x80) == 0
    }

    /// Read a byte from `$008000..=$00BFFF` (`offset = addr - 0x8000`).
    #[inline]
    pub fn read8(&self, offset: usize) -> u8 {
        let off = offset & 0x3FFF;
        match off {
            0x0006 => 0xC6,
            0x0008 => ((self.line_cycles >> 2) as u8).min(0x80),
            0x0009 => self.scanline as u8,
            0x0010 => {
                let mut st = 0u8;
                if self.in_vblank {
                    st |= 0x40;
                }
                if self.char_over {
                    st |= 0x80;
                }
                st
            }
            0x07E2 => {
                if self.is_color_hw {
                    self.vram[0x07E2]
                } else {
                    0x80
                }
            }
            _ => self.vram[off],
        }
    }

    /// Write a byte to `$008000..=$00BFFF` (`offset = addr - 0x8000`).
    #[inline]
    pub fn write8(&mut self, offset: usize, val: u8) {
        let off = offset & 0x3FFF;
        match off {
            // Read-only raster/status registers
            0x0006 | 0x0008 | 0x0009 | 0x0010 => {}
            0x07E2 => {
                if self.is_color_hw {
                    self.vram[0x07E2] = val & 0x80;
                }
            }
            _ => {
                self.vram[off] = val;
                if matches!(off, 0x0020 | 0x0021 | 0x0800..=0x08FF | 0x0C00..=0x0C3F) {
                    self.sprites_dirty = true;
                }
            }
        }
    }

    /// Advance the KGE by `cycles` TLCS-900/H clock cycles.
    #[inline]
    pub fn tick(&mut self, cycles: u32) -> KgeEvents {
        self.line_cycles += cycles;
        if self.line_cycles < CYCLES_PER_SCANLINE {
            return KgeEvents::default();
        }
        self.tick_slow()
    }

    /// Process any scanline boundary crossed after `line_cycles` was incremented directly.
    #[inline]
    pub fn check_scanline(&mut self) -> KgeEvents {
        if self.line_cycles < CYCLES_PER_SCANLINE {
            return KgeEvents::default();
        }
        self.tick_slow()
    }

    #[cold]
    fn tick_slow(&mut self) -> KgeEvents {
        let mut events = KgeEvents::default();
        while self.line_cycles >= CYCLES_PER_SCANLINE {
            self.line_cycles -= CYCLES_PER_SCANLINE;
            if (self.scanline as usize) < SCREEN_HEIGHT {
                self.render_scanline(self.scanline as usize);
                events.hblank = true;
                if (self.vram[0x0000] & 0x40) != 0 {
                    events.hblank_irq = true;
                }
            }
            self.scanline += 1;
            if self.scanline == SCREEN_HEIGHT as u16 {
                self.in_vblank = true;
                if (self.vram[0x0000] & 0x80) != 0 {
                    events.vblank_irq = true;
                }
            } else if self.scanline >= SCANLINES_PER_FRAME {
                self.scanline = 0;
                self.in_vblank = false;
                self.char_over = false;
                events.frame_complete = true;
            }
        }
        events
    }

    /// Render a single visible scanline `y` (`0..152`) into `self.framebuffer`.
    pub fn render_scanline(&mut self, y: usize) {
        if self.sprites_dirty {
            self.rebuild_sprite_cache();
        }
        let vram: &[u8; 0x4000] = self.vram.as_slice().try_into().expect("KGE VRAM is 16 KiB");
        let color_mode = self.is_color_hw && (vram[0x07E2] & 0x80) == 0;
        let mono_lut = self.mono_palette.shade_lut();
        let row_start = y * SCREEN_WIDTH;

        let win_x = usize::from(vram[0x0002]);
        let win_y = usize::from(vram[0x0003]);
        let win_w = usize::from(vram[0x0004]);
        let win_h = usize::from(vram[0x0005]);
        let ctrl_2d = vram[0x0012];
        let invert = (ctrl_2d & 0x80) != 0;
        let oow_idx = usize::from(ctrl_2d & 0x07);

        let oow_color = if color_mode {
            let o = 0x03F0 + oow_idx * 2;
            u16::from_le_bytes([vram[o], vram[o + 1]]) & 0x0FFF
        } else {
            mono_lut[oow_idx]
        };

        // Out-of-window vertically? Fill entire line with OOWC.
        if y < win_y || y >= win_y.saturating_add(win_h) {
            let fill = if invert { !oow_color & 0x0FFF } else { oow_color };
            self.framebuffer[row_start..row_start + SCREEN_WIDTH].fill(fill);
            return;
        }

        // Background color inside window.
        let bg_color = if color_mode {
            let bgc = vram[0x0118];
            if (bgc & 0xC0) == 0x80 {
                let o = 0x03E0 + usize::from(bgc & 0x07) * 2;
                u16::from_le_bytes([vram[o], vram[o + 1]]) & 0x0FFF
            } else {
                0x0FFF
            }
        } else {
            let bgc = vram[0x0100];
            if (bgc & 0xC0) == 0x80 { mono_lut[usize::from(bgc & 0x07)] } else { mono_lut[0] }
        };

        // Depth priority buffer per pixel:
        // 0 = background, 1 = sprite prio 1, 2 = back scroll, 3 = sprite prio 2,
        // 4 = front scroll, 5 = sprite prio 3.
        let mut line_col = [bg_color; SCREEN_WIDTH];
        let mut line_prio = [0u8; SCREEN_WIDTH];

        let plane2_front = (vram[0x0030] & 0x80) != 0;
        let s1_x = usize::from(vram[0x0032]);
        let s1_y = usize::from(vram[0x0033]);
        let s2_x = usize::from(vram[0x0034]);
        let s2_y = usize::from(vram[0x0035]);

        // Draw back scroll plane (priority 2) then front scroll plane (priority 4).
        let (back_plane, front_plane) =
            if plane2_front { (0usize, 1usize) } else { (1usize, 0usize) };
        for (plane_idx, prio) in [(back_plane, 2u8), (front_plane, 4u8)] {
            let (map_base, sx, sy, k2_pal_base, k1_pal_base) = if plane_idx == 0 {
                (0x1000usize, s1_x, s1_y, 0x0280usize, 0x0108usize)
            } else {
                (0x1800usize, s2_x, s2_y, 0x0300usize, 0x0110usize)
            };
            let py = (y + sy) & 0xFF;
            let ty_row = map_base + ((py >> 3) << 6);
            let fine_y = py & 7;

            let mut x = 0usize;
            while x < SCREEN_WIDTH {
                let px = (x + sx) & 0xFF;
                let tx = px >> 3;
                let start_fine = px & 7;
                let count = (8 - start_fine).min(SCREEN_WIDTH - x);
                let entry_off = ty_row + (tx << 1);
                let lo = vram[entry_off];
                let hi = vram[entry_off + 1];
                let tile_id = usize::from(lo) | (usize::from(hi & 0x01) << 8);
                let vflip = (hi & 0x40) != 0;
                let row_in_tile = if vflip { 7 - fine_y } else { fine_y };
                let tile_off = 0x2000 + (tile_id << 4) + (row_in_tile << 1);
                let word = u16::from_le_bytes([vram[tile_off], vram[tile_off + 1]]);
                if word != 0 {
                    let pal = if color_mode {
                        let po = k2_pal_base + (usize::from((hi >> 1) & 0x0F) << 3);
                        [
                            0u16,
                            u16::from_le_bytes([vram[po + 2], vram[po + 3]]) & 0x0FFF,
                            u16::from_le_bytes([vram[po + 4], vram[po + 5]]) & 0x0FFF,
                            u16::from_le_bytes([vram[po + 6], vram[po + 7]]) & 0x0FFF,
                        ]
                    } else {
                        let po = k1_pal_base + (usize::from((hi >> 5) & 0x01) << 2);
                        [
                            0u16,
                            mono_lut[usize::from(vram[po + 1] & 7)],
                            mono_lut[usize::from(vram[po + 2] & 7)],
                            mono_lut[usize::from(vram[po + 3] & 7)],
                        ]
                    };
                    let hflip = (hi & 0x80) != 0;
                    if !hflip {
                        let mut shift = 14 - (start_fine << 1);
                        for k in 0..count {
                            let c_idx = ((word >> shift) & 0x03) as usize;
                            if c_idx != 0 {
                                line_col[x + k] = pal[c_idx];
                                line_prio[x + k] = prio;
                            }
                            shift = shift.wrapping_sub(2);
                        }
                    } else {
                        let mut shift = start_fine << 1;
                        for k in 0..count {
                            let c_idx = ((word >> shift) & 0x03) as usize;
                            if c_idx != 0 {
                                line_col[x + k] = pal[c_idx];
                                line_prio[x + k] = prio;
                            }
                            shift += 2;
                        }
                    }
                }
                x += count;
            }
        }

        // Draw only sprites overlapping scanline `y` (lower sprite index wins).
        let mut mask = self.scanline_sprite_mask[y];
        if mask != 0 {
            let mut sprite_drawn = [false; SCREEN_WIDTH];
            let y_u8 = y as u8;
            while mask != 0 {
                let i = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let sp = self.cached_sprites[i];
                let dy = usize::from(y_u8.wrapping_sub(sp.draw_y));
                let row_in_tile = if sp.vflip { 7 - dy } else { dy };
                let tile_off = 0x2000 + (usize::from(sp.tile_id) << 4) + (row_in_tile << 1);
                let word = u16::from_le_bytes([vram[tile_off], vram[tile_off + 1]]);
                if word == 0 {
                    continue;
                }
                let pal = if color_mode {
                    let po = usize::from(sp.k2_pal_off);
                    [
                        0u16,
                        u16::from_le_bytes([vram[po + 2], vram[po + 3]]) & 0x0FFF,
                        u16::from_le_bytes([vram[po + 4], vram[po + 5]]) & 0x0FFF,
                        u16::from_le_bytes([vram[po + 6], vram[po + 7]]) & 0x0FFF,
                    ]
                } else {
                    let po = usize::from(sp.k1_pal_off);
                    [
                        0u16,
                        mono_lut[usize::from(vram[po + 1] & 7)],
                        mono_lut[usize::from(vram[po + 2] & 7)],
                        mono_lut[usize::from(vram[po + 3] & 7)],
                    ]
                };
                let sp_prio = sp.sp_prio;
                let draw_x = sp.draw_x;
                if usize::from(draw_x) <= SCREEN_WIDTH - 8 {
                    let sx0 = usize::from(draw_x);
                    if !sp.hflip {
                        let mut shift = 14usize;
                        for px in 0..8usize {
                            let c_idx = ((word >> shift) & 0x03) as usize;
                            shift = shift.wrapping_sub(2);
                            if c_idx != 0 {
                                let screen_x = sx0 + px;
                                if !sprite_drawn[screen_x] {
                                    sprite_drawn[screen_x] = true;
                                    if sp_prio > line_prio[screen_x] {
                                        line_col[screen_x] = pal[c_idx];
                                        line_prio[screen_x] = sp_prio;
                                    }
                                }
                            }
                        }
                    } else {
                        let mut shift = 0usize;
                        for px in 0..8usize {
                            let c_idx = ((word >> shift) & 0x03) as usize;
                            shift += 2;
                            if c_idx != 0 {
                                let screen_x = sx0 + px;
                                if !sprite_drawn[screen_x] {
                                    sprite_drawn[screen_x] = true;
                                    if sp_prio > line_prio[screen_x] {
                                        line_col[screen_x] = pal[c_idx];
                                        line_prio[screen_x] = sp_prio;
                                    }
                                }
                            }
                        }
                    }
                } else {
                    for px in 0..8usize {
                        let screen_x = usize::from(draw_x.wrapping_add(px as u8));
                        if screen_x >= SCREEN_WIDTH || sprite_drawn[screen_x] {
                            continue;
                        }
                        let col_in_tile = if sp.hflip { 7 - px } else { px };
                        let c_idx = ((word >> (14 - (col_in_tile << 1))) & 0x03) as usize;
                        if c_idx == 0 {
                            continue;
                        }
                        sprite_drawn[screen_x] = true;
                        if sp_prio > line_prio[screen_x] {
                            line_col[screen_x] = pal[c_idx];
                            line_prio[screen_x] = sp_prio;
                        }
                    }
                }
            }
        }

        // Apply horizontal window clipping and optional negative/invert flag.
        let win_x_end = win_x.saturating_add(win_w);
        let row = &mut self.framebuffer[row_start..row_start + SCREEN_WIDTH];
        if win_x == 0 && win_x_end >= SCREEN_WIDTH && !invert {
            row.copy_from_slice(&line_col);
        } else {
            for x in 0..SCREEN_WIDTH {
                let c = if x < win_x || x >= win_x_end { oow_color } else { line_col[x] };
                row[x] = if invert { !c & 0x0FFF } else { c };
            }
        }
    }

    /// Write the current `160 × 152` framebuffer as packed RGBA8888 into `out`.
    pub fn write_rgba(&self, out: &mut [u8]) {
        for (&bgr, dst) in self.framebuffer.iter().zip(out.as_chunks_mut::<4>().0.iter_mut()) {
            *dst = BGR12_TO_RGBA[usize::from(bgr & 0x0FFF)];
        }
    }

    /// Return the current `160 × 152` framebuffer as packed RGB888.
    pub fn picture_rgb(&self) -> Vec<u8> {
        let mut rgb = Vec::with_capacity(SCREEN_WIDTH * SCREEN_HEIGHT * 3);
        for &bgr in &self.framebuffer {
            rgb.extend_from_slice(&bgr12_to_rgb8(bgr));
        }
        rgb
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn k2ge_renders_scroll_tile_and_chained_sprite_with_priority() {
        let mut kge = Kge::new(true);
        // Set K2GE BG color palette 0 to dark blue (0x0800) and enable BG ($8118 = 0x80)
        kge.write8(0x03E0, 0x00);
        kge.write8(0x03E1, 0x08);
        kge.write8(0x0118, 0x80);

        // Tile 1, row 0: all pixels color index 1 -> 0b01_01_01_01_01_01_01_01 = 0x5555
        kge.write8(0x2010, 0x55);
        kge.write8(0x2011, 0x55);
        // Scroll 1 palette 0, color 1 = bright green (0x00F0)
        kge.write8(0x0282, 0xF0);
        kge.write8(0x0283, 0x00);
        // Place tile 1 at Scroll 1 (0, 0)
        kge.write8(0x1000, 0x01);
        kge.write8(0x1001, 0x00);

        // Sprite 0 at (4, 0), priority 3 (in front), tile 1, color 1 = red (0x000F)
        kge.write8(0x0202, 0x0F);
        kge.write8(0x0203, 0x00);
        kge.write8(0x0800, 0x01); // tile 1
        kge.write8(0x0801, 0x18); // priority 3
        kge.write8(0x0802, 0x04); // x = 4
        kge.write8(0x0803, 0x00); // y = 0

        // Sprite 1 chained (+8 in X -> x = 12)
        kge.write8(0x0804, 0x01);
        kge.write8(0x0805, 0x1C); // priority 3 + H-chain
        kge.write8(0x0806, 0x08);
        kge.write8(0x0807, 0x00);

        kge.render_scanline(0);
        // Pixels 0..4: scroll green (0x00F0)
        assert_eq!(kge.framebuffer[0], 0x00F0);
        assert_eq!(kge.framebuffer[3], 0x00F0);
        // Pixels 4..20: sprite 0 + chained sprite 1 red (0x000F)
        assert_eq!(kge.framebuffer[4], 0x000F);
        assert_eq!(kge.framebuffer[12], 0x000F);
        // Pixel 25: background blue (0x0800)
        assert_eq!(kge.framebuffer[25], 0x0800);
    }

    #[test]
    fn kge_frame_timing_triggers_hblank_vblank_and_wrap() {
        let mut kge = Kge::new(true);
        kge.write8(0x0000, 0xC0); // enable HBlank + VBlank IRQ
        let mut hblanks = 0u32;
        let mut vblanks = 0u32;
        let mut frames = 0u32;
        for _ in 0..SCANLINES_PER_FRAME {
            let ev = kge.tick(CYCLES_PER_SCANLINE);
            if ev.hblank_irq {
                hblanks += 1;
            }
            if ev.vblank_irq {
                vblanks += 1;
            }
            if ev.frame_complete {
                frames += 1;
            }
        }
        assert_eq!(hblanks, SCREEN_HEIGHT as u32);
        assert_eq!(vblanks, 1);
        assert_eq!(frames, 1);
        assert_eq!(kge.scanline, 0);
        assert!(!kge.in_vblank);
    }
}
