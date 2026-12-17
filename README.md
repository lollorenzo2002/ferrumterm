# FerrumTerm

A fast, modern, cross-platform terminal emulator written in native Rust.

FerrumTerm is a daily-driver terminal emulator inspired by Tabby and WindTerm,
targeting Linux (primary) and Windows. It features tabbed sessions, nested split
panes, saved workspaces, SSH/SFTP/Telnet/Serial connections, a Quake-style
drop-down console, and an encrypted secret vault.

## Status

Early development (pre-v0.1.0). Not yet suitable for daily use.

## Features (planned / in progress)

- Tabbed sessions with nested split panes
- Local shells: bash, zsh, fish (Linux); PowerShell, CMD, WSL, Git Bash (Windows)
- Connection manager: SSH, SFTP, Telnet, Serial, tmux integration
- Saved sessions with tags/folders and auto-reconnect
- SSH jump hosts, port forwarding (local/remote/dynamic), X11 + agent forwarding
- Encrypted vault + OS keychain integration (Linux Secret Service, Windows Credential Manager)
- Quake-style drop-down console (global hotkey)
- Workspace persistence & session recovery
- Truecolor, full Unicode, dark mode, copy-on-select
- Desktop notifications on command finish
- Portable data mode on Windows (`data/` folder next to the executable)

## Building

Requires Rust (stable) and a C toolchain.

```bash
cargo build --release
```

## License

MIT — see [LICENSE](LICENSE).
