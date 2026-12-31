//! A computer with Podman on it: this one by its socket, another by the same socket through SSH.
//!
//! Every wait happens on a thread of its own, and the window only hears of what has changed.

use std::{
    io::{BufRead, BufReader, Read},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

#[cfg(target_os = "linux")]
use std::os::unix::process::CommandExt;

use crate::podman::{self, API, Container, Room, Said, Sample, http};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Here,
    /// A name that `ssh` knows.
    Ssh(String),
}

#[derive(Clone, Debug)]
pub enum News {
    /// Found; the home folder there, to shorten paths with.
    Found {
        home: String,
    },
    Listing {
        all: Vec<Container>,
        empty: Vec<String>,
    },
    Room(Room),
    Figures(Vec<Sample>),
    Lost(String),
}

pub type Tell = Arc<dyn Fn(News) + Send + Sync>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Now {
    socket: Option<PathBuf>,
    figures_wanted: bool,
    /// What to close for the figures to end.
    figures: Option<http::Closer>,
    /// What to close for the link to end.
    events: Option<http::Closer>,
    /// SSH, and the socket it made.
    tunnel: Option<(u32, PathBuf)>,
}

struct Shared {
    place: Place,
    tell: Tell,
    over: AtomicBool,
    every: AtomicU32,
    now: Mutex<Now>,
    changed: Condvar,
}

/// The link to a computer. It mends itself, and ends when it is dropped.
pub struct Machine(Arc<Shared>);

impl Machine {
    pub fn link(place: Place, every: u32, tell: Tell) -> Self {
        let s = Arc::new(Shared {
            place,
            tell,
            over: AtomicBool::new(false),
            every: AtomicU32::new(every.max(1)),
            now: Mutex::default(),
            changed: Condvar::new(),
        });
        for (name, work) in [("berth-link", watch as fn(&Shared)), ("berth-figures", figures)] {
            let s = s.clone();
            thread::Builder::new().name(name.into()).spawn(move || work(&s)).expect("a thread");
        }
        Machine(s)
    }

    pub fn socket(&self) -> Option<PathBuf> {
        lock(&self.0.now).socket.clone()
    }

    /// Figures cost the computer something, so they are read only while they are looked at.
    pub fn want_figures(&self, on: bool, every: u32) {
        let every = every.max(1);
        let other = self.0.every.swap(every, Ordering::Relaxed) != every;
        let mut now = lock(&self.0.now);
        if now.figures_wanted != on || other {
            now.figures_wanted = on;
            if let Some(c) = now.figures.take() {
                c.close();
            }
            self.0.changed.notify_all();
        }
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        let mut now = lock(&self.0.now);
        self.0.over.store(true, Ordering::Relaxed);
        for c in [now.figures.take(), now.events.take()].into_iter().flatten() {
            c.close();
        }
        if let Some((pid, socket)) = now.tunnel.take() {
            // Our own child, not yet waited for: the number is still its.
            unsafe { libc::kill(pid as i32, libc::SIGTERM) };
            let _ = std::fs::remove_file(socket);
        }
        self.0.changed.notify_all();
    }
}

impl Shared {
    fn over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }

    /// Waits, but not past the end.
    fn rest(&self, time: Duration) {
        let now = lock(&self.now);
        if !self.over() {
            let _ = self.changed.wait_timeout_while(now, time, |_| !self.over());
        }
    }
}

fn watch(s: &Shared) {
    let mut there: Option<There> = None;
    let mut tries = 0u32;
    while !s.over() {
        let why = match once(s, &mut there, &mut tries) {
            Ok(()) => "the connection ended".to_owned(),
            Err(e) => e.to_string(),
        };
        {
            let mut now = lock(&s.now);
            now.socket = None;
            now.events = None;
            now.tunnel = None;
            if let Some(c) = now.figures.take() {
                c.close();
            }
        }
        if s.over() {
            return;
        }
        (s.tell)(News::Lost(why));
        s.rest(Duration::from_secs([1, 2, 5, 10, 20][tries.min(4) as usize]));
        tries += 1;
    }
}

