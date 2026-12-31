//! Developer CLI for `ngpemu`: runs Neo Geo Pocket and Neo Geo Pocket Color
//! ROMs headless, checks determinism (`verify`) and savestate reloads
//! (`reload`), times the core (`run` / `core`), inspects hardware state
//! (`diag`), and dumps PPM screenshots (`shot`) or WAV audio (`wav`).
#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use forge_app::files;
use ngpemu_core::{Input, NeoGeoPocket, SCREEN_HEIGHT, SCREEN_WIDTH, button as ngp_btn};

const EXTENSIONS: &[&str] = &["ngp", "ngc", "npc"];

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn write_ppm(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<(), String> {
    let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
    out.extend_from_slice(rgb);
    fs::write(path, out).map_err(|e| format!("write {}: {e}", path.display()))
}

fn write_wav(path: &Path, sample_rate: u32, samples: &[i16]) -> Result<(), String> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let byte_rate = sample_rate * 4;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    fs::write(path, out).map_err(|e| format!("write {}: {e}", path.display()))
}

fn unique_colors(fb: &[u16]) -> usize {
    let mut cols: Vec<u16> = fb.to_vec();
    cols.sort_unstable();
    cols.dedup();
    cols.len()
}

fn script_input(frame: usize) -> Input {
    match frame {
        90..=92 | 210..=212 => Input { bits: ngp_btn::OPTION },
        150..=152 | 270..=272 => Input { bits: ngp_btn::A },
        _ => Input::NONE,
    }
}

