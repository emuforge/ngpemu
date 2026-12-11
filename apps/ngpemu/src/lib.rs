//! ngpemu's standalone mode. The app is forge's: this describes the SNK Neo Geo
//! Pocket / Color and joins its core to it.
#![deny(unsafe_code)]

use forge_app::screen::Screen;
use forge_app::standalone::{
    Button, Console, Core, Emulator, Input, Opens, PLAYERS, Setting, Start, Values,
};
#[cfg(feature = "lcd")]
use forge_extra_lcd::{
    BLEND_CHOICES, BlendMode, ColorProfile, DARK_FILTER_CHOICES, FrameBlender, LcdColorCorrector,
    dark_filter_from_index,
};
use ngpemu_core::{
    Input as Held, Language, Model, MonoPalette, NeoGeoPocket, PowerOn, SCREEN_HEIGHT,
    SCREEN_WIDTH, button as ngp_btn,
};

const fn button(name: &'static str, pad: &'static str) -> Button {
    Button { name, pad }
}

/// All 7 physical Neo Geo Pocket / Color controls mapped onto emuforge's standard gamepad layout.
static BUTTONS: [Button; 7] = [
    button("up", "up"),
    button("down", "down"),
    button("left", "left"),
    button("right", "right"),
    button("a", "south"),
    button("b", "east"),
    button("option", "start"),
];

const BUTTON_BITS: [u8; 7] = [
    ngp_btn::UP,
    ngp_btn::DOWN,
    ngp_btn::LEFT,
    ngp_btn::RIGHT,
    ngp_btn::A,
    ngp_btn::B,
    ngp_btn::OPTION,
];

const fn setting(
    name: &'static str,
    label: &'static str,
    values: Values,
    default: i32,
    at_reset: bool,
) -> Setting {
    Setting {
        name,
        label,
        values,
        default,
        at_reset,
        on_controls: false,
        excludes: "",
        per_game: false,
    }
}

/// Flat player-first settings list (most-used at the top, audio/system options below).
const SETTINGS: &[Setting] = &[
    setting(
        "model",
        "Console Model",
        Values::Choice(&["Auto", "Neo Geo Pocket (Mono)", "Neo Geo Pocket Color"]),
        0,
        true,
    ),
    setting("language", "System Language", Values::Choice(&["English", "Japanese"]), 0, false),
    setting(
        "mono_palette",
        "Monochrome Palette",
        Values::Choice(&["Grayscale", "Red", "Green", "Blue", "Amber", "Olive"]),
        0,
        false,
    ),
    #[cfg(feature = "lcd")]
    setting(
        "color_correction",
        "LCD Color Correction",
        Values::Choice(ColorProfile::NGPC_CHOICES),
        0,
        false,
    ),
    #[cfg(feature = "lcd")]
    setting("dark_filter", "Dark Filter", Values::Choice(DARK_FILTER_CHOICES), 0, false),
    #[cfg(feature = "lcd")]
    setting("frame_blending", "Frame Blending", Values::Choice(BLEND_CHOICES), 0, false),
    setting("audio_output", "Audio Output", Values::Choice(&["Stereo", "Mono"]), 0, false),
];

fn setting_value(values: &[i32], name: &str) -> i32 {
    SETTINGS
        .iter()
        .position(|s| s.name == name)
        .and_then(|idx| values.get(idx).copied())
        .unwrap_or_else(|| SETTINGS.iter().find(|s| s.name == name).map_or(0, |s| s.default))
}

fn downmix_mono(src: &[i16], dst: &mut Vec<i16>) {
    dst.clear();
    dst.reserve(src.len());
    for pair in src.as_chunks::<2>().0 {
        let m = ((i32::from(pair[0]) + i32::from(pair[1])) >> 1) as i16;
        dst.push(m);
        dst.push(m);
    }
}

/// What `forge-app` runs.
pub static EMULATOR: Emulator = Emulator {
    name: "ngpemu",
    version: env!("CARGO_PKG_VERSION"),
    commit: option_env!("EMUFORGE_BUILD_COMMIT"),
    files: &["ngp", "ngc", "npc"],
    buttons: &BUTTONS,
    own_screen: true,
    settings: SETTINGS,
    help: "\
D-pad or left stick: 8-way thumbstick
South / East / Start: A, B and Option",
    load: |game, start| Ok(Box::new(Game::load(game, start)?)),
};

