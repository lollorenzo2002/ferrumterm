# FerrumTerm

FerrumTerm is a fast, modern, cross-platform terminal emulator built in Rust. It combines a native GUI with SSH, Telnet, serial, and tmux connectivity, tabbed sessions, split panes, workspaces, and secure secret storage — with a focus on performance, portability, and privacy.

## Features

| Feature | Description |
|---|---|
| Tabbed sessions | Open multiple terminal tabs in one window |
| Split panes | Split the terminal area horizontally and vertically |
| Workspaces | Save and restore named layouts of tabs and panes |
| Local shells | Run your system shell in a local PTY |
| SSH | Connect to remote hosts over SSH |
| SFTP / SCP | Browse and transfer remote files securely |
| Telnet | Connect to Telnet hosts (cleartext — use with caution) |
| Serial | Connect to serial devices (baud, parity, newline, hex modes) |
| tmux | Attach to and manage tmux sessions |
| SSH advanced | Host key verification, known_hosts, trust-on-first-use (TOFU) |
| Secret storage | Passwords and keys stored in the OS keychain |
| File transfer | Upload and download files over SFTP/SCP |
| Serial terminal | Dedicated serial console with hex view |
| Quake console | Drop-down terminal toggled with a global hotkey |
| UI features | Search, copy/paste, font selection, color themes |
| Notifications | Desktop notifications (opt-in, sanitized payloads) |
| Autocomplete | Command and path completion in the terminal |
| Settings | Persistent configuration via `config.toml` |
| Portable mode | Run from a self-contained `data/` folder on Windows |

## System requirements

| Component | Requirement |
|---|---|
| Rust | 1.88+ |
| Windows | Windows 10 or 11 |
| macOS | macOS 10.15+ |
| Linux | Any modern distribution with glibc and X11/Wayland |

## Installation from source

Clone the repository and build in release mode:

```bash
git clone https://github.com/lollorenzo2002/ferrumterm.git
cd ferrumterm
cargo build --release
cargo run --release
```

The compiled binary is placed in `target/release/ferrumterm`.

## First run

On first launch FerrumTerm creates its configuration directory under the platform config root:

| Platform | Config directory |
|---|---|
| Windows | `%APPDATA%\FerrumTerm\` |
| macOS | `~/Library/Application Support/FerrumTerm/` |
| Linux | `~/.config/ferrumterm/` |

A default `config.toml` is written on first run. Edit it to customize appearance, behavior, and connections.

## CLI usage

```bash
ferrumterm [options]
```

| Flag | Description | Example |
|---|---|---|
| `--command <cmd>` | Run a command instead of the default shell | `ferrumterm --command "htop"` |
| `--ssh <host[:port]>` | Open an SSH session to the given host | `ferrumterm --ssh utente@host:porta` |
| `--telnet <host[:port]>` | Open a Telnet session to the given host | `ferrumterm --telnet 192.168.1.100` |
| `--serial <device>` | Open a serial session on the given device | `ferrumterm --serial /dev/ttyUSB0` |
| `--tmux <session>` | Attach to a tmux session | `ferrumterm --tmux main` |
| `--help` | Show help and exit | `ferrumterm --help` |
| `--version` | Show version and exit | `ferrumterm --version` |

## Configuration

### Location

`config.toml` lives in the platform config directory (see First run above). In portable mode on Windows it lives next to the executable under `data/`.

### Example `config.toml`

```toml
[appearance]
theme = "dark"
font_family = "Fira Code"
font_size = 13.0
window_opacity = 1.0

[behavior]
confirm_on_close = true
scrollback_lines = 10000
bell_mode = "visual"
copy_on_select = false
quake_hotkey = "Ctrl+`"

[connections]
ssh_known_hosts = true
ssh_tofu = true
telnet_allow_cleartext = false
serial_default_baud = 115200
serial_default_parity = "none"
serial_default_newline = "crlf"
```

### Configuration fields

| Section | Field | Type | Default | Description |
|---|---|---|---|---|
| `appearance` | `theme` | string | `"dark"` | UI color theme (`dark`, `light`, `system`) |
| `appearance` | `font_family` | string | `"Fira Code"` | Terminal font family |
| `appearance` | `font_size` | float | `13.0` | Terminal font size in points |
| `appearance` | `window_opacity` | float | `1.0` | Window opacity (0.0–1.0) |
| `behavior` | `confirm_on_close` | bool | `true` | Confirm before closing multiple tabs |
| `behavior` | `scrollback_lines` | integer | `10000` | Number of scrollback lines to keep |
| `behavior` | `bell_mode` | string | `"visual"` | Bell behavior (`visual`, `audible`, `none`) |
| `behavior` | `copy_on_select` | bool | `false` | Automatically copy selected text |
| `behavior` | `quake_hotkey` | string | `` ``Ctrl+` `` `` | Global hotkey for the Quake console |
| `connections` | `ssh_known_hosts` | bool | `true` | Verify SSH host keys against known_hosts |
| `connections` | `ssh_tofu` | bool | `true` | Enable trust-on-first-use for new SSH hosts |
| `connections` | `telnet_allow_cleartext` | bool | `false` | Allow cleartext Telnet connections |
| `connections` | `serial_default_baud` | integer | `115200` | Default serial baud rate |
| `connections` | `serial_default_parity` | string | `"none"` | Default serial parity (`none`, `even`, `odd`) |
| `connections` | `serial_default_newline` | string | `"crlf"` | Default serial newline mode (`crlf`, `lf`, `cr`) |

