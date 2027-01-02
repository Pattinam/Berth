//! One berth at a time: a second one asks the first to show itself, and ends.
//!
//! Whoever holds the lock on a file in the user's runtime folder is the first, and listens at a
//! socket beside it. The system lets go of the lock however a program ends, so nothing is left
//! standing in the way after a crash.

use std::{
    fs::File,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::wire::{Listener, Wire};

/// How long a first one that starts or ends just now is waited for.
const PATIENCE: Duration = Duration::from_secs(3);

/// Held by the first one as long as it runs.
pub struct Door {
    lock: File,
    listener: Listener,
}

pub enum Start {
    First(Door),
    /// Another one runs, and has shown itself.
    Second,
    /// There is no place to agree on it. Better two than none.
    Alone,
}

/// `leave`: what lets the other one's window come to the front, if the desktop gave us that.
pub fn start(name: &str, leave: Option<&str>) -> Start {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute());
    // A Mac has a folder for each user's passing things, and no name for it.
    #[cfg(target_os = "macos")]
    let folder = folder.or_else(|| Some(std::env::temp_dir()));
    #[cfg(windows)]
    let folder = folder.or_else(|| {
        let own = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Berth");
        std::fs::create_dir_all(&own).ok().map(|()| own)
    });
    folder.map_or(Start::Alone, |f| start_in(&f, name, leave, PATIENCE))
}

fn start_in(folder: &Path, name: &str, leave: Option<&str>, patience: Duration) -> Start {
    let socket = folder.join(format!("{name}.sock"));
    let until = Instant::now() + patience;
    loop {
        // Windows locks only what may be read.
        let Ok(lock) = File::options().create(true).read(true).append(true).open(folder.join(format!("{name}.lock")))
        else {
            return Start::Alone;
        };
        if lock.try_lock().is_ok() {
            // Nobody listens there any more: we have the lock.
            let _ = std::fs::remove_file(&socket);
            return Listener::bind(&socket).map_or(Start::Alone, |listener| Start::First(Door { lock, listener }));
        }
        if knock(&socket, leave).is_ok() {
            return Start::Second;
        }
        if Instant::now() > until {
            eprintln!("Berth runs already, but does not answer.");
            return Start::Second;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn knock(socket: &Path, leave: Option<&str>) -> std::io::Result<()> {
    #[cfg(windows)]
    crate::win::let_forward();
    let mut to = Wire::connect(socket)?;
    to.set_patience(Some(Duration::from_secs(1)))?;
    writeln!(to, "show {}", leave.unwrap_or_default())?;
    let mut answer = [0; 3];
    to.read_exact(&mut answer)?;
    if &answer == b"yes" { Ok(()) } else { Err(std::io::ErrorKind::InvalidData.into()) }
}

impl Door {
    /// Calls `show` for each one that comes, on a thread of its own, until the program ends.
    pub fn open(self, show: impl Fn(Option<String>) + Send + 'static) {
        let Door { lock, listener } = self;
        let work = move || {
            // Held as long as somebody answers here.
            let _lock = lock;
            loop {
                let Ok(mut from) = listener.accept() else {
                    // Out of something for a moment, perhaps.
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                let _ = from.set_patience(Some(Duration::from_secs(1)));
                let mut line = String::new();
                let read = BufReader::new((&mut from).take(4096)).read_line(&mut line);
                if let (Ok(_), Some(leave)) = (read, line.strip_prefix("show ")) {
                    let leave = leave.trim();
                    show((!leave.is_empty()).then(|| leave.to_owned()));
                    let _ = from.write_all(b"yes");
                }
            }
        };
        std::thread::Builder::new().name("berth-door".into()).spawn(work).expect("a thread");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_shows_the_first_and_ends() {
        let folder = std::env::temp_dir().join(format!("berth-single-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let soon = Duration::from_millis(200);
        // What a crash has left is no hindrance.
        std::fs::write(folder.join("b.sock"), "").unwrap();
        let Start::First(door) = start_in(&folder, "b", None, soon) else { panic!("nobody else is there") };
        // One that has the lock and does not listen yet is still the first.
        assert!(matches!(start_in(&folder, "b", None, soon), Start::Second));
        let (tell, told) = std::sync::mpsc::channel();
        door.open(move |leave| tell.send(leave).unwrap());
        assert!(matches!(start_in(&folder, "b", Some("a token"), soon), Start::Second));
        // The one that got no answer is heard as well: it stood at the door.
        let all: Vec<_> = std::iter::from_fn(|| told.recv_timeout(soon).ok()).collect();
        assert_eq!(all.last(), Some(&Some("a token".to_owned())));
        // The demo is another program.
        assert!(matches!(start_in(&folder, "b-demo", None, soon), Start::First(_)));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