struct Game {
    console: NeoGeoPocket,
    data: Vec<u8>,
    model_setting: i32,
    language_setting: i32,
    mono_palette_setting: i32,
    audio_mono: bool,
    sound: Vec<i16>,
    #[cfg(feature = "lcd")]
    color_corrector: LcdColorCorrector,
    #[cfg(feature = "lcd")]
    blend_mode: BlendMode,
    #[cfg(feature = "lcd")]
    blender: FrameBlender,
}

impl Game {
    fn load(game: &[u8], start: &Start) -> Result<Self, String> {
        let settings = start.settings();
        let model_setting = setting_value(settings, "model");
        let language_setting = setting_value(settings, "language");
        let mono_palette_setting = setting_value(settings, "mono_palette");
        let audio_mono = setting_value(settings, "audio_output") == 1;
        let mut console = NeoGeoPocket::load_with_options(
            game,
            Model::from_setting(model_setting),
            Language::from_setting(language_setting),
            MonoPalette::from_index(mono_palette_setting),
            PowerOn::default(),
        )
        .map_err(|e| e.to_string())?;
        if let Some(saved) = start.battery(game)? {
            console.load_save(&saved);
        }
        Ok(Self {
            console,
            data: game.to_vec(),
            model_setting,
            language_setting,
            mono_palette_setting,
            audio_mono,
            sound: Vec::new(),
            #[cfg(feature = "lcd")]
            color_corrector: LcdColorCorrector::with_settings(
                ColorProfile::from_ngpc_index(
                    setting_value(settings, "color_correction").max(0) as usize
                ),
                dark_filter_from_index(setting_value(settings, "dark_filter").max(0) as usize),
            ),
            #[cfg(feature = "lcd")]
            blend_mode: BlendMode::from_blend_index(
                setting_value(settings, "frame_blending").max(0) as usize,
            ),
            #[cfg(feature = "lcd")]
            blender: FrameBlender::new(),
        })
    }
}

impl Console for Game {
    fn data(&self) -> Vec<u8> {
        self.data.clone()
    }

    fn about(&self) -> (&'static str, String) {
        let hw = if self.console.is_color_hardware() {
            "Neo Geo Pocket Color"
        } else {
            "Neo Geo Pocket"
        };
        let mode = if self.console.hw.kge.is_color_mode() { "color" } else { "monochrome" };
        ("System", format!("SNK {hw} ({mode})"))
    }

    fn step(&mut self, input: &[Input; PLAYERS]) -> Result<(), String> {
        let raw = input[0].buttons;
        let bits = BUTTON_BITS
            .iter()
            .enumerate()
            .fold(0u8, |all, (i, &bit)| if raw & (1 << i) != 0 { all | bit } else { all });
        self.console.run_frame(Held { bits });
        if self.audio_mono {
            downmix_mono(self.console.audio(), &mut self.sound);
        }
        Ok(())
    }

    fn reset(&mut self) -> bool {
        let save = self.console.save_data().to_vec();
        if let Ok(mut next) = NeoGeoPocket::load_with_options(
            &self.data,
            Model::from_setting(self.model_setting),
            Language::from_setting(self.language_setting),
            MonoPalette::from_index(self.mono_palette_setting),
            PowerOn::default(),
        ) {
            if !save.is_empty() {
                next.load_save(&save);
            }
            self.console = next;
        } else {
            self.console.reset();
        }
        #[cfg(feature = "lcd")]
        self.blender.reset();
        true
    }

    fn present(&mut self, screen: &mut Screen<'_>) -> Result<(), String> {
        let into = screen.pixels(SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32);
        self.console.write_picture_rgba(into);
        #[cfg(feature = "lcd")]
        {
            self.blender.apply_rgba(into, self.blend_mode);
            self.color_corrector.apply_rgba(into);
        }
        Ok(())
    }

    fn square(&self) -> f64 {
        SCREEN_WIDTH as f64 / SCREEN_HEIGHT as f64
    }

    fn sound(&self) -> &[i16] {
        if self.audio_mono { &self.sound } else { self.console.audio() }
    }

    fn sound_rate(&self) -> f64 {
        self.console.sound_rate()
    }

    fn frame_rate(&self) -> f64 {
        self.console.frame_rate()
    }

