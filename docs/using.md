# Using ngpemu

How to run Neo Geo Pocket and Neo Geo Pocket Color cartridges, configure controls and settings,
manage Flash saves and savestates, and use ngpemu across supported platforms.

## Starting a game

ngpemu opens SNK Neo Geo Pocket and Neo Geo Pocket Color cartridges in `.ngp`, `.ngc`, `.npc`, or
`.zip` format. Your cartridge image is the only file required: ngpemu includes its own built-in
NGP/NGPC BIOS replacement.

- **Graphical picker:** start `ngpemu` with no arguments (from your desktop menu, Finder/Dock on
  macOS, or the app icon on Android/iOS) to open a native file picker.
- **Command line:**

```sh
ngpemu path/to/game.ngc [options]
ngpemu path/to/game.ngp [options]
```

Common command-line options (shared across `forge-app` emulators):

| Option | Effect |
|---|---|
| `--data-dir DIR` | Override the data folder (Flash save overlays, states, screenshots, settings) |
| `--fullscreen` | Start in fullscreen and save the setting |
| `--volume N` | Set output volume (`0` to `100`) for this run |
| `--state N\|FILE` | Start directly from savestate slot `0`..`9` or a `.state` file |
| `--log LEVEL` | Log verbosity: `off`, `error`, `warn`, `info` (default), `debug`, `trace` |
| `--frames N` | Exit after `N` frames (for automated runs) |
| `--screenshot-at N` | Save a screenshot at frame `N` |
| `--screenshot-dir DIR` | Directory for screenshots (default: `screenshots/` in the data folder) |
| `--control[=PATH]` | Open a local Unix control socket alongside the window |
| `--core` | Run headless-menu mode driven by JSON over stdin/stdout for a front end |
| `--install-desktop` | Install the Linux desktop entry and icon in `~/.local/share` |
| `--install-libretro [DIR]` | Install the bundled libretro core and `.info` file |
| `--version`, `--help` | Print build version/commit or command-line help |

## Controls

All seven physical Neo Geo Pocket / Color inputs are mapped onto emuforge's standard gamepad and
keyboard layout. Every binding can be customized from the menu's **Controls** page and is saved to
`controls.txt`.

### Emulator hotkeys

| Key / Input | Action |
|---|---|
| `F1`, `Escape`, or gamepad Guide button | Open or close the menu (pauses the game) |
| `F2` / `F4` | Save / load state in the current slot |
| `F6` / `F7` | Previous / next savestate slot (`0` to `9`) |
| `F11`, `Alt+Enter`, or double-click | Toggle fullscreen |
| `F12` | Save a JPEG screenshot |
| Fast forward / Rewind | Shared `forge-app` controls configurable in the menu |

### Default Neo Geo Pocket controller mapping

| Gamepad (by position) | Neo Geo Pocket control |
|---|---|
| D-pad or left stick | 8-way clicky thumbstick (`up`, `down`, `left`, `right`) |
| South | `A` |
| East | `B` |
| Start | `Option` |

## Settings

Press `F1`, `Escape`, or the gamepad Guide button in standalone mode to open the shared
`forge-app` mini-frontend pause menu. It supports gamepad, keyboard, mouse, and touch navigation
across 16 languages (matching the OS locale automatically), with DPI-aware landscape and portrait
layouts, ten savestate slot cards with thumbnails, and categorized display, audio, core, controls,
and touch settings.

The menu contains shared `forge-app` settings (Fullscreen, Aspect, Integer scaling, VSync, Show
FPS, Volume, Rewind) plus the Neo Geo Pocket settings below (defined in `apps/ngpemu/src/lib.rs`).
All settings default to their first entry so the stock core output is untouched unless opted in.

