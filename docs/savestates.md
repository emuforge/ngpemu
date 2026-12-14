# Savestates

ngpemu supports deterministic full-machine savestates for monochrome Neo Geo Pocket and Neo Geo
Pocket Color cartridges, exposed through `NeoGeoPocket::save_state` and `NeoGeoPocket::load_state`
(`crates/ngpemu-core/src/state.rs`). The standalone app provides ten slots per game (`F2` save,
`F4` load, `F6`/`F7` select slot) with thumbnail images and `--state N|FILE` boot support.

## File format and sections

`NeoGeoPocket::save_state` wraps the core `StateIo` stream directly with
`forge_state::pack("ngpemu", &rom_sha1, payload)`:

- **Magic:** 8-byte header `EMUFORG\x01`.
- **Wrapper section:** `FILE` (version 1) containing `"ngpemu"`, the cartridge's SHA-1 hex ID, and
  a 64-bit FNV-1a checksum of the core payload.
- **Core payload:** Uncompressed little-endian unpadded `forge-state` stream containing six
  ordered top-level sections (with `Z80 ` nested inside `AUDI`):

| Order | Tag | Version | Owning crate | Contents |
|---|---|---|---|---|
| 1 | `CPU ` | 1 | `ngpemu-core` | TLCS-900/H register banks (`0..=3`), dedicated registers (`XIX`, `XIY`, `XIZ`, `XSP`), 24-bit `PC`, `SR`, `F'`, `INTNEST`, `halted`, `cycles`, plus `frames`, `model`, `is_color_hw`, and `language` |
| 2 | `MEM ` | 1 | `ngpemu-core` | 12 KiB main work RAM (`$004000..$006FFF`, `0x3000` bytes) |
| 3 | `KGE ` | 1 | `ngpemu-core` | 16 KiB KGE VRAM (`$008000..$00BFFF`), `is_color_hw`, `mono_palette`, `scanline`, `line_cycles`, `in_vblank`, `char_over`, and `160x152` 12-bit `0x0BGR` framebuffer |
| 4 | `AUDI` | 2 | `ngpemu-core` | Nested `Z80 ` v1 section (`forge-z80` CPU state), 4 KiB shared Z80 RAM (`$7000..$7FFF`), T6W28 PSG state (tone periods/counters/outputs, noise control/counter/15-bit LFSR/tone-2 reload, L/R volumes and latches, PSG divider), `z80_active`, `dac_active`, `z80_irq_pending`, `comm_byte`, L/R DACs, `main_irq_requested`, `main_cycle_rem`, `sample_acc` |
| 5 | `TIMR` | 2 | `ngpemu-core` | 256-byte SFR block (`$0000..$00FF`), `TRUN`, `TREG0..3`, `TCNT0..3`, `TFF3` flip-flop, `T01MOD`, `T23MOD`, prescaler, `INTE` interrupt priority/pending registers, 4 microDMA channels (`src`, `dst`, `count`, `mode`, `start_vec`), `clock_gear`, BCD RTC (`year`..`weekday`, `frame_acc`), controller input bits, `power_status` |
| 6 | `CART` | 1 | `ngpemu-core` | CS0 and CS1 JEDEC Flash state machine enums (`FlashState`) plus the sparse 4 KiB `NGPF` modified-page save overlay blob |

## Save and load protocol

- **Saving:** `save()` visits all six sections at a clean frame boundary (after lazy Z80/audio
  catch-up has flushed) and packs them with `forge_state::pack`. The immutable cartridge ROM buffer
  is never embedded in the savestate.
- **Loading (atomic clone-and-swap):**
  1. `forge_state::unpack` validates the `EMUFORG\x01` magic, `"ngpemu"` emulator ID, matching
     cartridge SHA-1, and FNV-1a checksum.
  2. `forge_state::check` verifies every section header and length before deserialization starts.
  3. `load()` clones the running `NeoGeoPocket` into a temporary `candidate` and deserializes into
     the clone so any error leaves the live console untouched.
  4. Post-load validation enforces invariants: `scanline < 199`, `ram.len() == 0x3000`,
     `vram.len() == 0x4000`, `framebuffer.len() == 160 * 152`, `audio.ram.len() == 0x1000`,
     24-bit masked `PC` and microDMA addresses, valid RTC field bounds, and cache refreshes
     (`Kge::invalidate_sprite_cache`, `Peripherals::refresh_caches`).
  5. Only after every check succeeds is `*ngp = candidate` committed. In `apps/ngpemu`, the
     optional `FrameBlender` history is reset on load so old frames do not bleed across a jump.

## Versioning and compatibility rules

- **Section versions:** `AUDI` and `TIMR` are at version 2 (rejecting pre-release version 1
  layouts cleanly via `io.fail`); `CPU `, `MEM `, `KGE `, and `CART` are at version 1. Future
  additions append fields under higher version numbers while keeping backward-compatible readers.
- **Automated layout tests:** `crates/ngpemu-core/src/state.rs` includes unit tests verifying
  round-trip identity (`savestate_round_trip_continues_identically`), non-mutating rejection of
  corrupt blobs (`corrupt_savestate_is_rejected_without_mutating_console`), and section framing
  (`savestate_layout_contains_expected_sections`).

## Limitations

- **Cartridge binding:** States are keyed to the cartridge's SHA-1 and refuse to load on a
  different ROM.
- **Flash overlay inside `CART`:** Because `CART` captures the in-memory `NGPF` Flash save overlay
  and JEDEC command state, loading an older savestate reverts in-memory Flash sectors to the point
  when that state was saved.
- **Front-end LCD extra state:** Optional `forge-extra-lcd` filter settings and frame-blending
  history live in `apps/ngpemu` rather than inside the core savestate.
