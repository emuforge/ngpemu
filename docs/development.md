# Development

How to build, check, and test `ngpemu`.

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml` (edition 2024, MSRV 1.90).
- `cargo-deny` (`cargo install cargo-deny`) for license and advisory checks.
- `forge-docs` (from `emuforge/forge`) for Markdown documentation checks.

## Checks

Run every CI check locally:

```sh
./tools/check.sh
```

Or run individual steps (`format`, `clippy`, `tests`, `licenses`, `markdown`):

```sh
./tools/check.sh format clippy tests
```
