# Development

How to build, check, and test ngpemu.

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml` (edition 2024, MSRV 1.90).
- `cargo-deny` (`cargo install --locked cargo-deny`) for license and advisory checks.
- `forge-docs` (`cargo install --locked --git https://github.com/emuforge/forge forge-docs`) for
  Markdown documentation checks.

## Building apps and cores

```sh
# Full workspace release build
cargo build --workspace --release

# Standalone app (default features: activity, lcd)
cargo run --release -p ngpemu -- path/to/game.ngc

# Pure core app without optional LCD extras
cargo build --release -p ngpemu --no-default-features

# Dual-export libretro + forge-c core (target/release/libngpemu_libretro.so / .dylib / .dll)
cargo build --release -p ngpemu-libretro

# WebAssembly core (target/wasm32-unknown-unknown/release/ngpemu_wasm.wasm)
cargo build --release -p ngpemu-wasm --target wasm32-unknown-unknown
```

For full controls, settings, and platform packaging details, see [Using ngpemu](using.md) and
[Releasing](releasing.md).

## Checks

Run every CI check locally before pushing:

```sh
./tools/check.sh
```

Or run individual checks (`format`, `clippy`, `tests`, `bins`, `licenses`, `markdown`):

```sh
./tools/check.sh format clippy tests bins markdown
```

## Developer CLI (`ngpemu-dev`)

`apps/ngpemu-dev` provides headless bring-up, benchmarking, determinism/savestate checks, and
debugging subcommands:

```sh
cargo run --release -p ngpemu-dev -- run path/to/game.ngc 600
cargo run --release -p ngpemu-dev -- core path/to/game.ngc 600
cargo run --release -p ngpemu-dev -- verify path/to/game.ngc 300
cargo run --release -p ngpemu-dev -- reload path/to/game.ngc 300
cargo run --release -p ngpemu-dev -- shot path/to/game.ngc 300 out.ppm
cargo run --release -p ngpemu-dev -- wav path/to/game.ngc 300 out.wav
cargo run --release -p ngpemu-dev -- diag path/to/game.ngc 180
cargo run --release -p ngpemu-dev -- trace path/to/game.ngc 50000
```

To compare against a 64 KiB BIOS dumped from your own Neo Geo Pocket hardware (dev-only; never
distributed or required), pass `--firmware PATH` before the subcommand with `--features firmware`:

```sh
cargo run --release -p ngpemu-dev --features firmware -- --firmware path/to/bios.rom run path/to/game.ngc 600
```

## Compatibility lab (`ngpemu-lab`)

Check determinism and savestate reload fidelity across frames:

```sh
cargo run --release -p ngpemu-lab -- steady path/to/game.ngc --seconds 10
```

Run an automated compatibility sweep against a folder of your own games and print the summary:

```sh
cargo run --release -p ngpemu-lab -- sweep path/to/roms --jobs 8
cargo run --release -p ngpemu-lab -- summary
cargo run --release -p ngpemu-lab -- identify path/to/game.ngc
```

## Benchmarking and documentation

- **Benchmarks:** See [Performance](performance.md) for benchmark commands and optimization rules.
- **Rustdoc:** `cargo doc --workspace --no-deps` builds API docs locally (not published to the site).
- **Markdown docs:** Every page in `docs/` is validated by `forge-docs check .` (part of
  `tools/check.sh`).
