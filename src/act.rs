//! Starting, stopping and deleting containers: one, or all of a project in the order they need
//! each other.
//!
//! It runs on a thread of its own. The window is told of every step, and never waits for one.

use std::{
    collections::{HashMap, HashSet},
    io,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use crate::podman::{self, API, Details, http};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum What {
    Start,
    Stop,
    Restart,
    Pause,
    Resume,
    /// The container goes. Its volumes stay.
    Delete,
}

impl What {
    pub fn name(self) -> &'static str {
        match self {
            What::Start => "Start",
            What::Stop => "Stop",
            What::Restart => "Restart",
            What::Pause => "Pause",
            What::Resume => "Resume",
            What::Delete => "Delete",
        }
    }

    /// The key that does it with what is chosen.
    pub fn key(self) -> Option<&'static str> {
        Some(match self {
            What::Start | What::Stop => "S",
            What::Restart => "R",
            What::Pause | What::Resume => "P",
            What::Delete => "D",
        })
    }

    pub fn sign(self) -> &'static str {
        match self {
            What::Start | What::Resume => "play",
            What::Stop => "stop",
            What::Restart => "refresh-cw",
            What::Pause => "pause",
            What::Delete => "trash",
        }
    }
}

/// Where a container is on its way.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Until the container with this id is ready.
    Waits(String),
    Starting,
    Stopping,
    Deleting,
    /// It took so long, and it was then.
    Ready(Duration, Instant),
    /// It is where it was going, and there is nothing more to say.
    Still,
}

#[derive(Clone, Debug)]
pub enum Step {
    Phase(String, Phase),
    Failed(String, String),
    /// All of it is over.
    Over,
}

/// How long a container may take to be healthy before those that wait for it start all the same:
/// Podman knows that they need it, but not whether it has to be healthy.
const PATIENCE: Duration = Duration::from_secs(90);
/// A container may ask for minutes to stop in.
const LONG: Duration = Duration::from_secs(600);

/// The containers that belong to systemd, by their ids, and its units for them. If Podman stopped one of
/// them, systemd might bring it back at once.
#[derive(Clone, Debug, Default)]
pub struct Under {
    /// As `ssh` knows it; empty for this one.
    pub computer: String,
    pub units: HashMap<String, String>,
}

type Tell<'a> = &'a (dyn Fn(Step) + Sync);

fn post(socket: &Path, id: &str, what: &str) -> io::Result<()> {
    http::tell(socket, "POST", &format!("{API}/containers/{}/{what}", http::part(id)), LONG).map(drop)
}

pub fn details(socket: &Path, id: &str) -> io::Result<Details> {
    podman::fetch(socket, &format!("/containers/{}/json", http::part(id)), podman::details)
}

/// Does it to all of `ids`, and tells of each step.
pub fn run(socket: &Path, what: What, ids: &[String], under: &Under, tell: Tell) {
    let (units, ids): (Vec<String>, Vec<String>) = match what {
        // Podman does this itself, whoever made the container.
        What::Pause | What::Resume => (Vec::new(), ids.to_vec()),
        _ => ids.iter().cloned().partition(|id| under.units.contains_key(id)),
    };
    let ids = &ids;
    thread::scope(|s| {
        if !units.is_empty() {
            s.spawn(|| by_systemd(what, &units, under, tell));
        }
        if !ids.is_empty() {
            by_podman(socket, what, ids, tell);
        }
    });
    tell(Step::Over);
}