/// One link, from the first word to the last.
fn once(s: &Shared, there: &mut Option<There>, tries: &mut u32) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let _rooms;
    let (socket, home, _tunnel) = match &s.place {
        Place::Here => {
            #[cfg(target_os = "macos")]
            let socket = {
                let vm = crate::mac::machine()?;
                _rooms = vm.rooms(ROOMS, s.tell.clone())?;
                vm.socket
            };
            #[cfg(target_os = "linux")]
            let run = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
            #[cfg(target_os = "linux")]
            let own = run.map(|r| r.join("podman/podman.sock")).filter(|p| p.exists());
            #[cfg(target_os = "linux")]
            let socket = own.ok_or_else(|| {
                std::io::Error::other(
                    "Podman's socket is off. Turn it on with: systemctl --user enable --now podman.socket",
                )
            })?;
            (socket, std::env::var("HOME").unwrap_or_default(), None)
        }
        Place::Ssh(host) => {
            let t = match there {
                Some(t) => t.clone(),
                None => there.insert(There::ask(host)?).clone(),
            };
            let tunnel = Tunnel::open(s, host, &t)?;
            (tunnel.socket.clone(), t.home, Some(tunnel))
        }
    };

    // The events are asked for before the list, so that nothing slips in between.
    let kinds = "%7B%22type%22%3A%5B%22container%22%2C%22pod%22%5D%7D";
    let asked = http::ask(&socket, &format!("{API}/events?stream=true&filters={kinds}"), None)?;
    let closer = asked.closer()?;
    let (tx, rx) = mpsc::channel();
    lock(&s.now).events = Some(asked.closer()?);
    thread::Builder::new().name("berth-events".into()).spawn(move || {
        if let Ok(answer) = asked.answer() {
            for line in BufReader::new(answer).lines().map_while(Result::ok) {
                if tells(&line) && tx.send(()).is_err() {
                    return;
                }
            }
        }
        // `tx` ends here, and says that the link did.
    })?;

    let mut last = None;
    loop {
        let all = podman::fetch(&socket, "/containers/json?all=true", podman::containers)?;
        let empty = podman::fetch(&socket, "/pods/json", podman::empty_pods)?;
        if last.is_none() {
            *tries = 0;
            (s.tell)(News::Found { home: home.clone() });
            lock(&s.now).socket = Some(socket.clone());
            s.changed.notify_all();
        }
        let new = Some((all, empty));
        if last != new
            && let Some((all, empty)) = &new
        {
            (s.tell)(News::Listing { all: all.clone(), empty: empty.clone() });
        }
        last = new;
        if rx.recv().is_err() || s.over() {
            closer.close();
            return Ok(());
        }
        // A project that starts says a dozen things at once.
        thread::sleep(Duration::from_millis(40));
        while rx.try_recv().is_ok() {}
    }
}

/// Whether an event can change the list. Health checks run commands all day long.
fn tells(line: &str) -> bool {
    let Ok(e) = serde_json::from_str::<serde_json::Value>(line) else { return false };
    // Podman gives the same word under both names, or under one.
    let what = e["Action"].as_str().or(e["status"].as_str()).unwrap_or("");
    !what.starts_with("exec") && what != "attach"
}

fn figures(s: &Shared) {
    loop {
        let socket = {
            let mut now = lock(&s.now);
            loop {
                if s.over() {
                    return;
                }
                match (&now.socket, now.figures_wanted) {
                    (Some(p), true) => break p.clone(),
                    _ => now = s.changed.wait(now).unwrap_or_else(PoisonError::into_inner),
                }
            }
        };
        let every = s.every.load(Ordering::Relaxed);
        let read = || -> std::io::Result<()> {
            let asked = http::ask(&socket, &format!("{API}/containers/stats?stream=true&interval={every}"), None)?;
            {
                let mut now = lock(&s.now);
                if !now.figures_wanted {
                    return Ok(());
                }
                now.figures = Some(asked.closer()?);
            }
            for line in BufReader::new(asked.answer()?).lines() {
                let line = line?;
                if let Ok(samples) = podman::samples(&line) {
                    if s.place == Place::Here
                        && let Some(room) = own_room()
                    {
                        (s.tell)(News::Room(room));
                    }
                    (s.tell)(News::Figures(samples));
                }
            }
            Ok(())
        };
        let _ = read();
        s.rest(Duration::from_millis(300));
    }
}

fn own_room() -> Option<Room> {
    let n = thread::available_parallelism().map_or(1, |n| n.get() as u32);
    podman::room(&std::fs::read_to_string("/proc/meminfo").ok()?, n)
}

/// What has to be known of the other computer before its socket can be asked for.
#[derive(Clone, Debug, PartialEq)]
struct There {
    uid: u32,
    processors: u32,
    home: String,
}

pub fn ssh() -> Command {
    let mut c = Command::new("ssh");
    c.args([
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=8",
        "-o",
        "ServerAliveInterval=10",
        "-o",
        "ServerAliveCountMax=2",
    ]);
    c.arg("-T");
    c
}

impl There {
    fn ask(host: &str) -> std::io::Result<There> {
        // `--`: a name from the settings is never read as an option.
        let out = ssh().args(["--", host, "id -u; nproc; echo \"$HOME\""]).stdin(Stdio::null()).output()?;
        if !out.status.success() {
            return Err(unreachable(host, &String::from_utf8_lossy(&out.stderr)));
        }
        Self::read(&String::from_utf8_lossy(&out.stdout))
            .ok_or_else(|| std::io::Error::other(format!("{host} gave an answer Berth does not know")))
    }

