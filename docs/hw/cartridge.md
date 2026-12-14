# Cartridges and JEDEC NOR Flash

Neo Geo Pocket and Neo Geo Pocket Color cartridges store both game code and player save data in
one or two Toshiba/AMD-compatible NOR Flash memory chips mapped into the TLCS-900/H 24-bit address
space (`crates/ngpemu-core/src/cart.rs`):

- **CS0 (`$200000..=$3FFFFF`):** Primary Flash chip (4 Mbit / 512 KiB, 8 Mbit / 1 MiB, or 16 Mbit
  / 2 MiB).
- **CS1 (`$800000..=$9FFFFF`):** Secondary Flash chip for 32 Mbit (4 MiB) cartridges.

## Cartridge header (`$200000..$200030`)

| Offset | Size | Meaning |
|---|---|---|
| `$00` | 28 bytes | License string (`COPYRIGHT BY SNK CORPORATION` or ` LICENSED BY SNK CORPORATION`) |
| `$1C` | 4 bytes | 24-bit entry point (`PC` and `XIX` loaded by the BIOS at boot hand-off) |
| `$20` | 2 bytes | Software catalog ID (16-bit little-endian) |
| `$22` | 1 byte | Sub-code / version |
| `$23` | 1 byte | Compatible system (`$00` monochrome NGP, `$10` Neo Geo Pocket Color) |
| `$24` | 12 bytes | ASCII game title |

## JEDEC Flash state machine and sector layout

Games save either directly through JEDEC Flash command sequences or through BIOS vectors
(`VECT_FLASHWRITE`, `VECT_FLASHERS`, `VECT_FLASHALLERS`):

| Command sequence | Effect |
|---|---|
| `0xAA @ $5555`, `0x55 @ $2AAA`, `0x90 @ $5555` | Auto-Select mode: reads return manufacturer ID (`0x98` Toshiba), device ID (matching 4/8/16 Mbit capacity), and block protection status |
| `0xAA @ $5555`, `0x55 @ $2AAA`, `0xA0 @ $5555`, then `data @ addr` | Byte Program: clears bits (`flash[addr] &= data`) without setting 0s back to 1s |
| `0xAA @ $5555`, `0x55 @ $2AAA`, `0x80 @ $5555`, `0xAA @ $5555`, `0x55 @ $2AAA`, `0x30 @ sector_addr` | Block Erase: fills the target top-boot sector with `0xFF` |
| `0xAA @ $5555`, `0x55 @ $2AAA`, `0x80 @ $5555`, `0xAA @ $5555`, `0x55 @ $2AAA`, `0x10 @ $5555` | Chip Erase: fills the entire chip with `0xFF` |
| `0xF0` at any address | Return immediately to Read Array mode |

Toshiba top-boot sector geometry is modeled: 64 KiB main blocks followed by `32 KiB + 8 KiB +
8 KiB + 16 KiB` at the top of each chip.

## Walkthrough: non-destructive `NGPF` save persistence

1. When a game calls `VECT_FLASHERS` or executes a JEDEC Sector Erase + Byte Program sequence on
   CS0 or CS1, `Cartridge` updates its in-memory Flash overlay without touching the original ROM
   bytes on disk.
2. At the end of a frame (`Cartridge::flush_save_cache`), dirty 4 KiB pages whose contents differ
   from the immutable ROM image are packed into the compact `NGPF` binary overlay buffer exposed
   through `battery()`.
3. On the next launch or reset, `Cartridge::load_save` re-applies only those modified 4 KiB pages
   onto the fresh ROM image. Savestates (`CART` v1) also embed the active `NGPF` overlay and CS0/CS1
   `FlashState` enums so mid-write Flash sequences survive save/load intact.

## Sources and known simplifications

- Public NGP/NGPC community hardware documentation (cartridge header, Toshiba TC58FVB004 /
  TC58FVB008 / TC58FVB016 JEDEC Flash command tables).
- Erase and program operations complete immediately rather than polling toggle-bit busy delays
  across milliseconds.