/// All in one go: systemd knows what they need of each other.
fn by_systemd(what: What, ids: &[String], under: &Under, tell: Tell) {
    let (word, phase) = match what {
        What::Start => ("start", Phase::Starting),
        What::Restart => ("restart", Phase::Starting),
        _ => ("stop", Phase::Stopping),
    };
    let begun = Instant::now();
    for id in ids {
        tell(Step::Phase(id.clone(), phase.clone()));
    }
    let units: Vec<String> = ids.iter().filter_map(|id| under.units.get(id).cloned()).collect();
    let failed = crate::quadlet::tell(&under.computer, word, &units);
    for (id, unit) in ids.iter().zip(&units) {
        let why = match &failed {
            Ok(f) => f.iter().find(|(u, _)| u == unit).map(|(_, why)| why.clone()),
            Err(e) => Some(e.to_string()),
        };
        tell(match why {
            Some(why) => Step::Failed(id.clone(), why),
            None if word == "stop" => Step::Phase(id.clone(), Phase::Still),
            None => Step::Phase(id.clone(), Phase::Ready(begun.elapsed(), Instant::now())),
        });
    }
}

fn by_podman(socket: &Path, what: What, ids: &[String], tell: Tell) {
    match what {
        What::Start => start(socket, ids, tell),
        What::Stop => {
            stop(socket, ids, false, tell);
        }
        What::Restart => {
            let stuck = stop(socket, ids, false, tell);
            let rest: Vec<String> = ids.iter().filter(|i| !stuck.contains(*i)).cloned().collect();
            start(socket, &rest, tell);
        }
        What::Delete => {
            stop(socket, ids, true, tell);
        }
        What::Pause | What::Resume => {
            let word = if what == What::Pause { "pause" } else { "unpause" };
            thread::scope(|s| {
                for id in ids {
                    s.spawn(move || match post(socket, id, word) {
                        Ok(()) => tell(Step::Phase(id.clone(), Phase::Still)),
                        Err(e) => tell(Step::Failed(id.clone(), e.to_string())),
                    });
                }
            });
        }
    }
}

/// What each needs of the others.
fn needs(socket: &Path, ids: &[String]) -> HashMap<String, Vec<String>> {
    let all: HashSet<&String> = ids.iter().collect();
    thread::scope(|s| {
        let asked: Vec<_> = ids.iter().map(|id| (id, s.spawn(move || details(socket, id)))).collect();
        asked
            .into_iter()
            .map(|(id, t)| {
                let of = t.join().ok().and_then(Result::ok).map(|d| d.needs).unwrap_or_default();
                (id.clone(), of.into_iter().filter(|n| n != id && all.contains(n)).collect())
            })
            .collect()
    })
}

