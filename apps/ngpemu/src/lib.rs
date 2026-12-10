//! ngpemu's standalone mode. The app is forge's: this describes the SNK Neo Geo
//! Pocket / Color and joins its core to it.
#![deny(unsafe_code)]

use std::path::Path;

use forge_app::files;
use forge_app::screen::Screen;
use forge_app::standalone::{
    Button, Console, Core, Emulator, Input, Opens, PLAYERS, Setting, Start, Values,
};
use ngpemu_core::{
    Input as Held, Language, Model, MonoPalette, NeoGeoPocket, PowerOn, SCREEN_HEIGHT,
    SCREEN_WIDTH, button as ngp_btn,
};

const fn button(name: &'static str, pad: &'static str) -> Button {
    Button { name, pad }
}

/// Cartridge extensions recognised on disk and inside `.zip` archives.
const EXTENSIONS: &[&str] = &["ngp", "ngc", "npc"];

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

static SETTINGS: [Setting; 3] = [
    Setting {
        name: "model",
        label: "Console Model",
        values: Values::Choice(&["Auto", "Neo Geo Pocket (Mono)", "Neo Geo Pocket Color"]),
        default: 0,
        at_reset: true,
        on_controls: false,
        excludes: "",
    },
    Setting {
        name: "language",
        label: "System Language",
        values: Values::Choice(&["English", "Japanese"]),
        default: 0,
        at_reset: false,
        on_controls: false,
        excludes: "",
    },
    Setting {
        name: "mono_palette",
        label: "Monochrome Palette",
        values: Values::Choice(&["Grayscale", "Red", "Green", "Blue"]),
        default: 0,
        at_reset: false,
        on_controls: false,
        excludes: "",
    },
];

/// What `forge-app` runs.
pub static EMULATOR: Emulator = Emulator {
    name: "ngpemu",
    version: env!("CARGO_PKG_VERSION"),
    commit: option_env!("EMUFORGE_BUILD_COMMIT"),
    files: &["ngp", "ngc", "npc", "zip"],
    buttons: &BUTTONS,
    own_screen: true,
    settings: &SETTINGS,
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
}

impl Game {
    fn open(path: &Path, start: &Start) -> Result<Box<dyn Console>, String> {
        let game = files::read_game(path, EXTENSIONS)?;
        Ok(Box::new(Self::load(&game, start)?))
    }

    fn load(game: &[u8], start: &Start) -> Result<Self, String> {
        let settings = start.settings();
        let model_setting = settings.first().copied().unwrap_or(0);
        let language_setting = settings.get(1).copied().unwrap_or(0);
        let mono_palette_setting = settings.get(2).copied().unwrap_or(0);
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
        true
    }

    fn present(&mut self, screen: &mut Screen<'_>) -> Result<(), String> {
        let into = screen.pixels(SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32);
        self.console.write_picture_rgba(into);
        Ok(())
    }

    fn square(&self) -> f64 {
        SCREEN_WIDTH as f64 / SCREEN_HEIGHT as f64
    }

    fn sound(&self) -> &[i16] {
        self.console.audio()
    }

    fn sound_rate(&self) -> f64 {
        self.console.sound_rate()
    }

    fn frame_rate(&self) -> f64 {
        self.console.frame_rate()
    }

    fn set(&mut self, setting: usize, value: i32) {
        match setting {
            0 => self.model_setting = value,
            1 => {
                self.language_setting = value;
                self.console.set_language(Language::from_setting(value));
            }
            2 => {
                self.mono_palette_setting = value;
                self.console.set_mono_palette(MonoPalette::from_index(value));
            }
            _ => {}
        }
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.console.save_state()
    }

    fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        self.console.load_state(state)
    }

    fn battery(&self) -> Option<&[u8]> {
        let data = self.console.save_data_ref();
        if data.is_empty() { None } else { Some(data) }
    }
}

/// The core as a front end takes it.
pub static CORE: Core = Core { emulator: &EMULATOR, opens: Opens::Paths(Game::open) };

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
    forge_app::standalone::main_with_paths(&EMULATOR, Game::open)
}

/// Android entry point.
#[cfg(all(target_os = "android", feature = "activity"))]
#[allow(unsafe_code, reason = "the activity finds the app by this name")]
#[unsafe(no_mangle)]
fn android_main(app: forge_app::standalone::AndroidApp) {
    forge_app::standalone::android_main_with_paths(&EMULATOR, Game::open, app);
}
