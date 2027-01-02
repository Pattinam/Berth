//! What berth itself uses: its share of the processor, memory and the graphics card, as `top` and
//! `nvtop` would tell it, and how quickly it answers.
//!
//! The kernel tells it for this process under `/proc/self`. How long a key takes to its picture
//! is measured by GPUI, from the event until the picture is handed to the screen.

use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    sync::{OnceLock, mpsc},
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
use std::fs;

use crate::app::Point;

/// When the program began, and how long after that its first picture was there.
pub static BEGUN: OnceLock<Instant> = OnceLock::new();
pub static FIRST: OnceLock<Duration> = OnceLock::new();

/// How often it is read while nobody looks, and while somebody does.
const SELDOM: Duration = Duration::from_secs(10);
const OFTEN: Duration = Duration::from_secs(1);
/// So much of the past is kept, in milliseconds.
pub const PAST: i64 = 5 * 60_000;

/// One look at the process. What only grows is told as it stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// Milliseconds since 1970.
    pub at: i64,
    /// Processor time in all.
    pub cpu: Duration,
    /// Memory as `top` shows it, the most it ever was, and what of it other programs share.
    pub memory: u64,
    pub most: u64,
    pub shared: u64,
    pub threads: usize,
    pub files: usize,
    pub card: Option<Card>,
    /// The SSH programs that berth has started for other computers.
    pub ssh: usize,
    pub ssh_memory: u64,
    pub ssh_cpu: Duration,
}

/// What the graphics card's driver tells of one process.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub driver: String,
    pub memory: u64,
    /// Of each engine how long it was busy, and out of how much: nanoseconds, or cycles, which
    /// have a count of their own. Of how many of its kind.
    pub engines: BTreeMap<String, Engine>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Engine {
    pub busy: u64,
    pub of: Option<u64>,
    pub many: u64,
}

/// What happened between two looks, in percent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Share {
    pub cpu: f32,
    pub card: Option<f32>,
    pub ssh: f32,
}

impl Look {
    pub fn since(&self, was: &Look) -> Option<Share> {
        let long = (self.at - was.at) as f64 / 1000.;
        if long < 0.05 {
            return None;
        }
        let part = |a: Duration, b: Duration| (a.saturating_sub(b).as_secs_f64() / long * 100.) as f32;
        let card = self.card.as_ref().zip(was.card.as_ref()).map(|(a, b)| a.since(b, long));
        Some(Share { cpu: part(self.cpu, was.cpu), card, ssh: part(self.ssh_cpu, was.ssh_cpu) })
    }
}

impl Card {
    /// Its busiest engine, as `nvtop` does: drawing and copying go on at the same time.
    fn since(&self, was: &Card, long: f64) -> f32 {
        let one = |(name, e): (&String, &Engine)| {
            let b = was.engines.get(name)?;
            let busy = e.busy.checked_sub(b.busy)? as f64;
            let of = match e.of.zip(b.of) {
                Some((now, then)) => now.checked_sub(then)? as f64,
                None => long * 1e9,
            };
            (of > 0.).then(|| (busy / of / e.many.max(1) as f64 * 100.).min(100.) as f32)
        };
        self.engines.iter().filter_map(one).fold(0., f32::max)
    }
}

#[cfg(any(target_os = "linux", test))]
fn size(text: &str) -> Option<u64> {
    let mut words = text.split_whitespace();
    let n: u64 = words.next()?.parse().ok()?;
    Some(match words.next() {
        None => n,
        Some("KiB" | "kB") => n * 1024,
        Some("MiB") => n * 1024 * 1024,
        Some(_) => return None,
    })
}

/// A line `name: 123 kB` of what the kernel writes.
#[cfg(target_os = "linux")]
fn named(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|l| size(l.strip_prefix(name)?.strip_prefix(':')?))
}

