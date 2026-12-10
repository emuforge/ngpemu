//! The ngpemu compatibility lab: forge's lab of stepped consoles for SNK Neo Geo Pocket / Color.
#![forbid(unsafe_code)]

use std::path::Path;
use std::process::ExitCode;

use forge_app::files;
use forge_sweep::serde_json::json;
use forge_sweep::{Buttons, Lab, Machine, NotStarted, Notes, Picture};
use ngpemu_core::{Input, NeoGeoPocket, SCREEN_HEIGHT, SCREEN_WIDTH, button as ngp_btn, sha1_hex};

/// Cartridge file extensions recognised on disk and inside `.zip` archives.
const GAMES: &[&str] = &["ngp", "ngc", "npc"];

static LAB: Lab = Lab {
    emulator: "ngpemu",
    system: "ngp",
    commit: env!("LAB_COMMIT"),
    games: include_str!("../games.tsv"),
    kinds: GAMES,
    identify,
    start,
};

fn identify(path: &Path) -> Result<String, String> {
    Ok(sha1_hex(&files::read_game(path, GAMES)?))
}

fn start(path: &Path) -> Result<Box<dyn Machine>, NotStarted> {
    let game = files::read_game(path, GAMES).map_err(|_| NotStarted::File)?;
    let console = NeoGeoPocket::load(&game).map_err(|e| NotStarted::Game(e.to_string()))?;
    Ok(Box::new(Console { console }))
}

struct Console {
    console: NeoGeoPocket,
}

fn held(buttons: Buttons) -> Input {
    let Buttons { start, yes, no, right, left, up, down } = buttons;
    let mut bits = 0u8;
    if up {
        bits |= ngp_btn::UP;
    }
    if down {
        bits |= ngp_btn::DOWN;
    }
    if left {
        bits |= ngp_btn::LEFT;
    }
    if right {
        bits |= ngp_btn::RIGHT;
    }
    if yes {
        bits |= ngp_btn::A;
    }
    if no {
        bits |= ngp_btn::B;
    }
    if start {
        bits |= ngp_btn::OPTION;
    }
    Input { bits }
}

impl Machine for Console {
    fn rate(&self) -> f64 {
        self.console.frame_rate()
    }

    fn run_frame(&mut self, buttons: Buttons) -> Result<(), String> {
        self.console.run_frame(held(buttons));
        Ok(())
    }

    fn picture(&self) -> Picture {
        Picture { width: SCREEN_WIDTH, height: SCREEN_HEIGHT, rgb: self.console.picture_rgb() }
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.console.save_state()
    }

    fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        self.console.load_state(state)
    }

    fn notes(&self) -> Option<Notes> {
        let h = self.console.header();
        let what = json!({
            "color": h.is_color,
            "software_id": format!("{:04X}", h.software_id),
            "k2ge_color_mode": self.console.hw.kge.is_color_mode(),
            "z80_active": self.console.hw.audio.z80_active,
            "bios_calls": self.console.hw.bios.call_counts.iter().sum::<u32>(),
        });
        Some(Notes { look: false, what })
    }
}

fn main() -> ExitCode {
    forge_sweep::main(&LAB)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_list_is_valid() {
        forge_sweep::games::check(LAB.games).unwrap();
    }

    #[test]
    fn each_button_is_its_own() {
        let press = |change: fn(&mut Buttons)| {
            let mut b = Buttons::default();
            change(&mut b);
            held(b)
        };
        let all = [
            press(|b| b.start = true),
            press(|b| b.yes = true),
            press(|b| b.no = true),
            press(|b| b.right = true),
            press(|b| b.left = true),
            press(|b| b.up = true),
            press(|b| b.down = true),
        ];
        let mut seen = 0u8;
        for inp in all {
            assert_eq!(inp.bits.count_ones(), 1);
            assert_eq!(seen & inp.bits, 0);
            seen |= inp.bits;
        }
        assert_eq!(seen.count_ones(), 7);
        assert_eq!(held(Buttons::default()), Input::NONE);
    }
}
