<h1><img src="assets/desktop/berth-tile.svg" width="48" align="center" alt=""> Berth</h1>

[![Check](https://github.com/Pattinam/berth/actions/workflows/check.yml/badge.svg?branch=main)](https://github.com/Pattinam/berth/actions/workflows/check.yml)
[![Check on a Mac](https://github.com/Pattinam/berth/actions/workflows/check-mac.yml/badge.svg?branch=main)](https://github.com/Pattinam/berth/actions/workflows/check-mac.yml)
[![Check on Windows](https://github.com/Pattinam/berth/actions/workflows/check-windows.yml/badge.svg?branch=main)](https://github.com/Pattinam/berth/actions/workflows/check-windows.yml)
[![Release](https://img.shields.io/github/v/release/Pattinam/berth?label=release&color=2468b4)](https://github.com/Pattinam/berth/releases/latest)
[![Packages for apt and yum](https://img.shields.io/badge/packages-apt%20%7C%20yum-1f8069)](https://software.arunc.dev)
[![Linux, macOS and Windows](https://img.shields.io/badge/runs%20on-Linux%20%7C%20macOS%20%7C%20Windows-c47a12)](#install-it)
[![Made with GPUI](https://img.shields.io/badge/made%20with-GPUI-8b4c94)](https://www.gpui.rs)
[![Rust 2024](https://img.shields.io/badge/Rust-2024-2468b4?logo=rust)](https://www.rust-lang.org)
[![For Podman](https://img.shields.io/badge/for-Podman-892ca0?logo=podman&logoColor=white)](https://podman.io)
[![License: Apache-2.0](https://img.shields.io/github/license/Pattinam/berth?color=869299)](LICENSE)

A fast desktop app for [Podman](https://podman.io) containers, grouped by project, on your box and others over SSH.

![Berth with three projects, their containers, and their logs](design/projects.png)

## Berth or Podman Desktop?

[Podman Desktop](https://podman-desktop.io) is a large tool for developing with containers and Kubernetes. Berth is a small
one that does less: it shows what your projects run, with live logs, and starts, stops and updates it with a key or a click.

| | Berth | Podman Desktop |
|---|---|---|
| Runs on | Linux, macOS, Windows (new) | Linux, macOS, Windows |
| Made with | Rust and GPUI | TypeScript and Electron |
| Download for Linux | 17 MB | 114 MB (Flatpak) |
| Works with | Podman | Podman, Docker, and others |
| Sets up Podman and keeps it up to date | no, but apt and yum bring it along | yes |
| Kubernetes and pods | no | yes |
| Pushes images to a registry | no | yes |
| Extensions | no | yes |
| systemd units (Quadlet) | built in | with an extension |
| Other computers over SSH | built in, with your SSH settings; not from Windows | built in, off at first, needs an ed25519 key |
| License | Apache-2.0 | Apache-2.0 |

Berth 0.6.0 and Podman Desktop 1.31.0, as of 2027-01-01. Berth is young, and will change.

## Install it

Berth needs Podman, with its socket on: `systemctl --user enable --now podman.socket` (not on a Mac or Windows).

**Debian 12, Ubuntu 22.04 and later** (x86-64)

    sudo install -d /etc/apt/keyrings
    sudo curl -fsSo /etc/apt/keyrings/pattinam.asc https://software.arunc.dev/key.asc
    sudo curl -fsSo /etc/apt/sources.list.d/pattinam.sources https://software.arunc.dev/pattinam.sources
    sudo apt update && sudo apt install berth

**Fedora, CentOS Stream 10** (x86-64)

    sudo curl -fsSo /etc/yum.repos.d/pattinam.repo https://software.arunc.dev/pattinam.repo
    sudo yum install berth

Or take a `.deb` or `.rpm` from the [releases](https://github.com/pattinam/berth/releases). Those do not update by themselves.

**macOS 12 and later:** take the `.dmg` from the releases. It is not signed with an Apple account, so macOS blocks the
first start: press "Done", not "Move to Trash", then "Open Anyway" in System Settings, Privacy & Security. Berth shows the
containers of the Podman machine that is running. It was tried on GitHub's Macs only, so please tell what goes wrong on yours.

**Windows 10 (1809) and later** (x86-64): take the `-setup.exe` from the releases. It is not signed, so Windows blocks the
first start: choose "More info", then "Run anyway". Berth shows the containers of the Podman machine that is running. It
can not reach other computers from Windows yet. Berth is new there, so please
[open an issue](https://github.com/Pattinam/Berth/issues) when something goes wrong.

## Use it

![One container open: its figures, a graph of the last hour, and its logs](design/container.png)

Everything works with the mouse, and everything has a key. These are enough to begin; `?` shows them all.

| Key | |
|---|---|
| `h` `j` `k` `l` or arrows | move around |
| `Enter` `Esc` | open a container, close it |
| `s` `r` | start or stop, restart |
| `u` | undo a stop |
| `t` | a shell in the container |
| `z` | logs in full size, and back |
| `n` | get newer images |
| `m` | next computer |
| `Ctrl P` | find anything, run any command |
| `Ctrl Q` | quit; closing the window leaves Berth in the tray |

On a Mac, `Cmd` takes the place of `Ctrl`, and the Dock that of the tray.

**Another computer:** add it in Settings, Computers, by the name you type after `ssh`. Podman's socket has to be on there too.

**Files:** settings are in `~/.config/berth/settings.toml` (on Windows `%APPDATA%\berth\settings.toml`), saved copies of volumes in `~/berth-copies`.

## Build it

    git clone https://github.com/pattinam/berth && cd berth
    cargo run --release -- --demo     # two invented computers: try everything, nothing is real
    cargo run --release               # your own containers
    cargo test                        # needs no Podman
    tools/install.sh                  # into ~/.local, with an entry in the menu; --remove takes it away

You need a recent stable Rust (it is made with 1.100). On Debian and Ubuntu also:

    sudo apt install build-essential pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev

For a desktop without Wayland, add `libxkbcommon-x11-dev` and build with `--features x11`. On a Mac you need Xcode's command
line tools, and `tools/package-mac.sh` makes the app. On Windows you need Microsoft's C++ build
tools, and `tools/package-windows.ps1` makes the installer.

To change something, start with [CONTRIBUTING.md](CONTRIBUTING.md): it says what each file does and how to test.
[DESIGN.md](DESIGN.md) says how Berth should look and behave.

## License

Copyright 2026-2027 Arun Chandrasekaran. Apache 2.0, see [LICENSE](LICENSE). Parts of the window come from
[BoltTorrent](https://github.com/Piwqust/BoltTorrent) 2.4.1 by Piwqust; [NOTICE](NOTICE) names everyone's work.

There is also a Berth written in [Blood](https://blood-lang.org): [berth-blood](https://github.com/pattinam/berth-blood).