/// The graphics card's part, from the open files that are a card. One client may be open under
/// several numbers and counts once. Drivers that do not tell this (NVIDIA's own) give none.
/// https://docs.kernel.org/gpu/drm-usage-stats.html
#[cfg(any(target_os = "linux", test))]
pub fn card<'a>(files: impl Iterator<Item = &'a str>) -> Option<Card> {
    let mut all = Card::default();
    let mut seen = HashSet::new();
    let mut told = false;
    for text in files {
        let of = |name: &str| text.lines().find_map(|l| Some(l.strip_prefix(name)?.strip_prefix(':')?.trim()));
        let Some(driver) = of("drm-driver") else { continue };
        if !seen.insert((of("drm-pdev"), of("drm-client-id"))) {
            continue;
        }
        all.driver = driver.into();
        // Newer kernels say what is really there, older ones only one figure for each kind.
        let (mut there, mut plain) = (None::<u64>, 0);
        for (name, value) in text.lines().filter_map(|l| l.split_once(':')) {
            let value = value.trim();
            if let Some(engine) = name.strip_prefix("drm-engine-capacity-") {
                all.engines.entry(engine.into()).or_default().many = size(value).unwrap_or(1);
            } else if let Some(engine) = name.strip_prefix("drm-engine-") {
                let ns = value.strip_suffix("ns").and_then(|v| v.trim().parse::<u64>().ok());
                all.engines.entry(engine.into()).or_default().busy += ns.unwrap_or(0);
                told |= ns.is_some();
            } else if let Some(engine) = name.strip_prefix("drm-total-cycles-") {
                let e = all.engines.entry(engine.into()).or_default();
                e.of = e.of.max(size(value));
            } else if let Some(engine) = name.strip_prefix("drm-cycles-") {
                all.engines.entry(engine.into()).or_default().busy += size(value).unwrap_or(0);
                told = true;
            } else if name.starts_with("drm-resident-") {
                there = Some(there.unwrap_or(0) + size(value).unwrap_or(0));
            } else if name.starts_with("drm-memory-") {
                plain += size(value).unwrap_or(0);
            }
        }
        all.memory += there.unwrap_or(plain);
    }
    told.then_some(all)
}

/// Processor time in clock ticks, from `/proc/N/stat`. The name in it may hold anything.
#[cfg(any(target_os = "linux", test))]
fn ticks(stat: &str) -> Option<u64> {
    let mut words = stat.rsplit_once(')')?.1.split_whitespace().skip(11);
    Some(words.next()?.parse::<u64>().ok()? + words.next()?.parse::<u64>().ok()?)
}

#[cfg(target_os = "macos")]
pub use crate::mac::look;
#[cfg(windows)]
pub use crate::win::{look, time as spent};

/// None where the system does not tell.
#[cfg(target_os = "linux")]
pub fn look() -> Option<Look> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let maps = fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let mut look = Look {
        at: jiff::Timestamp::now().as_millisecond(),
        cpu: spent()?,
        memory: named(&status, "VmRSS")?,
        most: named(&status, "VmHWM").unwrap_or(0),
        shared: named(&maps, "Shared_Clean").unwrap_or(0) + named(&maps, "Shared_Dirty").unwrap_or(0),
        threads: named(&status, "Threads").unwrap_or(0) as usize,
        ..Look::default()
    };
    let mut cards = Vec::new();
    for f in fs::read_dir("/proc/self/fd").ok()?.flatten() {
        look.files += 1;
        if fs::read_link(f.path()).is_ok_and(|to| to.starts_with("/dev/dri")) {
            let info = std::path::Path::new("/proc/self/fdinfo").join(f.file_name());
            cards.extend(fs::read_to_string(info).ok());
        }
    }
    look.card = card(cards.iter().map(String::as_str));
    // SAFETY: it only asks the system for a number.
    let tick = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
    for task in fs::read_dir("/proc/self/task").ok()?.flatten() {
        let children = fs::read_to_string(task.path().join("children")).unwrap_or_default();
        for id in children.split_whitespace() {
            let of = |file: &str| fs::read_to_string(format!("/proc/{id}/{file}")).unwrap_or_default();
            if of("comm").trim() == "ssh" {
                look.ssh += 1;
                look.ssh_memory += named(&of("status"), "VmRSS").unwrap_or(0);
                look.ssh_cpu += Duration::from_secs_f64(ticks(&of("stat")).unwrap_or(0) as f64 / tick);
            }
        }
    }
    Some(look)
}

/// The processor time of all threads, finer than the ticks of `/proc`.
#[cfg(unix)]
pub fn spent() -> Option<Duration> {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: the system writes into `t`, which lives until then.
    let ok = unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) } == 0;
    ok.then(|| Duration::new(t.tv_sec as u64, t.tv_nsec as u32))
}

