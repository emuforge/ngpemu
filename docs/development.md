# Development

How to build, check, and test `ngpemu`.

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml` (edition 2024, MSRV 1.90).
- `cargo-deny` (`cargo install cargo-deny`) for license and advisory checks.
- `forge-docs` (from `emuforge/forge`) for Markdown documentation checks.

## Building

Build the full workspace in release mode:

```sh
cargo build --workspace --release
```

Run the standalone emulator on your own cartridge image (`.ngp`, `.ngc`, `.npc`, or `.zip`):

```sh
cargo run --release -p ngpemu -- path/to/game.ngc
```

## Checks

Run every CI check locally:

```sh
./tools/check.sh
```

Or run individual steps (`format`, `clippy`, `tests`, `licenses`, `markdown`):

```sh
./tools/check.sh format clippy tests markdown
```

## Developer CLI (`ngpemu-dev`)

`apps/ngpemu-dev` provides headless bring-up, benchmarking, and debugging subcommands:

```sh
cargo run --release -p ngpemu-dev -- run path/to/game.ngc 600
cargo run --release -p ngpemu-dev -- reload path/to/game.ngc 300
cargo run --release -p ngpemu-dev -- shot path/to/game.ngc 300 out.ppm
cargo run --release -p ngpemu-dev -- wav path/to/game.ngc 300 out.wav
cargo run --release -p ngpemu-dev -- diag path/to/game.ngc 180
cargo run --release -p ngpemu-dev -- trace path/to/game.ngc 50000
```

To compare against a BIOS dumped from your own Neo Geo Pocket hardware (dev-only; never distributed
or required):

```sh
cargo run --release -p ngpemu-dev --features firmware -- run path/to/game.ngc 600 --bios path/to/bios.rom
```

## Compatibility Lab (`ngpemu-lab`)

Check determinism and savestate reload fidelity across frames:

```sh
cargo run --release -p ngpemu-lab -- steady path/to/game.ngc --seconds 10
```

Run an automated compatibility sweep against a folder of your own games and print the summary:

```sh
cargo run --release -p ngpemu-lab -- sweep path/to/roms --jobs 8
cargo run --release -p ngpemu-lab -- summary
```
