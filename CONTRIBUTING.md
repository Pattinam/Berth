# Working on Berth

Thank you for looking. Read `DESIGN.md` first: it is short, and holds the decisions.

## Where things are (`src`)

| | |
|---|---|
| `podman/` | asks Podman over its socket, tells it what to do, and reads the answers |
| `projects.rs` | which container belongs to which project |
| `machine.rs` | one computer: its socket or SSH tunnel, and the threads that listen. It tells `News` |
| `wire.rs` | the connection to Podman: a Unix socket, or a named pipe on Windows |
| `app.rs` | what Berth knows, and what each key and each piece of news does |
| `act.rs` | starts, stops and deletes containers, in the order they need each other |
| `stores.rs` | reads images and volumes, deletes them, saves copies |
| `away.rs` | opens a terminal or a folder |
| `doing.rs` | what is asked before something is done, how far it is, and what is said afterwards |
| `bar.rs` `project.rs` `drawer.rs` `shelf.rs` `finder.rs` `settings.rs` | what is on screen |
| `hint.rs` | the words beside the pointer that rests on a button with only an icon |
| `side.rs` | the list of projects, and the strips into which it and the containers fold |
| `logs.rs` | the lines, their scroll bar, and the logs in full size |
| `own.rs` | what Berth itself uses, read from `/proc/self`, and how quickly it answers |
| `home.rs` `tray.rs` `single.rs` | the window coming and going, the icon in the tray, and only one Berth at a time |
| `vm.rs` | the machine that Podman runs in, on a Mac and on Windows |
| `mac.rs` | what is different on a Mac: the menu, the terminals |
| `win.rs` | what is different on Windows: the icon in the tray, what Berth itself uses |
| `deck.rs` | how boxes are laid out and drawn |
| `motion.rs` `theme.rs` `chrome.rs` | movement, colors and letters, the window's frame |
| `demo.rs` | two invented computers, for `--demo`, the tests and the pictures |

News goes one way: a thread hears from Podman, sends `News`, `Berth::hear` takes it in, and only if something
changed is a picture drawn. Nothing on the window's own thread waits for Podman or for SSH. What is done to containers
goes the same way: a thread does it, and tells each `Step`.

## Before you send a change

    cargo fmt
    cargo clippy --all-targets -- -D warnings
    cargo test

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org): `feat: …`, `fix: …`, `docs: …`.

The tests press keys and click in a window without a screen, and need no Podman. If the change can be seen, take the
pictures again and look at them:

    cargo test pictures -- --ignored          # every screen, to design/now/, which Git ignores
    cargo test for_the_readme -- --ignored    # the two pictures of the README: only when they are out of date

If it starts, stops or deletes something, try it on containers made for that, in a Podman of their own:

    tools/test-podman.sh cargo test real -- --ignored --skip real_computer
    tools/test-podman.sh tools/desktop.sh --own-home --socket '$BERTH_TEST_SOCKET' --press 'key:s wait:3' \
        /tmp/berth.png target/release/berth

What has to do with systemd, or goes through SSH, is tried on a computer of its own, which is a container:

    tools/test-computer.sh cargo test real_computer -- --ignored
    tools/test-computer.sh tools/desktop.sh --computer attic --press 'key:m wait:2 key:l key:s wait:3' \
        /tmp/berth.png target/release/berth

Nobody here has a Mac or Windows. GitHub's run the tests with each change, and the Actions `mac` and `windows`, started by
hand, make a `.dmg` and an installer to try. The code for Windows can be checked on Linux, with `llvm-rc` in the `PATH`:

    rustup target add x86_64-pc-windows-msvc
    cargo clippy --target x86_64-pc-windows-msvc --all-targets -- -D warnings

## Rules that are easy to miss

- **Nothing on screen is dead.** No button for what does not work yet.
- **Everything has a key**, and is in `Ctrl P`.
- **Fast.** Movements stay under 0.2 s and nothing waits for them (a test holds this). No picture is drawn when
  nothing changed.
- **Do not try changes on real containers.** What starts, stops or deletes is tried only with
  `tools/test-podman.sh` or `tools/test-computer.sh`.
- **Deleting is asked for**, and answered with `y` or a click, never with Enter.
- **No real names** of projects, computers or people in code, tests or pictures. The demo has some to use.
- Code taken from elsewhere is named at the top of its file and in `NOTICE`, and its license has to fit Apache 2.0. So nothing of
  BoltTorrent after 2.4.1, for it is under the GPL since then.

## Tools

Each says at its top how it is used.

- `tools/desktop.sh` runs a program in a private desktop that is not on your screen, and takes a picture of it.
- `tools/press.py` presses keys and moves the mouse in that desktop (`--press`), as a person would.
- `tools/tray.py` is a tray for that desktop: it clicks Berth's icon and chooses from its menu.
- `tools/test-podman.sh` makes a second Podman with containers to break, and takes it away again.
- `tools/test-computer.sh` makes another computer to reach by SSH, with systemd and units of Quadlet. It is a container.
- `tools/install.sh` puts Berth among your programs.
- `tools/package.sh` makes the `.deb` and the `.rpm`, in a container with an older Ubuntu. A tag such as `v0.2.0`, the
  version in `Cargo.toml`, makes a release of them; [packages](https://github.com/pattinam/packages) takes them from there.
- `tools/measure.sh` tells the time to the first picture, and processor and memory while idle.
- `tools/cut-fonts.py` cuts the still fonts out of the variable Archivo.
- `cargo test --release speed -- --ignored --nocapture` measures how fast keys are answered with a lot on screen.