/// How quickly keys and clicks are answered, and pictures drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Answers {
    /// Of the last keys and clicks, half came within this.
    pub last: Duration,
    /// Of all, 99 in 100, and the slowest.
    pub most: Duration,
    pub slowest: Duration,
    /// Half of the pictures were drawn within this, and how many there were.
    pub draw: Duration,
    pub drawn: u64,
}

/// All that is known of berth itself.
#[derive(Default)]
pub struct Own {
    pub look: Option<Look>,
    pub share: Option<Share>,
    pub answers: Option<Answers>,
    /// `came` is the graphics card in percent, `went` the time from a key to its picture in ms.
    pub past: VecDeque<Point>,
    /// How long Podman took for an answer, by the computer's key; None if it gave none.
    pub pings: BTreeMap<String, Option<Duration>>,
    pub asked: HashSet<String>,
    /// Name and driver of the graphics card; that it is none, but the processor drawing.
    pub card: Option<(String, String, bool)>,
    /// What of the answers was already counted.
    counted: Option<gpui_kit::profiler::InputLatencySnapshot>,
    /// Tells the reader whether somebody looks.
    pub looked_at: Option<mpsc::Sender<bool>>,
    pub watched: bool,
}

impl Own {
    pub fn take(&mut self, look: Look) {
        self.share = self.look.as_ref().and_then(|was| look.since(was)).or(self.share);
        if let Some(s) = self.share {
            let went = self.answers.map_or(0., |a| a.last.as_secs_f32() * 1000.);
            let card = s.card.unwrap_or(0.);
            self.past.push_back(Point { at: look.at, cpu: s.cpu, memory: look.memory, came: card, went });
        }
        while self.past.front().is_some_and(|p| p.at < look.at - PAST - 60_000) {
            self.past.pop_front();
        }
        self.look = Some(look);
    }

    /// GPUI counts anew in each window.
    pub fn new_window(&mut self) {
        (self.answers, self.counted) = (None, None);
    }

    /// Takes in what GPUI has measured in this window.
    pub fn measure(&mut self, window: &gpui_kit::Window) {
        let (now, frames) = (window.input_latency_snapshot(), window.frame_duration_snapshot());
        let all = &now.latency_histogram;
        let ns = Duration::from_nanos;
        if !all.is_empty() {
            let mut new = all.clone();
            if let Some(was) = &self.counted {
                // A histogram that is not a part of the other leaves the whole one.
                let _ = new.subtract(&was.latency_histogram);
            }
            let last = match (new.is_empty(), self.answers) {
                (true, Some(a)) => a.last,
                (true, None) => ns(all.value_at_quantile(0.5)),
                (false, _) => ns(new.value_at_quantile(0.5)),
            };
            self.answers = Some(Answers {
                last,
                most: ns(all.value_at_quantile(0.99)),
                slowest: ns(all.max()),
                draw: ns(frames.draw_duration_histogram.value_at_quantile(0.5)),
                drawn: frames.draw_duration_histogram.len(),
            });
        }
        self.counted = Some(now);
        if self.card.is_none() {
            self.card = window.gpu_specs().map(|g| {
                let driver = format!("{} {}", g.driver_name, g.driver_info);
                (g.device_name, driver.trim().to_owned(), g.is_software_emulated)
            });
        }
    }
}

/// GPUI starts a thread for each processor it may use, and Berth has next to nothing for them: whatever waits has
/// a thread of its own. So while `begin` starts GPUI, two processors are all there are. Afterwards every thread may
/// use all of them again.
#[cfg(target_os = "linux")]
pub fn with_few_workers<T>(begin: impl FnOnce() -> T) -> T {
    const SIZE: usize = size_of::<libc::cpu_set_t>();
    // SAFETY: a set is plain bits, none of them set, and the calls get its true size. 0 is this thread.
    let (mut all, mut few): (libc::cpu_set_t, libc::cpu_set_t) = unsafe { std::mem::zeroed() };
    if unsafe { libc::sched_getaffinity(0, SIZE, &mut all) } != 0 {
        return begin();
    }
    let ours = (0..libc::CPU_SETSIZE as usize).filter(|i| unsafe { libc::CPU_ISSET(*i, &all) });
    ours.take(2).for_each(|i| unsafe { libc::CPU_SET(i, &mut few) });
    unsafe { libc::sched_setaffinity(0, SIZE, &few) };
    let begun = begin();
    // The new ones have it from this one.
    for task in std::fs::read_dir("/proc/self/task").into_iter().flatten().flatten() {
        if let Some(id) = task.file_name().to_str().and_then(|n| n.parse().ok()) {
            unsafe { libc::sched_setaffinity(id, SIZE, &all) };
        }
    }
    unsafe { libc::sched_setaffinity(0, SIZE, &all) };
    begun
}

