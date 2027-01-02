//! Podman's own machine on a Mac and on Windows: a small Linux with its own memory and processors, and with the socket
//! that berth speaks to.

use std::{
    io,
    path::PathBuf,
    process::{Child, Stdio},
};

use crate::away::program;

/// Adds the folders to those where programs are looked for. To be called before there is another thread.
pub fn find_programs(folders: impl IntoIterator<Item = PathBuf>) {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut all: Vec<PathBuf> = std::env::split_paths(&path).collect();
    all.extend(folders.into_iter().filter(|f| !all.contains(f)).collect::<Vec<_>>());
    if let Ok(new) = std::env::join_paths(all) {
        // SAFETY: no other thread reads it yet.
        unsafe { std::env::set_var("PATH", new) };
    }
}

/// The virtual machine that Podman runs in.
#[derive(Debug, PartialEq)]
pub struct Machine {
    name: String,
    processors: u32,
    pub socket: PathBuf,
}

fn ask(args: &[&str]) -> io::Result<String> {
    let out = program("podman").args(args).stdin(Stdio::null()).output().map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => io::Error::other("Podman was not found. See podman.io for how to install it"),
        _ => e,
    })?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(io::Error::other(why.lines().next().unwrap_or("Podman did not answer").to_owned()))
}

/// The machine that runs. `all`: a line for each, with its name and whether it does.
fn running(all: &str) -> io::Result<String> {
    let mut there = all.lines().filter_map(|l| l.split_once('\t')).peekable();
    if there.peek().is_none() {
        return Err(io::Error::other(
            "Podman has no machine yet. Make it with: podman machine init, and then podman machine start",
        ));
    }
    let one = there.find(|(_, runs)| runs.trim() == "true");
    // The usual one has a star behind its name.
    one.map(|(name, _)| name.trim_end_matches('*').to_owned())
        .ok_or_else(|| io::Error::other("Podman's machine is off. Start it with: podman machine start"))
}

fn read(name: &str, said: &str) -> Option<Machine> {
    let (processors, socket) = said.trim_end().split_once('\t')?;
    let socket = PathBuf::from(socket);
    socket.is_absolute().then_some(Machine { name: name.into(), processors: processors.parse().ok()?, socket })
}

pub fn machine() -> io::Result<Machine> {
    let name = running(&ask(&["machine", "list", "--format", "{{.Name}}\t{{.Running}}"])?)?;
    // On Windows it is a named pipe.
    let what = if cfg!(windows) {
        "{{.Resources.CPUs}}\t{{.ConnectionInfo.PodmanPipe.Path}}"
    } else {
        "{{.Resources.CPUs}}\t{{.ConnectionInfo.PodmanSocket.Path}}"
    };
    let said = ask(&["machine", "inspect", "--format", what, &name])?;
    read(&name, &said).ok_or_else(|| io::Error::other("Podman did not say where its machine's socket is"))
}

/// Tells how much memory is free in the machine, until it is dropped.
pub struct Rooms(Child);

impl Machine {
    /// `script`: as for a computer through SSH.
    pub fn rooms(&self, script: &str, tell: crate::machine::Tell) -> io::Result<Rooms> {
        let mut c = program("podman");
        c.args(["machine", "ssh", &self.name, script]);
        let mut rooms = Rooms(c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?);
        if let Some(out) = rooms.0.stdout.take() {
            let n = self.processors;
            std::thread::Builder::new().name("berth-room".into()).spawn(move || crate::machine::rooms(out, n, tell))?;
        }
        Ok(rooms)
    }
}

impl Drop for Rooms {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_machine_that_runs_is_found() {
        assert_eq!(running("small\tfalse\npodman-machine-default*\ttrue\n").unwrap(), "podman-machine-default");
        assert!(running("podman-machine-default*\tfalse\n").unwrap_err().to_string().contains("podman machine start"));
        assert!(running("").unwrap_err().to_string().contains("podman machine init"));
        #[cfg(windows)]
        assert!(read("small", "5\t\\\\.\\pipe\\podman-small\n").is_some());
        #[cfg(unix)]
        let m = read("small", "5\t/var/folders/a b/T/podman/small-api.sock\n").unwrap();
        #[cfg(unix)]
        assert_eq!((m.processors, m.socket.to_str().unwrap()), (5, "/var/folders/a b/T/podman/small-api.sock"));
        assert_eq!(read("small", "5\t<no value>\n"), None);
    }
}