    fn read(said: &str) -> Option<There> {
        let mut l = said.lines();
        Some(There {
            uid: l.next()?.trim().parse().ok()?,
            processors: l.next()?.trim().parse().ok()?,
            home: l.next()?.trim().to_owned(),
        })
    }
}

/// SSH's own words, put as a person would.
fn unreachable(host: &str, said: &str) -> std::io::Error {
    let low = said.to_lowercase();
    let why = if low.contains("permission denied") {
        format!("{host} did not accept the SSH key")
    } else if low.contains("host key verification") {
        format!("{host} is not yet known to SSH. Connect to it once with: ssh {host}")
    } else if low.contains("resolve hostname") {
        format!("SSH knows no computer called {host}")
    } else {
        format!("{host} cannot be reached. It may be off or asleep")
    };
    std::io::Error::other(why)
}

/// Tells how much memory is free, again and again. When the connection breaks, so does the loop.
const ROOMS: &str = "while grep -E '^Mem(Total|Available):' /proc/meminfo && echo; do sleep 5; done";

/// The other computer's socket, brought here by SSH. No port is opened on either side.
struct Tunnel {
    child: Child,
    socket: PathBuf,
}

impl Tunnel {
    fn open(s: &Shared, host: &str, there: &There) -> std::io::Result<Tunnel> {
        let run = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let dir = run.join("berth");
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        static NTH: AtomicU32 = AtomicU32::new(0);
        let nth = NTH.fetch_add(1, Ordering::Relaxed);
        if nth == 0 {
            sweep(&dir);
        }
        let socket = dir.join(format!("{}-{nth}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        // The same connection tells how much memory is free.
        let mut c = ssh();
        c.args(["-o", "ExitOnForwardFailure=yes", "-L"])
            .arg(format!("{}:/run/user/{}/podman/podman.sock", socket.display(), there.uid))
            .args(["--", host, ROOMS])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // It goes when the thread that holds it goes, however berth ends. A Mac has no such promise: there it
        // goes when it next has something to say.
        #[cfg(target_os = "linux")]
        unsafe {
            c.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let mut child = c.spawn()?;
        lock(&s.now).tunnel = Some((child.id(), socket.clone()));
        let out = child.stdout.take();
        let mut tunnel = Tunnel { child, socket };
        for _ in 0..240 {
            if tunnel.socket.exists() {
                if let Some(out) = out {
                    let (tell, n) = (s.tell.clone(), there.processors);
                    thread::Builder::new().name("berth-room".into()).spawn(move || rooms(out, n, tell))?;
                }
                return Ok(tunnel);
            }
            if s.over() || tunnel.child.try_wait()?.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = tunnel.child.kill();
        let mut said = String::new();
        if let Some(e) = &mut tunnel.child.stderr {
            let _ = e.take(4096).read_to_string(&mut said);
        }
        Err(unreachable(host, &said))
    }
}

fn gone(pid: i32) -> bool {
    // SAFETY: the signal 0 only asks whether there is somebody.
    let there = unsafe { libc::kill(pid, 0) } == 0;
    !there && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// Takes away the sockets of a berth that was killed.
fn sweep(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let pid = name.strip_suffix(".sock").and_then(|n| n.split_once('-')).map(|(pid, _)| pid);
        if pid.and_then(|p| p.parse::<i32>().ok()).is_some_and(|p| p > 0 && gone(p)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

pub fn rooms(from: impl Read, processors: u32, tell: Tell) {
    let mut text = String::new();
    let mut last = None;
    for line in BufReader::new(from).lines().map_while(Result::ok) {
        if !line.is_empty() {
            text.push_str(&line);
            text.push('\n');
            continue;
        }
        let new = podman::room(&text, processors);
        if new != last
            && let Some(room) = new
        {
            tell(News::Room(room));
        }
        last = new;
        text.clear();
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// The logs of some containers, as they are written. They end when this is dropped.
pub struct Logs(Arc<Mutex<Closers>>);

#[derive(Default)]
struct Closers {
    over: bool,
    all: Vec<http::Closer>,
}

impl Logs {
    /// `tell` gets the place of the container in `ids` and one line of it.
    pub fn follow(
        socket: &Path,
        ids: &[String],
        last: u32,
        tell: impl Fn(usize, Said) + Send + Sync + 'static,
    ) -> Logs {
        let closers = Arc::new(Mutex::new(Closers::default()));
        let tell = Arc::new(tell);
        for (i, id) in ids.iter().enumerate() {
            // One that has no container, whose place in the list is kept.
            if id.is_empty() {
                continue;
            }
            let (id, socket, closers, tell) = (id.clone(), socket.to_owned(), closers.clone(), tell.clone());
            let read = move || {
                let line = |said| tell(i, said);
                let ask = |follow: bool| {
                    let path = format!(
                        "{API}/containers/{id}/logs?follow={follow}&stdout=true&stderr=true&timestamps=true&tail={last}"
                    );
                    read_one(&socket, &path, &closers, &line)
                };
                // Podman can not follow every kind of log. What was written until now it has all the same.
                let Err(why) = ask(true) else { return };
                let more = match ask(false) {
                    Ok(()) => "Berth shows no new lines here: ",
                    Err(_) => "Berth can not read this log: ",
                };
                let gone = why.to_string().contains("no such container");
                if !gone && !lock(&closers).over {
                    let at = jiff::Timestamp::now().as_millisecond();
                    line(Said { at, text: format!("{more}{}", crate::act::plainly(&why.to_string())) });
                }
            };
            let _ = thread::Builder::new().name("berth-log".into()).stack_size(256 * 1024).spawn(read);
        }
        Logs(closers)
    }
}

/// Reads one log to its end. An error is Podman's no: that a log ends before its time is none.
fn read_one(socket: &Path, path: &str, closers: &Mutex<Closers>, tell: &impl Fn(Said)) -> std::io::Result<()> {
    let asked = http::ask(socket, path, None)?;
    {
        let mut c = lock(closers);
        if c.over {
            return Ok(());
        }
        c.all.push(asked.closer()?);
    }
    let mut answer = asked.answer()?;
    let _ = podman::read_log(&mut answer, |said| {
        tell(said);
        true
    });
    Ok(())
}

impl Logs {
    /// What one container wrote between two moments, in milliseconds since 1970.
    pub fn between(socket: &Path, id: &str, from: i64, to: i64, tell: impl Fn(Said) + Send + 'static) -> Logs {
        let closers = Arc::new(Mutex::new(Closers::default()));
        // Podman goes by whole seconds.
        let (since, until) = (from.div_euclid(1000), to.div_euclid(1000) + 1);
        let path = format!(
            "{API}/containers/{id}/logs?stdout=true&stderr=true&timestamps=true&since={since}&until={until}&tail=5000"
        );
        let (socket, all) = (socket.to_owned(), closers.clone());
        let _ = thread::Builder::new().name("berth-log".into()).stack_size(256 * 1024).spawn(move || {
            let _ = read_one(&socket, &path, &all, &tell);
        });
        Logs(closers)
    }
}

impl Drop for Logs {
    fn drop(&mut self) {
        let mut c = lock(&self.0);
        c.over = true;
        for one in c.all.drain(..) {
            one.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Of a Podman that writes its events to a file, and logs to the journal. `tools/test-podman.sh` has one.
    #[test]
    #[ignore = "needs tools/test-podman.sh"]
    fn real_logs_that_can_not_be_followed_are_read_all_the_same() {
        let socket = PathBuf::from(std::env::var("BERTH_TEST_SOCKET").unwrap());
        let (to, from) = std::sync::mpsc::channel();
        let ids = ["kiln".to_owned(), "kiln-fan".to_owned()];
        let logs = Logs::follow(&socket, &ids, 5, move |i, said| to.send((i, said.text)).unwrap());
        let mut all: Vec<_> = (0..3).map(|_| from.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
        all.sort();
        assert!(all[0].1.starts_with("Berth shows no new lines here: ") && all[0].1.contains("journal"), "{all:?}");
        assert_eq!(all[1..], [(0, "kiln is ready".into()), (1, "fan is ready".into())]);
        drop(logs);
    }

    #[test]
    fn health_checks_do_not_ask_for_a_new_list() {
        assert!(tells(r#"{"status":"start","Type":"container","Action":"start"}"#));
        assert!(tells(r#"{"status":"health_status"}"#));
        assert!(!tells(r#"{"Action":"exec_died"}"#));
        assert!(!tells("not json"));
    }

    #[test]
    fn sshs_words_are_put_plainly() {
        let say = |s| unreachable("attic", s).to_string();
        assert_eq!(say("you@x: Permission denied (publickey)."), "attic did not accept the SSH key");
        assert!(say("ssh: connect to host x port 22: No route to host").contains("off or asleep"));
        assert!(say("ssh: Could not resolve hostname attic: Name").contains("knows no computer"));
    }

    #[test]
    fn the_other_computer_is_read() {
        assert_eq!(There::read("1001\n8\n/home/a\n"), Some(There { uid: 1001, processors: 8, home: "/home/a".into() }));
        assert_eq!(There::read("fish: unknown command\n"), None);
    }
}
