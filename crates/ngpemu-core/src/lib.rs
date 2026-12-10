//! The SNK Neo Geo Pocket / Color as a library.
//!
//! Every mode of the one binary (standalone, `--core`, the C API and libretro)
//! uses it through emuforge's own interface, and so do the lab and the tests.
//! The core has no window, sound device, gamepad, clock or file dialog: a mode
//! gives it input and shows what it makes. The same settings, game and input
//! give the same output on every machine.
#![forbid(unsafe_code)]

pub mod audio;
pub mod bios;
pub mod cart;
pub mod console;
pub mod cpu;
pub mod kge;
pub mod state;
pub mod timers;

pub use bios::Language;
pub use cart::{CartHeader, LoadError};
pub use console::{Model, NeoGeoPocket, sha1_hex};
pub use kge::{FRAME_RATE, MonoPalette, SCREEN_HEIGHT, SCREEN_WIDTH};
pub use timers::{Input, button};

/// What has to be the same for two runs to be the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerOn {
    /// What every byte of RAM holds when the console is turned on.
    pub ram_fill: u8,
    /// What the console's random numbers, if it has any, start from.
    pub seed: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_consoles_are_turned_on_alike_by_default() {
        assert_eq!(PowerOn::default(), PowerOn { ram_fill: 0, seed: 0 });
    }
}
