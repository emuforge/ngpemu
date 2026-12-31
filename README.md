<p align="center">
  <img src="assets/logo/ngpemu-text.svg" alt="ngpemu" width="420">
</p>

An SNK Neo Geo Pocket and Neo Geo Pocket Color emulator in Rust, written from scratch as part of
[emuforge](https://emuforge.org). **It needs no file but the game:** ngpemu includes its own
built-in BIOS replacement.

`docs/status.md` says what works, and `ROADMAP.md` what comes next.

- **Documentation:** <https://emuforge.org/emulators/ngpemu/docs/>
- **What games do on it:** <https://emuforge.org/emulators/ngpemu/compatibility/>
- **All-in-one app:** [emuforge](https://emuforge.org/frontend/) runs ngpemu and every other emuforge core on Linux, macOS, Windows, Android, and iOS.
- **Self-hosted library:** [emuserver](https://emuforge.org/server/) serves your games in any browser, streams from your server, and syncs saves with the emuforge app.
- **In the browser:** [wasmemu](https://emuforge.org/web/) embeds the ngpemu WebAssembly core on websites and web apps via hosted `stable` and `nightly` channels.
- **To help,** with an agent or without, start from the
  [harness](https://github.com/emuforge/harness).

ngpemu rests on the hardware research and test suites credited in `ATTRIBUTION.md`. You need your
own games. None are here, and please do not ask for any.

MPL-2.0 (`COPYING`).
