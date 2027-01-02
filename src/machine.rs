//! A computer with Podman on it: this one by its socket, another by the same socket through SSH.
//!
//! Every wait happens on another thread than the window's, which only hears of what has changed.

use std::{
    io::{BufRead, BufReader, Read},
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

use crate::{
    podman::{self, API, Container, Room, Said, Sample, http},
    wire::{self, Ears, Hold},
    words::slashes,
};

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
            #[cfg(unix)]
            unsafe {
                libc::kill(pid as i32, libc::SIGTERM)
            };
            #[cfg(windows)]
            let _ = pid;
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
    #[cfg(not(target_os = "linux"))]
    let _rooms;
    let (socket, home, _tunnel) = match &s.place {
        Place::Here => {
            #[cfg(not(target_os = "linux"))]
            let socket = {
                let vm = crate::vm::machine()?;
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
            (socket, std::env::home_dir().map_or_else(String::new, |h| slashes(&h.to_string_lossy())), None)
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

/// Why there is no link to another computer.
pub const NOT_FROM_WINDOWS: &str = "Berth can not reach other computers from Windows yet";

/// What has to be known of the other computer before its socket can be asked for.
#[derive(Clone, Debug, PartialEq)]
struct There {
    uid: u32,
    processors: u32,
    home: String,
}

pub fn ssh() -> Command {
    let mut c = crate::away::program("ssh");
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
        // The SSH that Windows comes with can not bring a socket here. A port in its place would be open to every
        // program, and to web pages too.
        if cfg!(windows) {
            return Err(std::io::Error::other(NOT_FROM_WINDOWS));
        }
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
        crate::prefs::private_folder(&dir)?;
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

#[cfg(windows)]
fn gone(_: i32) -> bool {
    false
}

#[cfg(unix)]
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

/// The logs of some containers, as they are written. One thread reads them all, and it ends when this is
/// dropped.
pub struct Logs {
    _hold: Option<Hold>,
}

impl Logs {
    /// `tell` gets the place of the container in `ids` and one line of it.
    pub fn follow(socket: &Path, ids: &[String], last: u32, tell: impl Fn(usize, Said) + Send + 'static) -> Logs {
        let path = |id: &String, follow: bool| {
            format!("{API}/containers/{id}/logs?follow={follow}&stdout=true&stderr=true&timestamps=true&tail={last}")
        };
        let asks = ids.iter().enumerate();
        // One that has no container has its place in the list all the same.
        let asks = asks.filter(|(_, id)| !id.is_empty()).map(|(who, id)| Ask {
            who,
            path: path(id, true),
            // Podman can not follow every kind of log. What was written until now it has all the same.
            or: Some(path(id, false)),
            why: None,
        });
        Logs::read(socket, asks.collect(), tell)
    }

    /// What one container wrote between two moments, in milliseconds since 1970.
    pub fn between(socket: &Path, id: &str, from: i64, to: i64, tell: impl Fn(Said) + Send + 'static) -> Logs {
        // Podman goes by whole seconds.
        let (since, until) = (from.div_euclid(1000), to.div_euclid(1000) + 1);
        let path = format!(
            "{API}/containers/{id}/logs?stdout=true&stderr=true&timestamps=true&since={since}&until={until}&tail=5000"
        );
        Logs::read(socket, vec![Ask { who: 0, path, or: None, why: None }], move |_, said| tell(said))
    }

    fn read(socket: &Path, asks: Vec<Ask>, tell: impl Fn(usize, Said) + Send + 'static) -> Logs {
        if asks.is_empty() {
            return Logs { _hold: None };
        }
        let Ok((hold, ears)) = wire::ears() else { return Logs { _hold: None } };
        let socket = socket.to_owned();
        let work = move || listen(&socket, asks, &ears, &tell);
        let _ = thread::Builder::new().name("berth-logs".into()).stack_size(256 * 1024).spawn(work);
        Logs { _hold: Some(hold) }
    }
}

/// A question for a log.
struct Ask {
    who: usize,
    path: String,
    /// What to ask when Podman says no.
    or: Option<String>,
    /// Podman's no to the question before this one.
    why: Option<std::io::Error>,
}

impl Ask {
    /// Asks, and if that is not possible the next question, if there is one.
    fn begin(mut self, socket: &Path, ears: &Ears, tell: &impl Fn(usize, Said)) -> Option<Log> {
        loop {
            match http::ask(socket, &self.path, None).and_then(|a| a.piecemeal(ears)) {
                Ok(from) => return Some(Log { ask: self, from, cutter: podman::Cutter::default() }),
                Err(why) => self = self.refused(why, tell)?,
            }
        }
    }

    /// What to ask after a no.
    fn refused(self, why: std::io::Error, tell: &impl Fn(usize, Said)) -> Option<Ask> {
        if let Some(path) = self.or {
            return Some(Ask { who: self.who, path, or: None, why: Some(why) });
        }
        self.explain("Berth can not read this log: ", tell);
        None
    }

    /// Says among the lines why there are no more.
    fn explain(&self, what: &str, tell: &impl Fn(usize, Said)) {
        let Some(why) = self.why.as_ref().map(ToString::to_string) else { return };
        if !why.contains("no such container") {
            let at = jiff::Timestamp::now().as_millisecond();
            tell(self.who, Said { at, text: format!("{what}{}", crate::act::plainly(&why)) });
        }
    }
}

/// A log that is being read.
struct Log {
    ask: Ask,
    from: http::Pieces,
    cutter: podman::Cutter,
}

/// Reads all of them as they come, until each has ended or nobody wants them any more.
fn listen(socket: &Path, asks: Vec<Ask>, ears: &Ears, tell: &impl Fn(usize, Said)) {
    let mut all: Vec<Log> = asks.into_iter().filter_map(|a| a.begin(socket, ears, tell)).collect();
    let mut new = Vec::new();
    while !all.is_empty() {
        let Some(ready) = ears.wait(all.iter().map(|l| l.from.wire())) else { return };
        // From the end, so that one that goes leaves the places of those before it.
        for i in (0..all.len()).rev().filter(|i| ready[*i]) {
            let log = &mut all[i];
            let who = log.ask.who;
            let mut line = |said| tell(who, said);
            new.clear();
            let more = log.from.more(&mut new);
            let more = log.cutter.take(&new, &mut line).and(more);
            if matches!(more, Ok(true)) {
                continue;
            }
            let Log { ask, from, cutter } = all.remove(i);
            match more {
                Err(why) if !from.accepted() => {
                    all.extend(ask.refused(why, tell).and_then(|a| a.begin(socket, ears, tell)));
                }
                // That a log ends before its time is no error: the container may be gone.
                _ => {
                    cutter.end(&mut line);
                    ask.explain("Berth shows no new lines here: ", tell);
                }
            }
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
    fn one_thread_reads_every_log_and_goes_with_them() {
        use std::{io::Write, time::Instant};
        let dir = std::env::temp_dir().join(format!("berth-logs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("podman.sock");
        let podman = wire::Listener::bind(&socket).unwrap();
        // It follows every log but that of `c1`, and knows no `c2`.
        let answers = thread::spawn(move || {
            let mut followed = Vec::new();
            for _ in 0..42 {
                let mut to = podman.accept().unwrap();
                let mut asked = String::new();
                let mut question = BufReader::new(&mut to);
                // All of it: who hangs up on a half one is no Podman.
                while !asked.ends_with("\r\n\r\n") {
                    question.read_line(&mut asked).unwrap();
                }
                let no = |why: &str| format!("HTTP/1.1 500 No\r\nContent-Length: {}\r\n\r\n{why}", why.len());
                let yes = "HTTP/1.1 200 OK\r\n\r\n2026-12-25T02:55:25Z ready\n";
                let follows = asked.contains("follow=true");
                let answer = match () {
                    _ if asked.contains("/c2/") => no(r#"{"message":"no such container"}"#),
                    _ if asked.contains("/c1/") && follows => no(r#"{"message":"not this kind"}"#),
                    _ => yes.to_owned(),
                };
                to.write_all(answer.as_bytes()).unwrap();
                if follows && answer == yes {
                    followed.push(to);
                }
            }
            followed
        });
        // One has no container.
        let ids: Vec<String> = (0..41).map(|i| if i == 3 { String::new() } else { format!("c{i}") }).collect();
        let (to, from) = mpsc::channel();
        let logs = Logs::follow(&socket, &ids, 5, move |i, said| {
            to.send((i, said.text, thread::current().id())).unwrap();
        });
        // 38 that are followed, and the old line of `c1` with the word on why there are no more.
        let mut all: Vec<_> = (0..40).map(|_| from.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
        assert!(all.iter().all(|a| a.2 == all[0].2), "more than one thread");
        all.sort_by_key(|a| a.0);
        assert_eq!((all[1].0, all[1].1.as_str()), (1, "ready"));
        assert!(all[2].0 == 1 && all[2].1.starts_with("Berth shows no new lines here: "), "{all:?}");
        assert_eq!(all.iter().filter(|a| a.1 == "ready").count(), 39);

        let mut followed = answers.join().unwrap();
        assert_eq!(followed.len(), 38);
        followed[7].write_all(b"2026-12-25T02:55:26Z more\n").unwrap();
        assert_eq!(from.recv_timeout(Duration::from_secs(5)).unwrap().1, "more");
        drop(logs);
        // It goes at once, and its connections with it.
        let begun = Instant::now();
        assert_eq!(from.recv_timeout(Duration::from_secs(5)), Err(mpsc::RecvTimeoutError::Disconnected));
        assert!(begun.elapsed() < Duration::from_secs(1));
        followed[7].set_patience(Some(Duration::from_secs(5))).unwrap();
        let mut rest = Vec::new();
        // What is left of the question, and then the end.
        let _ = followed[7].read_to_end(&mut rest);
        assert!(followed[7].write_all(b"x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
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