fn hash_fb(fb: &[u16]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for &px in fb {
        h ^= u64::from(px as u8);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
        h ^= u64::from((px >> 8) as u8);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn load_console(data: &[u8], firmware_path: Option<&Path>) -> Result<NeoGeoPocket, String> {
    #[cfg_attr(not(feature = "firmware"), allow(unused_mut))]
    let mut ngp = NeoGeoPocket::load(data).map_err(|e| e.to_string())?;
    if let Some(fw_path) = firmware_path {
        #[cfg(feature = "firmware")]
        {
            let bytes = fs::read(fw_path)
                .map_err(|e| format!("read firmware {}: {e}", fw_path.display()))?;
            if !ngp.load_external_bios(&bytes) {
                return Err(format!("invalid 64 KiB BIOS image {}", fw_path.display()));
            }
        }
        #[cfg(not(feature = "firmware"))]
        {
            let _ = fw_path;
            return Err("rebuild ngpemu-dev with --features firmware to use --firmware".into());
        }
    }
    Ok(ngp)
}

fn main() -> ExitCode {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let mut firmware_path: Option<String> = None;
    let mut args = Vec::new();
    let mut i = 0;
    while i < raw_args.len() {
        if raw_args[i] == "--firmware" && i + 1 < raw_args.len() {
            firmware_path = Some(raw_args[i + 1].clone());
            i += 2;
        } else {
            args.push(raw_args[i].clone());
            i += 1;
        }
    }

    let usage = "usage: ngpemu-dev [--firmware PATH] <run|core|verify|reload|shot|wav|diag|state|trace> <rom> [frames] [out]";
    if matches!(args.first().map(String::as_str), Some("-h" | "--help" | "help")) {
        println!("{usage}");
        return ExitCode::SUCCESS;
    }

    if args.len() < 2 {
        eprintln!("{usage}");
        return ExitCode::from(2);
    }

    let cmd = args[0].as_str();
    let rom_path = Path::new(&args[1]);
    let frames: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(180);
    let fw_ref = firmware_path.as_deref().map(Path::new);

    let data = match files::read_game(rom_path, EXTENSIONS) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error reading {}: {e}", rom_path.display());
            return ExitCode::FAILURE;
        }
    };

    match cmd {
        "run" => {
            let mut ngp = match load_console(&data, fw_ref) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let t0 = Instant::now();
            let mut pic_hash = 0u64;
            let mut snd_hash = 0u64;
            let mut peak = 0i32;
            for f in 0..frames {
                ngp.run_frame(script_input(f));
                pic_hash ^= hash_fb(&ngp.hw.kge.framebuffer).rotate_left((f % 63) as u32);
                let audio_bytes: Vec<u8> =
                    ngp.audio().iter().flat_map(|s| s.to_le_bytes()).collect();
                snd_hash ^= fnv1a(&audio_bytes).rotate_left((f % 63) as u32);
                for &s in ngp.audio() {
                    peak = peak.max(i32::from(s).abs());
                }
            }
            let us = t0.elapsed().as_secs_f64() * 1e6 / frames.max(1) as f64;
            let colors = unique_colors(&ngp.hw.kge.framebuffer);
            let ram_hash = fnv1a(&ngp.hw.ram);
            println!(
                "ok color={} pc={:06X} sr={:04X} frames={} colors={} k2ge_color={} z80={} peak={} us={:.1} pic={:016x} snd={:016x} ram={:016x}",
                ngp.header().is_color,
                ngp.cpu.pc,
                ngp.cpu.sr,
                frames,
                colors,
                ngp.hw.kge.is_color_mode(),
                ngp.hw.audio.z80_active,
                peak,
                us,
                pic_hash,
                snd_hash,
                ram_hash,
            );
            ExitCode::SUCCESS
        }
        "core" => {
            let mut ngp = match load_console(&data, fw_ref) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let t0 = Instant::now();
            for f in 0..frames {
                ngp.run_frame(script_input(f));
            }
            let us = t0.elapsed().as_secs_f64() * 1e6 / frames.max(1) as f64;
            println!(
                "core frames={} us={:.1} fps={:.1} pic={:016x}",
                frames,
                us,
                1e6 / us.max(0.001),
                hash_fb(&ngp.hw.kge.framebuffer),
            );
            ExitCode::SUCCESS
        }
        "verify" => {
            let mut a = match load_console(&data, fw_ref) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let mut b = match load_console(&data, fw_ref) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            for f in 0..frames {
                let inp = script_input(f);
                a.run_frame(inp);
                b.run_frame(inp);
                if a.hw.kge.framebuffer != b.hw.kge.framebuffer || a.audio() != b.audio() {
                    eprintln!("verify FAILED at frame {f}");
                    return ExitCode::FAILURE;
                }
            }
            println!(
                "verify ok frames={} pic={:016x} ram={:016x}",
                frames,
                hash_fb(&a.hw.kge.framebuffer),
                fnv1a(&a.hw.ram),
            );
            ExitCode::SUCCESS
        }
        "reload" => {
            let mut a = match load_console(&data, fw_ref) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let half = frames / 2;
            for f in 0..half {
                a.run_frame(script_input(f));
            }
            let saved = a.save_state();
            let mut b = match load_console(&data, fw_ref) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            if let Err(e) = b.load_state(&saved) {
                eprintln!("reload FAILED: {e}");
                return ExitCode::FAILURE;
            }
            for f in half..frames {
                let inp = script_input(f);
                a.run_frame(inp);
                b.run_frame(inp);
                if a.hw.kge.framebuffer != b.hw.kge.framebuffer
                    || a.audio() != b.audio()
                    || a.hw.ram != b.hw.ram
                {
                    eprintln!("reload mismatch at frame {f}");
                    return ExitCode::FAILURE;
                }
            }
            println!("reload ok frames={} state_bytes={}", frames, saved.len());
            ExitCode::SUCCESS
        }
        "shot" => {
            let out = Path::new(args.get(3).map(String::as_str).unwrap_or("shot.ppm"));
            let mut ngp = match load_console(&data, fw_ref) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            for f in 0..frames {
                ngp.run_frame(script_input(f));
            }
            let rgb = ngp.picture_rgb();
            if let Err(e) = write_ppm(out, SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32, &rgb) {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
            println!(
                "wrote {} ({}x{}, {} unique colors)",
                out.display(),
                SCREEN_WIDTH,
                SCREEN_HEIGHT,
                unique_colors(&ngp.hw.kge.framebuffer),
            );
            ExitCode::SUCCESS
        }
        "wav" => {
            let out = Path::new(args.get(3).map(String::as_str).unwrap_or("out.wav"));
            let mut ngp = match load_console(&data, fw_ref) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let mut all = Vec::new();
            for f in 0..frames {
                ngp.run_frame(script_input(f));
                all.extend_from_slice(ngp.audio());
            }
            if let Err(e) = write_wav(out, ngp.sound_rate() as u32, &all) {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
            println!("wrote {} ({} stereo frames)", out.display(), all.len() / 2);
            ExitCode::SUCCESS
        }
        "diag" => {
            let mut ngp = match load_console(&data, fw_ref) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            for f in 0..frames {
                ngp.run_frame(script_input(f));
            }
            println!(
                "title={:?} id={:04X} color={}",
                ngp.header().title,
                ngp.header().software_id,
                ngp.header().is_color
            );
            println!(
                "pc={:06X} sr={:04X} xsp={:06X} halted={} cycles={}",
                ngp.cpu.pc,
                ngp.cpu.sr,
                ngp.cpu.xsp(),
                ngp.cpu.halted,
                ngp.cpu.cycles
            );
            println!(
                "kge: ctrl={:02X} win=({},{},{},{}) 2d={:02X} prio={:02X} s1=({},{}) s2=({},{}) bgc={:02X} mode={:02X} colors={}",
                ngp.hw.kge.vram[0x0000],
                ngp.hw.kge.vram[0x0002],
                ngp.hw.kge.vram[0x0003],
                ngp.hw.kge.vram[0x0004],
                ngp.hw.kge.vram[0x0005],
                ngp.hw.kge.vram[0x0012],
                ngp.hw.kge.vram[0x0030],
                ngp.hw.kge.vram[0x0032],
                ngp.hw.kge.vram[0x0033],
                ngp.hw.kge.vram[0x0034],
                ngp.hw.kge.vram[0x0035],
                ngp.hw.kge.vram[0x0118],
                ngp.hw.kge.vram[0x07E2],
                unique_colors(&ngp.hw.kge.framebuffer),
            );
            println!(
                "inte={:02X?} trun={:02X} gear={} z80_active={} dac_active={} bios_calls={:?}",
                ngp.hw.periph.inte,
                ngp.hw.periph.trun,
                ngp.hw.periph.clock_gear,
                ngp.hw.audio.z80_active,
                ngp.hw.audio.dac_active,
                ngp.hw.bios.call_counts,
            );
            println!(
                "audio: z80_pc={:04X} halted={} comm={:02X} periods={:?} n_t2={} volL={:X?} volR={:X?} noise={:02X}",
                ngp.hw.audio.z80.pc,
                ngp.hw.audio.z80.halted,
                ngp.hw.audio.comm_byte,
                ngp.hw.audio.psg.tone_period,
                ngp.hw.audio.psg.noise_tone2_period,
                ngp.hw.audio.psg.vol_left,
                ngp.hw.audio.psg.vol_right,
                ngp.hw.audio.psg.noise_ctrl,
            );
            let vblank_vec = u32::from_le_bytes([
                ngp.hw.ram[0x2FCC],
                ngp.hw.ram[0x2FCD],
                ngp.hw.ram[0x2FCE],
                ngp.hw.ram[0x2FCF],
            ]);
            println!("user_vblank_vec={vblank_vec:06X} unhandled={:06X?}", ngp.cpu.last_unhandled);
            // Print all non-default user RAM vectors ($6FB8..$6FFC)
            for slot in 0..18usize {
                let off = 0x2FB8 + slot * 4;
                let v = u32::from_le_bytes([
                    ngp.hw.ram[off],
                    ngp.hw.ram[off + 1],
                    ngp.hw.ram[off + 2],
                    ngp.hw.ram[off + 3],
                ]);
                if v != 0x00FF_F200 {
                    println!("  ram_vec[${:04X}] = {:06X}", 0x6FB8 + slot * 4, v);
                }
            }
            // Print bytes around PC
            let pc = ngp.cpu.pc;
            let mut bytes = [0u8; 8];
            for (k, b) in bytes.iter_mut().enumerate() {
                *b = ngp.hw.read8(pc.wrapping_add(k as u32));
            }
            println!("  mem[pc..+8] = {:02X?}", bytes);
            ExitCode::SUCCESS
        }
        "state" => {
            let state_path = match args.get(2) {
                Some(p) => Path::new(p),
                None => {
                    eprintln!("usage: ngpemu-dev state <rom> <state_file>");
                    return ExitCode::from(2);
                }
            };
            let mut ngp = match load_console(&data, fw_ref) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let st_bytes = match fs::read(state_path) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("read state error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let slice = if let Some(pos) = st_bytes.windows(8).position(|w| w == b"NGPSTATE") {
                &st_bytes[pos..]
            } else {
                &st_bytes[..]
            };
            if let Err(e) = ngp.load_state(slice) {
                eprintln!("load_state error: {e}");
                return ExitCode::FAILURE;
            }
            println!(
                "frames={} pc={:06X} sr={:04X} xsp={:06X} gear={}",
                ngp.frames,
                ngp.cpu.pc,
                ngp.cpu.sr,
                ngp.cpu.xsp(),
                ngp.hw.periph.clock_gear,
            );
            println!(
                "timers: trun={:02X} t01mod={:02X} t23mod={:02X} treg={:02X?} tcnt={:02X?} inte={:02X?}",
                ngp.hw.periph.trun,
                ngp.hw.periph.t01mod,
                ngp.hw.periph.t23mod,
                ngp.hw.periph.treg,
                ngp.hw.periph.tcnt,
                ngp.hw.periph.inte,
            );
            for (i, d) in ngp.hw.periph.dma.iter().enumerate() {
                println!(
                    "  dma[{i}]: src={:06X} dst={:06X} cnt={} mode={:02X} vec={:02X}",
                    d.src, d.dst, d.count, d.mode, d.start_vec
                );
            }
            for slot in 0..18usize {
                let off = 0x2FB8 + slot * 4;
                let v = u32::from_le_bytes([
                    ngp.hw.ram[off],
                    ngp.hw.ram[off + 1],
                    ngp.hw.ram[off + 2],
                    ngp.hw.ram[off + 3],
                ]);
                if v != 0x00FF_F200 {
                    println!("  ram_vec[${:04X}] = {:06X}", 0x6FB8 + slot * 4, v);
                }
            }
            println!(
                "kge: ctrl={:02X} win=({},{},{},{}) 2d={:02X} prio={:02X} s1=({},{}) s2=({},{}) bgc={:02X} mode={:02X}",
                ngp.hw.kge.vram[0x0000],
                ngp.hw.kge.vram[0x0002],
                ngp.hw.kge.vram[0x0003],
                ngp.hw.kge.vram[0x0004],
                ngp.hw.kge.vram[0x0005],
                ngp.hw.kge.vram[0x0012],
                ngp.hw.kge.vram[0x0030],
                ngp.hw.kge.vram[0x0032],
                ngp.hw.kge.vram[0x0033],
                ngp.hw.kge.vram[0x0034],
                ngp.hw.kge.vram[0x0035],
                ngp.hw.kge.vram[0x0118],
                ngp.hw.kge.vram[0x07E2],
            );
            println!(
                "audio: z80_active={} dac_active={} dac=({:02X},{:02X}) comm={:02X} z80_pc={:04X} halted={} psg_periods={:?} volL={:X?} volR={:X?} noise={:02X}",
                ngp.hw.audio.z80_active,
                ngp.hw.audio.dac_active,
                ngp.hw.audio.dac_left,
                ngp.hw.audio.dac_right,
                ngp.hw.audio.comm_byte,
                ngp.hw.audio.z80.pc,
                ngp.hw.audio.z80.halted,
                ngp.hw.audio.psg.tone_period,
                ngp.hw.audio.psg.vol_left,
                ngp.hw.audio.psg.vol_right,
                ngp.hw.audio.psg.noise_ctrl,
            );
            // Step 1 full frame, logging scanline transitions where scroll/window/bgc/prio change.
            let mut prev_scan = ngp.hw.kge.scanline;
            let mut prev_regs = [0u8; 10];
            let mut rem = ngpemu_core::kge::CYCLES_PER_FRAME;
            let mut t0_irqs = 0u32;
            let mut t3_ovfs = 0u32;
            while rem > 0 {
                let c = ngp.cpu.step(&mut ngp.hw);
                let step_c = c.saturating_mul(ngp.hw.periph.clock_divider()).min(rem);
                rem -= step_c;
                let ev = ngp.hw.kge.tick(step_c);
                if ev.hblank {
                    let fired = ngp.hw.periph.pulse_hblank();
                    if fired[0] {
                        t0_irqs += 1;
                    }
                }
                if ev.vblank_irq {
                    ngp.hw.periph.request_irq(ngpemu_core::timers::IrqSource::VBlank);
                }
                if ngp.hw.periph.tick_timers(step_c) {
                    t3_ovfs += 1;
                    ngp.hw.audio.request_z80_irq();
                }
                ngp.hw.audio.tick(step_c);
                if ngp.hw.audio.take_main_irq() {
                    ngp.hw.periph.request_irq(ngpemu_core::timers::IrqSource::Sound);
                }
                let min_l = ngp.cpu.iff();
                if let Some((src, lvl)) = ngp.hw.periph.highest_pending_irq(min_l)
                    && ngp.cpu.accept_interrupt(&mut ngp.hw, lvl, src.vector_addr()) > 0
                {
                    ngp.hw.periph.clear_irq(src);
                }
                if ngp.hw.kge.scanline != prev_scan {
                    let y = prev_scan;
                    prev_scan = ngp.hw.kge.scanline;
                    let regs = [
                        ngp.hw.kge.vram[0x0002],
                        ngp.hw.kge.vram[0x0003],
                        ngp.hw.kge.vram[0x0004],
                        ngp.hw.kge.vram[0x0005],
                        ngp.hw.kge.vram[0x0030],
                        ngp.hw.kge.vram[0x0032],
                        ngp.hw.kge.vram[0x0033],
                        ngp.hw.kge.vram[0x0034],
                        ngp.hw.kge.vram[0x0035],
                        ngp.hw.kge.vram[0x0118],
                    ];
                    if y == 0 || regs != prev_regs {
                        println!(
                            "  line {:3}: win=({},{},{},{}) prio={:02X} s1=({},{}) s2=({},{}) bgc={:02X}",
                            y,
                            regs[0],
                            regs[1],
                            regs[2],
                            regs[3],
                            regs[4],
                            regs[5],
                            regs[6],
                            regs[7],
                            regs[8],
                            regs[9],
                        );
                        prev_regs = regs;
                    }
                }
            }
            println!("1-frame summary: t0_irqs={t0_irqs} t3_ovfs={t3_ovfs}");
            ExitCode::SUCCESS
        }
        "trace" => {
            let mut ngp = match load_console(&data, fw_ref) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let max_steps = frames.max(1);
            let mut bios_logged = 0usize;
            let mut ring = [(0u32, 0u32, 0u16, 0u8); 32];
            let mut ring_i = 0usize;
            let mut dumped_halt = false;
            for step in 0..max_steps {
                let pc = ngp.cpu.pc;
                let op = ngp.hw.read8(pc);
                ring[ring_i & 31] = (pc, ngp.cpu.xsp(), ngp.cpu.sr, op);
                ring_i += 1;
                if (op == 0xF9 || (0x00FF_F000..0x00FF_F070).contains(&pc)) && bios_logged < 20 {
                    println!(
                        "step={step} BIOS pc={pc:06X} op={op:02X} RW3={:02X} RA3={:02X} RB3={:02X} RC3={:02X} RD3={:02X} RE3={:02X} XWA3={:08X} XBC3={:08X} XDE3={:08X} XHL3={:08X} SP={:06X}",
                        ngp.cpu.read_r8_ext(0x31),
                        ngp.cpu.read_r8_ext(0x30),
                        ngp.cpu.read_r8_ext(0x35),
                        ngp.cpu.read_r8_ext(0x34),
                        ngp.cpu.read_r8_ext(0x39),
                        ngp.cpu.read_r8_ext(0x38),
                        ngp.cpu.read_r32_ext(0x30),
                        ngp.cpu.read_r32_ext(0x34),
                        ngp.cpu.read_r32_ext(0x38),
                        ngp.cpu.read_r32_ext(0x3C),
                        ngp.cpu.xsp(),
                    );
                    bios_logged += 1;
                }
                let was_halted = ngp.cpu.halted;
                let prev_unhandled = ngp.cpu.last_unhandled;
                let c = ngp.cpu.step(&mut ngp.hw);
                if !dumped_halt
                    && ((!was_halted && ngp.cpu.halted)
                        || ngp.cpu.last_unhandled != prev_unhandled
                        || (ngp.cpu.pc < 0x200000 && ngp.cpu.pc >= 0x008000)
                        || (ngp.cpu.pc >= 0x400000 && ngp.cpu.pc < 0x800000)
                        || (ngp.cpu.pc == 0x00FF_F200 && step > 1000))
                {
                    dumped_halt = true;
                    println!(
                        "TRIGGER at step={step} pc={:06X} sp={:06X} halted={} unhandled={:06X?}",
                        ngp.cpu.pc,
                        ngp.cpu.xsp(),
                        ngp.cpu.halted,
                        ngp.cpu.last_unhandled
                    );
                    let start = ring_i.saturating_sub(24);
                    for k in start..ring_i {
                        let (rpc, rsp, rsr, rop) = ring[k & 31];
                        let b1 = ngp.hw.read8(rpc.wrapping_add(1));
                        let b2 = ngp.hw.read8(rpc.wrapping_add(2));
                        let b3 = ngp.hw.read8(rpc.wrapping_add(3));
                        println!(
                            "  hist pc={rpc:06X} sp={rsp:06X} sr={rsr:04X} bytes=[{rop:02X} {b1:02X} {b2:02X} {b3:02X}]"
                        );
                    }
                }
                let step_c = c.saturating_mul(ngp.hw.periph.clock_divider());
                let ev = ngp.hw.kge.tick(step_c);
                if ev.hblank {
                    ngp.hw.periph.pulse_hblank();
                }
                if ev.vblank_irq {
                    ngp.hw.periph.request_irq(ngpemu_core::timers::IrqSource::VBlank);
                }
                if ngp.hw.periph.tick_timers(step_c) {
                    ngp.hw.audio.request_z80_irq();
                }
                ngp.hw.audio.tick(step_c);
                if ngp.hw.audio.take_main_irq() {
                    ngp.hw.periph.request_irq(ngpemu_core::timers::IrqSource::Sound);
                }
                let min_l = ngp.cpu.iff();
                if let Some((src, lvl)) = ngp.hw.periph.highest_pending_irq(min_l)
                    && ngp.cpu.accept_interrupt(&mut ngp.hw, lvl, src.vector_addr()) > 0
                {
                    ngp.hw.periph.clear_irq(src);
                }
            }
            println!(
                "done pc={:06X} sr={:04X} sp={:06X} halted={}",
                ngp.cpu.pc,
                ngp.cpu.sr,
                ngp.cpu.xsp(),
                ngp.cpu.halted
            );
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("unknown command: {cmd}");
            ExitCode::from(2)
        }
    }
}