/// Reads on a thread of its own until nobody listens any more.
pub fn read(tell: impl Fn(Look) -> bool + Send + 'static) -> mpsc::Sender<bool> {
    let (to, looked_at) = mpsc::channel();
    let work = move || {
        let mut every = SELDOM;
        while look().is_none_or(&tell) {
            match looked_at.recv_timeout(every) {
                Ok(true) => every = OFTEN,
                Ok(false) => every = SELDOM,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    };
    std::thread::Builder::new().name("berth-itself".into()).spawn(work).expect("a thread");
    to
}

#[cfg(test)]
mod tests {
    use super::*;

    const XE: &str = "pos:\t0\ndrm-driver:\txe\ndrm-client-id:\t7\ndrm-pdev:\t0000:00:02.0\n\
        drm-total-gtt:\t4000 KiB\ndrm-resident-gtt:\t3188 KiB\ndrm-resident-system:\t0\n\
        drm-cycles-rcs:\t1000\ndrm-total-cycles-rcs:\t50000\ndrm-cycles-bcs:\t10\ndrm-total-cycles-bcs:\t50000\n";
    const AMD: &str = "drm-driver:\tamdgpu\ndrm-client-id:\t3\ndrm-pdev:\t0000:03:00.0\n\
        drm-memory-vram:\t24 MiB\ndrm-memory-gtt:\t1024 KiB\ndrm-engine-gfx:\t2000000000 ns\n\
        drm-engine-dec:\t0 ns\ndrm-engine-capacity-dec:\t2\n";

    fn at(ms: i64, card: Option<Card>) -> Look {
        Look { at: ms, card, ..Look::default() }
    }

    #[test]
    fn a_card_that_counts_cycles_is_read() {
        // The same client under two numbers counts once.
        let a = card([XE, XE, "pos:\t0\n"].into_iter()).unwrap();
        assert_eq!((a.driver.as_str(), a.memory, a.engines["rcs"].busy), ("xe", 3188 * 1024, 1000));
        let later = XE.replace("rcs:\t1000", "rcs:\t3500").replace("cycles-rcs:\t50000", "cycles-rcs:\t60000");
        let b = card([later.as_str()].into_iter()).unwrap();
        assert_eq!(at(9000, Some(b)).since(&at(8000, Some(a))).unwrap().card, Some(25.));
    }

    #[test]
    fn a_card_that_counts_time_is_read() {
        let a = card([AMD].into_iter()).unwrap();
        assert_eq!((a.memory, a.engines["dec"].many), (25 * 1024 * 1024, 2));
        let later = AMD.replace("gfx:\t2000000000", "gfx:\t2500000000").replace("dec:\t0", "dec:\t1000000000");
        let b = card([later.as_str()].into_iter()).unwrap();
        // One of two decoders was busy for half of the two seconds; so was a quarter of the drawing.
        let share = at(3000, Some(b)).since(&at(1000, Some(a))).unwrap();
        assert_eq!(share.card, Some(25.));
    }

    #[test]
    fn a_card_that_tells_nothing_is_no_zero() {
        assert_eq!(card(["pos:\t0\nflags:\t02\n"].into_iter()), None);
        assert_eq!(card(["drm-driver:\tnew\ndrm-client-id:\t1\n"].into_iter()), None);
    }

    #[test]
    fn time_is_read_whatever_the_program_is_called() {
        assert_eq!(ticks("12 (a) b) S 1 2 3 4 5 6 7 8 9 10 17 8 0 0 20"), Some(25));
        assert_eq!(ticks("nothing"), None);
    }

    #[test]
    fn this_very_process_is_read() {
        let a = look().unwrap();
        assert!(a.memory > 1 << 20 && a.most >= a.memory / 2 && a.threads > 0 && a.files > 2, "{a:?}");
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_millis(120) {
            std::hint::spin_loop();
        }
        let s = look().unwrap().since(&a).unwrap();
        assert!(s.cpu > 30., "{s:?}");
    }
}