## Security

- **Secret storage**: Passwords, SSH keys, and connection credentials are stored in the operating system's keychain (Windows Credential Manager, macOS Keychain, Linux Secret Service) rather than in plain-text config files.
- **SSH host key verification**: Every SSH host key is checked against `known_hosts`. New hosts are handled with trust-on-first-use (TOFU) and must be explicitly accepted before connecting.
- **Notifications**: Desktop notification payloads are sanitized before display — no raw terminal output or connection data is sent to the notification server.
- **Cleartext warning**: Telnet transmits data unencrypted. It is disabled by default and must be explicitly enabled in `config.toml`.

## Quake console

FerrumTerm includes a Quake-style drop-down console:

- **Default hotkey**: `` `Ctrl+` `` (backtick)
- **Behavior**: Pressing the hotkey toggles the terminal window visibility from any application. The window slides down from the top of the screen and hides again on the next press or on focus loss.
- **Wayland fallback**: On Wayland compositors without global hotkey support, the Quake console falls back to a docked window or a launcher entry; set `quake_hotkey` in `config.toml` to customize.

## Connections

### SSH

Connect to remote hosts with SSH. Host keys are verified against `known_hosts` with TOFU for new hosts. Authentication secrets are stored in the OS keychain.

### Telnet

Telnet is a cleartext protocol — all data, including passwords, is transmitted unencrypted. Telnet connections are disabled by default. Enable them only on trusted local networks by setting `telnet_allow_cleartext = true` in `config.toml`.

### Serial

Connect to serial devices such as microcontrollers and industrial equipment:

| Setting | Description | Example |
|---|---|---|
| Device | Serial port path | `/dev/ttyUSB0`, `COM3` |
| Baud rate | Bits per second | `115200` |
| Parity | Parity bit | `none`, `even`, `odd` |
| Newline | Line ending mode | `crlf`, `lf`, `cr` |
| Hex mode | Display bytes as hexadecimal | on/off |

### tmux

Attach to existing tmux sessions or create new ones. FerrumTerm multiplexes the tmux control socket into its tabbed interface.

## Remote file browser (SFTP/SCP)

Browse remote filesystems and transfer files over SFTP/SCP:

- Path traversal is blocked: `..` sequences and absolute paths outside the user's home directory are rejected.
- File permissions and ownership are preserved on upload/download.
- Transfers are encrypted over the SSH tunnel.

## Desktop notifications

Desktop notifications are opt-in and disabled by default. When enabled:

- Notification payloads are sanitized — only plain, user-visible text is sent.
- No terminal contents, connection data, or secrets are included.
- Grant notification permission when prompted by your desktop environment.

## Portable mode (Windows)

On Windows, FerrumTerm supports fully portable operation:

- **`data/` folder detection**: If a `data/` folder exists next to the executable, FerrumTerm uses it for all state instead of `%APPDATA%`.
- **ACL restriction**: The `data/` folder is access-controlled to the current user only.
- **Encrypted vault**: Secrets are stored in an encrypted vault within `data/`.
- **First-run warning**: The first launch in portable mode shows a warning that the `data/` folder contains all user state and should be backed up.

## Development

### Prerequisites

- Rust 1.88+ (pinned in `rust-toolchain.toml`)
- A C compiler and linker for PTY/terminal dependencies
- On Linux: `libssl-dev` or equivalent for SSH

### Commands

```bash
# Build all crates in release mode
cargo build --workspace --release

# Run the binary
cargo run --bin ferrumterm --release

# Run the test suite
cargo test --workspace

# Run clippy with warnings denied
cargo clippy --workspace -- -D warnings

# Check formatting
cargo fmt --check --workspace

# Run audit for vulnerable dependencies
cargo install cargo-audit
cargo audit
```

The project enforces an **80% line coverage** gate via `cargo-llvm-cov`:

```bash
cargo install cargo-llvm-cov
cargo llvm-cov --workspace --lcov --minimum 80%
```

### Crate structure

| Crate | Purpose |
|---|---|
| `ferrumterm` | Binary entry point |
| `ferrumterm-core` | PTY/terminal core (zellij-terminal, pty/conpty) |
| `ferrumterm-connect` | SSH connection layer |
| `ferrumterm-ui` | egui/eframe user interface |
| `ferrumterm-settings` | Settings persistence (TOML, keyring vault) |
| `ferrumterm-filetransfer` | SFTP file transfer |

## License

MIT

## Contributing

Contributions are welcome. Follow these guidelines:

1. Fork the repository and create a branch from `main`.
2. Make your changes with small, atomic commits using conventional commit messages (e.g. `feat(ui): add split pane support`).
3. Run `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, and `cargo fmt --check --workspace` before pushing.
4. Open a pull request against `main` with a clear description of the change.

## Support

Report bugs and request features on GitHub:

https://github.com/lollorenzo2002/ferrumterm/issues
