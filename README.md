# FerrumTerm

FerrumTerm is a cross-platform terminal emulator with SSH connectivity, file transfer, and settings management, built in Rust with an egui/eframe GUI.

## Crates

- `ferrumterm` — binary entry point
- `ferrumterm-core` — PTY/terminal core (zellij-terminal, pty/conpty)
- `ferrumterm-connect` — SSH connection layer
- `ferrumterm-ui` — egui/eframe user interface
- `ferrumterm-settings` — settings persistence (TOML, keyring vault)
- `ferrumterm-filetransfer` — SFTP file transfer

## Build

```bash
cargo build --workspace
```

## Run

```bash
cargo run --bin ferrumterm
```

## Test

```bash
cargo test --workspace
```

The project enforces an **80% line coverage** gate via `cargo-llvm-cov`:

```bash
cargo install cargo-llvm-cov
cargo llvm-cov --workspace --lcov --minimum 80%
```

## Clippy

```bash
cargo clippy --workspace -- -D warnings
```

## Format

```bash
cargo fmt --check --workspace
```

## Toolchain

MSRV is **1.85**, pinned in `rust-toolchain.toml` and each crate's `rust-version`.
