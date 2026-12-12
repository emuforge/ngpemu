//! ngpemu as a dual-export core library: `forge-libretro` (`retro_*`) and `forge-c` (`emuforge_*`).

use std::path::Path;

use forge_c::{Assets, Identity};
use ngpemu_core::CartHeader;

fn identify(path: &Path) -> Result<Identity, String> {
    let bytes = forge_c::forge_app::files::read_game(path, ngpemu::EMULATOR.files)?;
    let id = forge_c::forge_app::files::game_id(&bytes);
    let header = CartHeader::parse(&bytes).ok();
    let label = header.as_ref().and_then(|h| (!h.title.is_empty()).then(|| h.title.clone()));
    Ok(Identity {
        id,
        label,
        serial: header.as_ref().map(|h| format!("{:04X}", h.software_id)),
        version: header.as_ref().map(|h| h.sub_code.to_string()),
        ..Identity::default()
    })
}

const ASSETS: Assets = Assets {
    system_id: "ngp",
    system_name: "Neo Geo Pocket / Color",
    controller_svg: Some(include_str!("../../../assets/controller/ngpemu-controller.svg")),
    controller_layout: Some(include_str!("../../../assets/controller/ngpemu-layout.toml")),
    icon_png: Some(include_bytes!("../../../packaging/linux/ngpemu.png")),
    license: "MPL-2.0",
    repository: "emuforge/ngpemu",
    identify: Some(identify),
};

forge_libretro::export!(ngpemu::CORE);
forge_c::export!(ngpemu::CORE, ASSETS);