/// In groups, each needing only the ones before it. What needs itself by a detour comes last.
fn waves(ids: &[String], needs: &HashMap<String, Vec<String>>) -> Vec<Vec<String>> {
    let mut left: Vec<&String> = ids.iter().collect();
    let mut out = Vec::new();
    while !left.is_empty() {
        let free = |id: &&String| needs.get(*id).is_none_or(|n| !n.iter().any(|x| left.contains(&x)));
        let (mut now, later): (Vec<&String>, Vec<&String>) = left.iter().copied().partition(free);
        if now.is_empty() {
            now = later;
            left.clear();
        } else {
            left = later;
        }
        out.push(now.into_iter().cloned().collect());
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum End {
    Ready,
    Failed,
}

fn start(socket: &Path, ids: &[String], tell: Tell) {
    let needs = needs(socket, ids);
    let mut left: Vec<String> = waves(ids, &needs).into_iter().flatten().collect();
    let mut ends: HashMap<String, End> = HashMap::new();
    let mut told: HashMap<String, String> = HashMap::new();
    let (tx, rx) = mpsc::channel::<(String, End)>();
    thread::scope(|s| {
        let mut going = 0;
        loop {
            let before = left.len();
            left.retain(|id| {
                let of = needs.get(id).map(Vec::as_slice).unwrap_or_default();
                if of.iter().any(|n| ends.get(n) == Some(&End::Failed)) {
                    ends.insert(id.clone(), End::Failed);
                    tell(Step::Failed(id.clone(), String::new()));
                    return false;
                }
                // With nothing on its way the circle has to be cut somewhere.
                if let Some(n) = of.iter().find(|n| !ends.contains_key(*n))
                    && going > 0
                {
                    if told.insert(id.clone(), n.clone()).as_ref() != Some(n) {
                        tell(Step::Phase(id.clone(), Phase::Waits(n.clone())));
                    }
                    return true;
                }
                going += 1;
                let (tx, id) = (tx.clone(), id.clone());
                tell(Step::Phase(id.clone(), Phase::Starting));
                s.spawn(move || {
                    let end = match one(socket, &id) {
                        Ok(phase) => {
                            tell(Step::Phase(id.clone(), phase));
                            End::Ready
                        }
                        Err(e) => {
                            tell(Step::Failed(id.clone(), e.to_string()));
                            End::Failed
                        }
                    };
                    let _ = tx.send((id, end));
                });
                false
            });
            if left.is_empty() && going == 0 {
                return;
            }
            // Whoever failed may have taken others with it: those are looked at before waiting.
            if left.len() < before && going == 0 {
                continue;
            }
            let Ok((id, end)) = rx.recv() else { return };
            going -= 1;
            ends.insert(id, end);
        }
    });
}

/// Starts one and waits until it is ready.
fn one(socket: &Path, id: &str) -> io::Result<Phase> {
    let begun = Instant::now();
    post(socket, id, "start")?;
    loop {
        let d = details(socket, id)?;
        match (d.running, d.health.as_str()) {
            (false, _) if d.exit != 0 => {
                return Err(io::Error::other(format!("it ended at once with error {}", d.exit)));
            }
            // It had something to do once, and did it.
            (false, _) => return Ok(Phase::Still),
            (true, "starting") if begun.elapsed() < PATIENCE => {}
            (true, "unhealthy") => return Err(io::Error::other("it runs, but fails its own check")),
            (true, "starting") => return Ok(Phase::Still),
            (true, _) => {
                let took = begun.elapsed();
                // One that ends at once is running for a moment too.
                thread::sleep(Duration::from_millis(250));
                let d = details(socket, id)?;
                if !d.running && d.exit != 0 {
                    return Err(io::Error::other(format!("it ended at once with error {}", d.exit)));
                }
                return Ok(Phase::Ready(took, Instant::now()));
            }
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// Those that need others stop before them. Gives the ones that did not.
fn stop(socket: &Path, ids: &[String], delete: bool, tell: Tell) -> HashSet<String> {
    let mut stuck = HashSet::new();
    let mut waves = waves(ids, &needs(socket, ids));
    waves.reverse();
    for wave in waves {
        thread::scope(|s| {
            let all: Vec<_> = wave
                .iter()
                .map(|id| {
                    tell(Step::Phase(id.clone(), Phase::Stopping));
                    s.spawn(move || {
                        // Podman may fail to put a network away, and the container has stopped all the
                        // same: that is what was asked for.
                        let done = post(socket, id, "stop")
                            .or_else(|e| if details(socket, id).is_ok_and(|d| !d.running) { Ok(()) } else { Err(e) })
                            .and_then(|()| if delete { gone(socket, id, tell) } else { Ok(()) });
                        match done {
                            Ok(()) => {
                                tell(Step::Phase(id.clone(), Phase::Still));
                                None
                            }
                            Err(e) => {
                                tell(Step::Failed(id.clone(), e.to_string()));
                                Some(id.clone())
                            }
                        }
                    })
                })
                .collect();
            stuck.extend(all.into_iter().filter_map(|t| t.join().ok().flatten()));
        });
    }
    stuck
}

/// Deletes a container. Podman may stop it, fail to put its network away, and leave it lying
/// there; a little later it goes.
fn gone(socket: &Path, id: &str, tell: Tell) -> io::Result<()> {
    tell(Step::Phase(id.to_owned(), Phase::Deleting));
    let mut said = delete(socket, id);
    for wait in [300, 1000, 2500] {
        match &said {
            Ok(()) => return Ok(()),
            Err(e) if e.to_string().to_lowercase().contains("no such container") => return Ok(()),
            // Others need it: that does not change by waiting.
            Err(e) if !e.to_string().contains("network") => break,
            Err(_) => {}
        }
        thread::sleep(Duration::from_millis(wait));
        said = delete(socket, id);
    }
    said
}

fn delete(socket: &Path, id: &str) -> io::Result<()> {
    let said = http::tell(socket, "DELETE", &format!("{API}/containers/{}?v=false", http::part(id)), LONG)?;
    // Podman may answer that all is well, and say inside that it is not.
    #[derive(serde::Deserialize)]
    struct Report {
        #[serde(rename = "Err")]
        err: Option<serde_json::Value>,
    }
    let bad = serde_json::from_slice::<Vec<Report>>(&said).ok().and_then(|r| r.into_iter().find_map(|r| r.err));
    match bad {
        Some(e) if !e.is_null() => Err(io::Error::other(e.as_str().map_or_else(|| e.to_string(), str::to_owned))),
        _ => Ok(()),
    }
}

/// Podman's words, put shorter: without the long ids, and without what is said twice.
pub fn plainly(said: &str) -> String {
    let low = said.to_lowercase();
    if low.contains("address already in use") || low.contains("port is already allocated") {
        let port = said
            // `127.0.0.1:8080:`, and from pasta `127.0.0.1/8080:`.
            .split(|c: char| !c.is_ascii_digit() && !matches!(c, ':' | '/'))
            .filter_map(|w| w.trim_end_matches(':').rsplit_once([':', '/']))
            .rfind(|(_, p)| p.parse::<u16>().is_ok_and(|p| p > 0))
            .map_or("", |(_, p)| p);
        return if port.is_empty() {
            "its port is taken by another program".into()
        } else {
            format!("port {port} is taken by another program")
        };
    }
    if low.contains("permission denied") && low.contains(" port ") {
        return "ports under 1024 are kept for the system: take a higher one".into();
    }
    if low.contains("name is already in use") {
        return "another container has that name".into();
    }
    if let Some(folder) = said.split_once("statfs ").and_then(|(_, r)| r.split_once(": no such file")) {
        return format!("there is no folder {}", folder.0);
    }
    if low.contains("executable file not found")
        && let Some(program) = said.split_once("exec: \"").and_then(|(_, r)| r.split_once('"'))
    {
        return format!("{} is no program in the image", program.0);
    }
    if low.contains("--follow") && low.contains("journald") {
        return "Podman follows a log in the journal only when its events go there too".into();
    }
    if low.contains("has dependent containers") {
        return "other containers need it".into();
    }
    let words: Vec<String> = said
        .split_whitespace()
        .map(|w| {
            let bare = w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            let id = bare.len() == 64 && bare.bytes().all(|b| b.is_ascii_hexdigit());
            if id { w.replace(bare, &bare[..12]) } else { w.to_owned() }
        })
        .collect();
    let mut text = words.join(" ");
    if text.chars().count() > 220 {
        text = text.chars().take(219).chain(['…']).collect();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(all: &[(&str, &[&str])]) -> (Vec<String>, HashMap<String, Vec<String>>) {
        let ids = all.iter().map(|(n, _)| (*n).to_owned()).collect();
        (ids, all.iter().map(|(n, d)| ((*n).to_owned(), d.iter().map(|x| (*x).to_owned()).collect())).collect())
    }

    #[test]
    fn those_that_are_needed_come_first() {
        let (ids, needs) = of(&[("web", &["api"]), ("api", &["db", "queue"]), ("db", &[]), ("queue", &[])]);
        assert_eq!(waves(&ids, &needs), [vec!["db", "queue"], vec!["api"], vec!["web"]]);
    }

    #[test]
    fn a_circle_comes_to_an_end() {
        let (ids, needs) = of(&[("a", &["b"]), ("b", &["a"]), ("c", &[])]);
        assert_eq!(waves(&ids, &needs), [vec!["c"], vec!["a", "b"]]);
    }

    #[test]
    fn podmans_words_are_put_plainly() {
        let long = "a".repeat(64);
        assert_eq!(
            plainly(&format!("cannot remove container {long} as it is")),
            "cannot remove container aaaaaaaaaaaa as it is"
        );
        assert_eq!(
            plainly("rootlessport listen tcp 127.0.0.1:8080: bind: address already in use"),
            "port 8080 is taken by another program"
        );
        assert!(plainly(&"ē ".repeat(500)).chars().count() <= 220);
    }

    /// `tools/test-podman.sh cargo test real -- --ignored --skip real_computer`
    #[test]
    #[ignore = "needs the Podman of tools/test-podman.sh"]
    fn a_real_project_starts_in_order_and_stops_in_reverse() {
        let socket = std::path::PathBuf::from(std::env::var_os("BERTH_TEST_SOCKET").expect("tools/test-podman.sh"));
        let list = || podman::fetch(&socket, "/containers/json?all=true", podman::containers).unwrap();
        let of = |p: &str| -> Vec<(String, String)> {
            list().into_iter().filter(|c| c.name.starts_with(p)).map(|c| (c.name, c.id)).collect()
        };
        let did = |what, all: &[(String, String)]| -> Vec<(String, Step)> {
            let ids: Vec<String> = all.iter().map(|(_, id)| id.clone()).collect();
            let steps = std::sync::Mutex::new(Vec::new());
            run(&socket, what, &ids, &Under::default(), &|s| steps.lock().unwrap().push(s));
            let name = |id: &str| all.iter().find(|(_, i)| i == id).unwrap().0.clone();
            let steps = steps.into_inner().unwrap();
            assert!(matches!(steps.last(), Some(Step::Over)));
            steps
                .into_iter()
                .filter_map(|s| match &s {
                    Step::Phase(id, _) | Step::Failed(id, _) => Some((name(id), s)),
                    Step::Over => None,
                })
                .collect()
        };
        let at = |steps: &[(String, Step)], who: &str, f: fn(&Phase) -> bool| {
            steps.iter().position(|(n, s)| n == who && matches!(s, Step::Phase(_, p) if f(p))).expect(who)
        };
        let ready = |p: &Phase| matches!(p, Phase::Ready(..));
        let starting = |p: &Phase| *p == Phase::Starting;

        let orchard = of("orchard-");
        assert_eq!(orchard.len(), 3);
        let steps = did(What::Start, &orchard);
        assert!(at(&steps, "orchard-db", ready) < at(&steps, "orchard-api", starting), "{steps:?}");
        assert!(at(&steps, "orchard-api", ready) < at(&steps, "orchard-web", starting), "{steps:?}");
        assert_eq!(list().iter().filter(|c| c.name.starts_with("orchard-") && c.up()).count(), 3);

        let steps = did(What::Stop, &orchard);
        let still = |p: &Phase| *p == Phase::Still;
        let stopping = |p: &Phase| *p == Phase::Stopping;
        assert!(at(&steps, "orchard-web", still) < at(&steps, "orchard-api", stopping), "{steps:?}");
        assert!(at(&steps, "orchard-api", still) < at(&steps, "orchard-db", stopping), "{steps:?}");
        assert_eq!(list().iter().filter(|c| c.name.starts_with("orchard-") && c.up()).count(), 0);

        let broken = of("kiln-broken");
        let steps = did(What::Start, &broken);
        assert!(steps.iter().any(|(_, s)| matches!(s, Step::Failed(_, why) if why.contains("error 3"))), "{steps:?}");
        let fan = of("kiln-fan");
        did(What::Pause, &fan);
        assert!(list().iter().any(|c| c.name == "kiln-fan" && c.state == podman::State::Paused));
        did(What::Resume, &fan);
        did(What::Restart, &fan);
        assert!(list().iter().any(|c| c.name == "kiln-fan" && c.state == podman::State::Running));
        did(What::Delete, &fan);
        assert!(of("kiln-fan").is_empty());
        did(What::Delete, &orchard);
        assert!(of("orchard-").is_empty());
        let volumes = podman::fetch(&socket, "/volumes/json", podman::volumes).unwrap();
        assert!(volumes.iter().any(|v| v.name == "orchard_data"), "the data stays");
    }
}