| Setting | Key | Values (default first) | Applies |
|---|---|---|---|
| Console Model | `model` | `Auto`, `Neo Geo Pocket (Mono)`, `Neo Geo Pocket Color` | On reset |
| System Language | `language` | `English`, `Japanese` | Immediately |
| Monochrome Palette | `mono_palette` | `Grayscale`, `Red`, `Green`, `Blue`, `Amber`, `Olive` | Immediately |
| LCD Color Correction *(extra)* | `color_correction` | `Off`, `Neo Geo Pocket Color` | Immediately |
| Dark Filter *(extra)* | `dark_filter` | `Off`, `10%`, `20%`, `30%`, `40%`, `50%` | Immediately |
| Frame Blending *(extra)* | `frame_blending` | `Off`, `Simple (50:50)`, `Smart`, `LCD Ghosting` | Immediately |
| Audio Output | `audio_output` | `Stereo`, `Mono` | Immediately |

Notes on settings:

- **Console Model `Auto`:** Inspects cartridge header byte `$200023` (`$10` selects Neo Geo Pocket
  Color K2GE hardware; `$00` selects monochrome Neo Geo Pocket K1GE hardware).
- **System Language:** Updates `$006F87` live (games that read `$006F87` only at boot apply the
  change on reset).
- **LCD extras (`lcd` feature):** Powered by `forge-extra-lcd`; when set to `Off`, no LUT or frame
  history buffer is allocated and pixels pass through unmodified.
- **Aspect ratio:** Native square pixels (`160 / 152`).

## Data directory, Flash saves, and savestates

Default location: `$XDG_DATA_HOME/ngpemu` (or `~/.local/share/ngpemu`) on Linux, standard app data
paths on macOS/Windows, and app-private storage on Android/iOS.

- **Non-destructive JEDEC Flash saves (`NGPF`):** Cartridge ROM files are never modified. Only
  4 KiB Flash pages that differ from the original ROM are saved as a sparse `NGPF` overlay file per
  game and automatically re-applied on launch and reset.
- **Savestates:** Ten slots per game (`slot0` to `slot9`) with thumbnails, stored under
  `states/<game id>/`. See [Savestates](savestates.md) for format details.

## Platform notes and the emuforge ecosystem

- **Linux (x86-64 and arm64, glibc and musl):** AppImage and `.tar.gz` bundles, plus standalone
  `ngpemu-lab` and libretro/core archives.
- **macOS (universal: Apple silicon and Intel):** Unpack `ngpemu.app` from the `.zip`. Pre-releases
  are ad-hoc signed; allow the app once in Privacy & Security or remove `com.apple.quarantine`.
  `ngpemu.app` also bundles `libngpemu_libretro.dylib` for `--install-libretro`.
- **iOS (arm64):** Unsigned/ad-hoc `.ipa` for sideloading and `ngpemu_core.framework` (`forge-c`
  core) in `*-arm64-ios-core.zip`.
- **Windows (x86-64):** Portable `.zip` with static MSVC CRT (`ngpemu.exe` and
  `ngpemu_libretro.dll`) plus a standalone libretro archive.
- **Android (arm64):** Install the signed `.apk`, or load `ngpemu_libretro_android.so` from the
  Android libretro zip.
- **WebAssembly (`wasm32`) and [wasmemu](https://emuforge.org/web/):** Zero-import `ngpemu.wasm`
  module paired with `forge`'s shared `emuforge-worker.mjs` runtime and `wasmemu-ui.wasm`
  in-game overlay, including the `forge-extra-lcd` options. Published automatically to the
  `stable` and `nightly` channels at `wasmemu.emuforge.org` for embedding with `<emuforge-player>`
  or bundling with `wasmemu-pack`.
- **[emuforge frontend](https://emuforge.org/frontend/):** Multi-system desktop and mobile app
  that downloads ngpemu's SHA-256-verified `forge-c` core on demand and shares Flash saves and
  savestates with standalone builds.
- **[emuserver](https://emuforge.org/server/):** Self-hosted library server that plays your games
  in any browser via WebAssembly or streams them from the server, pairs with the emuforge app for
  native playback, and syncs saves and savestates across devices.
- **Libretro and `forge-c` (`apps/ngpemu-libretro`):** Dual-exports both standard libretro
  (`retro_*`) and `forge-c` (`emuforge_*`) symbols, with embedded NGP controller SVG/layout,
  icon, and cartridge header identification (`title`, `software_id`, `sub_code`).
