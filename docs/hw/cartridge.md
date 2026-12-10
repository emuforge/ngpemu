# Cartridges and JEDEC NOR Flash

Neo Geo Pocket and Neo Geo Pocket Color cartridges store both game code and player save data in
one or two Toshiba/AMD-compatible NOR Flash memory chips mapped into the TLCS-900/H 24-bit address
space:

- **CS0 (`$200000..=$3FFFFF`):** Primary Flash chip (4 Mbit / 512 KiB, 8 Mbit / 1 MiB, or
  16 Mbit / 2 MiB).
- **CS1 (`$800000..=$9FFFFF`):** Secondary Flash chip for 32 Mbit (4 MiB) cartridges.

Implemented in `crates/ngpemu-core/src/cart.rs`.

## Cartridge Header (`$200000..$200030`)

| Offset | Size | Meaning |
|---|---|---|
| `$00` | 28 bytes | License string (`COPYRIGHT BY SNK CORPORATION` or ` LICENSED BY SNK CORPORATION`) |
| `$1C` | 4 bytes | 24-bit entry point (`PC` loaded by the BIOS after boot checks) |
| `$20` | 2 bytes | Software catalog ID |
| `$22` | 1 byte | Sub-code / version |
| `$23` | 1 byte | Compatible system (`$00` monochrome NGP, `$10` Neo Geo Pocket Color) |
| `$24` | 12 bytes | ASCII game title |

## JEDEC Flash State Machine and Save Persistence

Games save either directly through JEDEC Flash command sequences (`0xAA @ $5555`, `0x55 @ $2AAA`,
followed by `0x90` Auto-Select, `0xA0` Byte Program, `0x80 + 0x10/0x30` Chip/Sector Erase, or
`0xF0` Reset) or via the BIOS flash vectors (`VECT_FLASHWRITE`, `VECT_FLASHERS`,
`VECT_FLASHALLERS`).

- Toshiba top-boot sector layout is modeled: 64 KiB main blocks followed by `32 KiB + 8 KiB + 8 KiB
  + 16 KiB` at the top of each chip.
- Player ROM files are never modified. Only 4 KiB pages whose bytes differ from the original ROM
  image are serialized into the `NGPF` battery-save overlay (`Cartridge::save_data` /
  `Cartridge::load_save`).
