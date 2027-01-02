//! What is different on a Mac.
//!
//! Podman runs in a small virtual machine there, which has its own socket, memory and processors. A program
//! without a window stays in the Dock, which so takes the place of the tray.

use std::{
    ffi::c_void,
    io,
    mem::size_of,
    os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use async_channel::Sender;
use gpui_kit::{App, Menu, MenuItem};

use crate::{
    app::{CloseWindow, Minimize, Quit, Settings},
    away::quote,
    home::{self, Asked},
    own::{Look, spent},
};

/// Where Podman is, for a program that the Finder starts is told only of the system's own folders.
pub const FOLDERS: [&str; 3] = ["/opt/podman/bin", "/opt/homebrew/bin", "/usr/local/bin"];

/// The menu at the top of the screen. Its choices are there without a window too.
pub fn menu(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| home::quit(cx));
    cx.on_action(|_: &Settings, cx| home::show(None, cx));
    cx.on_action(|_: &Minimize, cx| {
        if let Some(w) = cx.active_window() {
            // The window is in use while it hands the key on.
            cx.defer(move |cx| {
                let _ = w.update(cx, |_, window, _| window.minimize_window());
            });
        }
    });
    cx.set_menus([
        Menu::new("Berth").items([
            MenuItem::action("Settings…", Settings),
            MenuItem::separator(),
            MenuItem::action("Quit Berth", Quit),
        ]),
        Menu::new("Window")
            .items([MenuItem::action("Minimize", Minimize), MenuItem::action("Close Window", CloseWindow)]),
    ]);
}

/// The Dock is always there, and shows Berth as long as it runs.
pub fn put_up(_: String, _: Vec<String>, to: Sender<Asked>) -> Sender<Vec<String>> {
    let _ = to.try_send(Asked::Panel(true));
    async_channel::unbounded().0
}

// ---- what opens outside berth --------------------------------------------------------------------

/// The terminals that run a file they are given: the program, its name, and where it may be.
const TERMINALS: [(&str, &str, &[&str]); 2] = [
    ("Terminal", "Terminal", &["/System/Applications/Utilities/Terminal.app"]),
    ("iTerm", "iTerm", &["/Applications/iTerm.app"]),
];

pub fn terminals() -> Vec<(&'static str, &'static str)> {
    let there = |all: &&[&str]| all.iter().any(|p| Path::new(p).is_dir());
    TERMINALS.iter().filter(|(.., places)| there(places)).map(|(p, n, _)| (*p, *n)).collect()
}

/// What a terminal is to run, as a file. It takes itself away first.
fn script(folder: Option<&Path>, command: &[String], path: &str) -> String {
    let words = command.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" ");
    let go = folder.map_or(String::new(), |f| format!("cd {} || exit\n", quote(&f.to_string_lossy())));
    format!("#!/bin/sh\nrm -f -- \"$0\"\nexport PATH={}\n{go}clear\nexec {words}\n", quote(path))
}

/// A terminal cannot be handed a command without the user's leave to control it. A file it opens like any other.
pub fn to_run(folder: Option<&Path>, command: &[String]) -> io::Result<PathBuf> {
    static NTH: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join("berth");
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    let file = dir.join(format!("{}-{}.command", std::process::id(), NTH.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_file(&file);
    let mut to = std::fs::File::options().write(true).create_new(true).mode(0o700).open(&file)?;
    let path = std::env::var("PATH").unwrap_or_default();
    io::Write::write_all(&mut to, script(folder, command, &path).as_bytes())?;
    Ok(file)
}

// ---- what berth itself uses ----------------------------------------------------------------------

fn usage(pid: i32) -> Option<libc::rusage_info_v4> {
    // SAFETY: a structure of numbers only.
    let mut info: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    // SAFETY: the system writes what this version of the structure has room for.
    let end = unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut info).cast()) };
    (end == 0).then_some(info)
}

/// The system counts a program's time in ticks of its own clock.
#[allow(deprecated)]
fn time(ticks: u64) -> Duration {
    let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
    // SAFETY: the system writes into `base`, which lives until then.
    unsafe { libc::mach_timebase_info(&mut base) };
    Duration::from_nanos((ticks as u128 * base.numer as u128 / base.denom.max(1) as u128) as u64)
}

fn threads(pid: i32) -> Option<usize> {
    // SAFETY: a structure of numbers only.
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_taskinfo>() as i32;
    // SAFETY: the system is told how much room there is.
    let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKINFO, 0, (&raw mut info).cast(), size) };
    (got == size).then_some(info.pti_threadnum as usize)
}

/// The SSH programs that berth has started.
fn ssh() -> Vec<i32> {
    let mut all = [0i32; 256];
    // SAFETY: the system is told how much room there is.
    let n = unsafe { libc::proc_listchildpids(libc::getpid(), all.as_mut_ptr().cast(), size_of_val(&all) as i32) };
    let is_ssh = |pid: &i32| {
        let mut name = [0u8; 64];
        // SAFETY: as above.
        let n = unsafe { libc::proc_name(*pid, name.as_mut_ptr().cast::<c_void>(), name.len() as u32) };
        n > 0 && &name[..n as usize] == b"ssh"
    };
    all[..n.clamp(0, 256) as usize].iter().copied().filter(|p| *p > 0).filter(is_ssh).collect()
}

/// As the Activity Monitor tells it. What the graphics card does is told to nobody.
pub fn look() -> Option<Look> {
    let pid = std::process::id() as i32;
    let own = usage(pid)?;
    let mut look = Look {
        at: jiff::Timestamp::now().as_millisecond(),
        cpu: spent()?,
        memory: own.ri_phys_footprint,
        most: own.ri_lifetime_max_phys_footprint,
        threads: threads(pid).unwrap_or(0),
        files: std::fs::read_dir("/dev/fd").map_or(0, Iterator::count),
        ..Look::default()
    };
    for u in ssh().into_iter().filter_map(usage) {
        look.ssh += 1;
        look.ssh_memory += u.ri_phys_footprint;
        look.ssh_cpu += time(u.ri_user_time + u.ri_system_time);
    }
    Some(look)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_runs_the_file_and_nothing_is_left_of_it() {
        let words = ["printf", "%s|%s", "it's $HOME", "b"].map(str::to_owned);
        let file = to_run(Some(Path::new("/usr")), &words).unwrap();
        let out = std::process::Command::new(&file).env("TERM", "dumb").output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).ends_with("it's $HOME|b"), "{out:?}");
        assert!(!file.exists());
    }

    #[test]
    fn programs_are_found_where_podman_puts_itself() {
        let path = std::env::var("PATH").unwrap();
        assert!(script(None, &["podman".into()], &path).contains("exec 'podman'"));
        assert!(terminals().contains(&("Terminal", "Terminal")));
    }
}
