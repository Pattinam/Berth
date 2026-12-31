<h1><img src="assets/desktop/berth-tile.svg" width="48" align="center" alt=""> Berth</h1>

[![Check](https://github.com/Pattinam/berth/actions/workflows/check.yml/badge.svg?branch=main)](https://github.com/Pattinam/berth/actions/workflows/check.yml)
[![Check on a Mac](https://github.com/Pattinam/berth/actions/workflows/check-mac.yml/badge.svg?branch=main)](https://github.com/Pattinam/berth/actions/workflows/check-mac.yml)
[![Release](https://img.shields.io/github/v/release/Pattinam/berth?label=release&color=2468b4)](https://github.com/Pattinam/berth/releases/latest)
[![Packages for apt and yum](https://img.shields.io/badge/packages-apt%20%7C%20yum-1f8069)](https://software.arunc.dev)
[![Linux and macOS](https://img.shields.io/badge/runs%20on-Linux%20%7C%20macOS-c47a12)](#install-it)
[![Made with GPUI](https://img.shields.io/badge/made%20with-GPUI-8b4c94)](https://www.gpui.rs)
[![Rust 2024](https://img.shields.io/badge/Rust-2024-2468b4?logo=rust)](https://www.rust-lang.org)
[![For Podman](https://img.shields.io/badge/for-Podman-892ca0?logo=podman&logoColor=white)](https://podman.io)
[![License: Apache-2.0](https://img.shields.io/github/license/Pattinam/berth?color=869299)](LICENSE)

A fast desktop app for [Podman](https://podman.io) containers, grouped by project, on this computer and on others
you reach by SSH.

![Berth with three projects: each is a stack of boxes, one box for every 32 MB of memory](design/projects.png)

Each project is a stack on the deck, and one box is 32 MB of memory. Solid runs, striped is starting or stopping,
outlined is stopped. Below are the project's containers, with processor, memory, address and logs, all live.

- **Start, stop and restart** a project or one container. Containers start in the order they need each other, and each
  row says what it waits for. If one fails, Berth says why.
- **Stays in the tray** when its window is closed or minimised, with the links up. A click on the icon brings it back at
  once, and another puts it away. There is only
  one Berth at a time: a second start shows the first. Settings, Appearance says when; `Ctrl Q` ends it.
- **See what Berth itself uses**, in the settings under Usage: processor, memory, graphics card, and how quickly it
  and each Podman answer.
- **The logs of one container** with a click on it, where the logs are: nothing moves.
- **Open a container** with the arrow on its row, a double click or `Enter` for its figures as a graph, its logs and its settings. Drag across the graph to see the logs of
  that stretch of time. Secrets stay hidden until you ask.
- **A shell** in a container opens in your own terminal.
- **Images and volumes**: what they take, whose they are, and what can go. What any container has, even a stopped one,
  can not be chosen. A volume can be saved as a tar file first.
- **Get images, and newer ones.** `n` fetches what is newer for a project and then offers to make its containers anew,
  after a question: compose does it, or systemd for Quadlet's. On the page of images `n` asks the registries first, and
  fetches nothing until you say so. `a` gets any image by its name.
- **Run an image.** `r` on the page of images opens a sheet for a new container: its name, ports, folders and volumes,
  variables and command. It begins with what the image asks for, on ports that are free, and tells beside each line what
  it means. A port is open to this computer alone until you write it otherwise.
- **Build an image.** `b` finds your Containerfiles, on another computer too, and shows what Podman says while it
  builds. Close the sheet and it goes on; stop it, and what it was running ends as well.
- **Units of systemd (Quadlet).** Containers that systemd runs are started and stopped through it, and stay in the list
  while they are stopped, though Podman forgets them. A container shows its unit file beside its logs. `e` changes it:
  Quadlet checks what you wrote before anything is saved.

![One container open: its figures, a graph of the last hour, and its logs](design/container.png)

Stopping can be undone with one key. Deleting always asks, and so does stopping a whole project on another computer.
There is no button that deletes all volumes.

It is young, and will change.

## Install it

From a [repository of packages](https://github.com/pattinam/packages) for apt and yum, so that new versions come with the
updates of your system. For x86-64 processors.

Debian 12, Ubuntu 22.04 and later:

    sudo install -d /etc/apt/keyrings
    sudo curl -fsSo /etc/apt/keyrings/pattinam.asc https://software.arunc.dev/key.asc
    sudo curl -fsSo /etc/apt/sources.list.d/pattinam.sources https://software.arunc.dev/pattinam.sources
    sudo apt update && sudo apt install berth

Fedora, CentOS Stream 10 (`yum` or `dnf`, they are the same):

    sudo curl -fsSo /etc/yum.repos.d/pattinam.repo https://software.arunc.dev/pattinam.repo
    sudo yum install berth

Or take the `.deb` or `.rpm` from the [releases](https://github.com/pattinam/berth/releases) and install it by hand; then
no updates come by themselves.

### On a Mac

The [releases](https://github.com/pattinam/berth/releases) after 0.4.0 have a `.dmg` too, for macOS 12 and newer, on Apple's
processors and Intel's. It is tried on GitHub's Macs only, so tell what goes wrong on yours. Drag Berth to the
Applications. It is not signed with an Apple account, so the first time macOS says that "Berth" was not opened.
Press "Done", not "Move to Trash", and allow it in System Settings, Privacy & Security, with "Open Anyway".

Berth shows the containers of Podman's machine that is running (`podman machine start`). `Cmd` takes the place of `Ctrl`,
and the Dock that of the tray.

## Try it from the source

    git clone https://github.com/pattinam/berth && cd berth
    cargo run --release -- --demo     # two invented computers: try everything, nothing is real
    cargo run --release               # your own containers
    tools/install.sh                  # into ~/.local, with an entry in the menu; --remove takes it away

On Wayland the taskbar finds Berth's icon only once it is installed.

On a Mac: Xcode's command line tools and Rust, and `tools/package-mac.sh` makes the app.

On Linux it needs Wayland, a recent stable Rust (it is made with 1.100), and the usual headers. On Debian and
Ubuntu: `sudo apt install build-essential pkg-config libwayland-dev libxkbcommon-dev libfontconfig1-dev`.
For a desktop without Wayland add `libxkbcommon-x11-dev`, and build with `--features x11`.

Podman's socket has to be on, here (but on a Mac) and on every other computer: `systemctl --user enable --now podman.socket`

## Other computers

Settings, then Computers (or `~/.config/berth/settings.toml`):

    [[computers]]
    ssh = "attic"      # as you type it after ssh
    connect = true     # at the start; without it, when you choose it

Berth uses the SSH keys and settings you have, and opens no port.

## Where things are kept

Settings in `~/.config/berth/settings.toml`. What Berth has seen (colours, folders, the last use of memory) in
`~/.local/state/berth`. Copies of volumes in `~/berth-copies`, by computer; `podman volume import` puts one back.

## Keys

| | |
|---|---|
| `j` `k` or arrows | down, up |
| `h` `l` | projects, containers |
| `gg` `G` | first, last |
| `Enter` `Esc` | open a container, close it |
| `s` `r` `p` | start or stop, restart, pause; `r` on the page of images runs one |
| `u` | start again what was just stopped |
| `d` | delete; `y` or `n` answers |
| `t` `f` | a shell in the container, the project's folder |
| `n` | newer images: for the project, or on the page of images for all |
| `a` `b` | get an image by its name, build one |
| `Tab` `Ctrl Enter` | in a sheet: the next field, do it |
| `.` | everything that can be done with it |
| `Tab` `v` | logs, settings or unit file, show secrets |
| `e` `Ctrl S` | change its unit file, save it |
| `[` `]` | logs of the time before, after |
| `z` | the logs in full size, and back; there `h` `l` are the containers, `Tab` the next project, `j` `k` the lines |
| `Ctrl B` `Ctrl Shift B` | fold the projects into a strip, the containers beside an open one; again unfolds |
| `Shift K` `Shift J` | higher or lower logs under the list, `0` for the usual height |
| `Ctrl Home` `Ctrl End` | the oldest, the newest line of the logs; `Page Up` `Page Down` turn a page |
| `1` `2` `3` | projects, images, volumes |
| `Space` `c` | choose an image or a volume, save a copy |
| `/` `Ctrl F` | search what is on screen, in the settings too |
| `m` | the next computer |
| `o` | open the address |
| `Ctrl P` | find anything, run any command |
| `Ctrl +` `Ctrl -` | larger or smaller text, `Ctrl 0` for the usual size |
| `Ctrl ,` | settings |
| `?` | all the keys |
| `Ctrl W` or `Alt F4`, `Ctrl Q` | close the window (Berth stays in the tray), end Berth |

## The rest

Berth exists once more in [Blood](https://blood-lang.org): [berth-blood](https://github.com/pattinam/berth-blood).

`DESIGN.md` says how it should look and behave, `CONTRIBUTING.md` how to work on it, `tools/` holds the scripts.

Berth is free software under the Apache License 2.0. Parts of its window come from
[BoltTorrent](https://github.com/Piwqust/BoltTorrent) 2.4.1 by Piwqust; `NOTICE` names everyone's work.