    fn set(&mut self, setting: usize, value: i32) {
        let Some(def) = SETTINGS.get(setting) else {
            return;
        };
        match def.name {
            "model" => self.model_setting = value,
            "language" => {
                self.language_setting = value;
                self.console.set_language(Language::from_setting(value));
            }
            "mono_palette" => {
                self.mono_palette_setting = value;
                self.console.set_mono_palette(MonoPalette::from_index(value));
            }
            "audio_output" => self.audio_mono = value == 1,
            #[cfg(feature = "lcd")]
            "color_correction" => {
                self.color_corrector
                    .set_profile(ColorProfile::from_ngpc_index(value.max(0) as usize));
            }
            #[cfg(feature = "lcd")]
            "dark_filter" => {
                self.color_corrector.set_dark_filter(dark_filter_from_index(value.max(0) as usize));
            }
            #[cfg(feature = "lcd")]
            "frame_blending" => {
                self.blend_mode = BlendMode::from_blend_index(value.max(0) as usize);
                if self.blend_mode.is_off() {
                    self.blender.reset();
                }
            }
            _ => {}
        }
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.console.save_state()
    }

    fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        self.console.load_state(state)?;
        #[cfg(feature = "lcd")]
        self.blender.reset();
        Ok(())
    }

    fn battery(&self) -> Option<&[u8]> {
        let data = self.console.save_data_ref();
        if data.is_empty() { None } else { Some(data) }
    }

    fn system_ram(&mut self) -> Option<&mut [u8]> {
        Some(&mut self.console.hw.ram)
    }
}

/// The core as a front end takes it.
pub static CORE: Core = Core { emulator: &EMULATOR, opens: Opens::Files };

/// Desktop metadata (icon and desktop entry).
pub const DESKTOP: forge_app::desktop::App = forge_app::desktop::App {
    id: "ngpemu",
    icon: Some(include_bytes!("../../../packaging/linux/ngpemu.png")),
    entry: Some(include_str!("../../../packaging/linux/ngpemu.desktop")),
};

/// Desktop standalone entry point.
#[cfg(not(target_os = "android"))]
pub fn main() -> std::process::ExitCode {
    forge_app::desktop::set(DESKTOP);
    forge_app::standalone::main(&EMULATOR)
}

/// Android entry point.
#[cfg(all(target_os = "android", feature = "activity"))]
#[allow(unsafe_code, reason = "the activity finds the app by this name")]
#[unsafe(no_mangle)]
fn android_main(app: forge_app::standalone::AndroidApp) {
    forge_app::standalone::android_main(&EMULATOR, app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_ngp_rom() -> Vec<u8> {
        let mut rom = vec![0u8; 0x100];
        // Entry point at $200040
        rom[0x1C..0x20].copy_from_slice(&0x0020_0040u32.to_le_bytes());
        // System code: NGPC color compatible
        rom[0x23] = 0x10;
        // HALT opcode at $200040
        rom[0x40] = 0x05;
        rom
    }

    #[test]
    fn settings_defaults_and_zero_cost_when_off() {
        for s in SETTINGS {
            assert_eq!(s.default, 0, "setting {} should default to 0", s.name);
        }
        let start = Start::for_tests(&[0; SETTINGS.len()]);
        let mut game = Game::load(&minimal_ngp_rom(), &start).unwrap();
        assert_eq!(game.system_ram().unwrap().len(), 0x3000);
        assert!(!game.audio_mono);

        #[cfg(feature = "lcd")]
        {
            assert!(game.color_corrector.is_off());
            assert!(!game.color_corrector.has_lut());
            assert!(game.blend_mode.is_off());
            assert!(!game.blender.has_history());
        }
    }

    #[test]
    fn mono_palette_presets_and_audio_downmix_work() {
        assert_eq!(MonoPalette::from_index(0), MonoPalette::Grayscale);
        assert_eq!(MonoPalette::from_index(1), MonoPalette::Red);
        assert_eq!(MonoPalette::from_index(2), MonoPalette::Green);
        assert_eq!(MonoPalette::from_index(3), MonoPalette::Blue);
        assert_eq!(MonoPalette::from_index(4), MonoPalette::Amber);
        assert_eq!(MonoPalette::from_index(5), MonoPalette::Olive);
        assert_ne!(MonoPalette::Amber.shade_to_bgr12(0), MonoPalette::Grayscale.shade_to_bgr12(0));
        assert_ne!(MonoPalette::Olive.shade_to_bgr12(0), MonoPalette::Grayscale.shade_to_bgr12(0));

        let src = [10_000i16, -2_000, -4_000, 4_000];
        let mut dst = Vec::new();
        downmix_mono(&src, &mut dst);
        assert_eq!(dst, [4_000, 4_000, 0, 0]);
    }
}
