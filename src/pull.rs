//! Images from registries: fetching them, and asking whether there are newer ones.
//!
//! Podman does both. What is fetched only takes the name of the older image: containers go on
//! running the one they were made from until they are made anew.

use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader},
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use crate::podman::{self, API, Image, http};

/// A registry may think for a while before its next word.
const LONG: Duration = Duration::from_secs(300);
/// So many registries are asked at a time.
const AT_ONCE: usize = 6;

/// How far one image is. Bytes as soon as Podman tells them, layers until then.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Far {
    pub done: u64,
    pub of: u64,
    pub bytes: bool,
}

#[derive(Debug)]
pub enum Word {
    /// The image at this place, or so many have answered.
    At(usize, Far),
    Fetched(Fetched),
    Looked(Looked),
}

#[derive(Debug, Default)]
pub struct Fetched {
    /// These names lead to another image than before.
    pub new: Vec<String>,
    pub same: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub stopped: bool,
    /// What there is now, if it could be read.
    pub images: Option<Vec<Image>>,
}

#[derive(Debug, Default)]
pub struct Looked {
    pub newer: Vec<String>,
    pub same: usize,
    /// Those that could not be compared, and why.
    pub unknown: Vec<(String, String)>,
    pub stopped: bool,
}

/// Stops it from another thread. What Podman has of an unfinished image it throws away.
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<Mutex<(bool, Option<http::Closer>)>>);

impl Stop {
    fn lock(&self) -> MutexGuard<'_, (bool, Option<http::Closer>)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn stop(&self) {
        let mut s = self.lock();
        s.0 = true;
        if let Some(c) = s.1.take() {
            c.close();
        }
    }

    fn is(&self) -> bool {
        self.lock().0
    }

    /// Closes this one when it is time, which may be at once.
    fn holds(&self, c: http::Closer) {
        let mut s = self.lock();
        if s.0 { c.close() } else { s.1 = Some(c) }
    }
}

/// The whole name of an image, as a person writes it: `nginx` is `docker.io/library/nginx:latest`,
/// as it is for Docker. A command to fetch it may be pasted. None: it is no such name.
pub fn full(typed: &str) -> Option<String> {
    let mut name = typed.trim();
    for start in ["podman pull ", "docker pull ", "https://", "docker://"] {
        name = name.strip_prefix(start).unwrap_or(name).trim();
    }
    let (rest, digest) = name.split_once('@').map_or((name, None), |(r, d)| (r, Some(d)));
    if let Some(d) = digest {
        let hex = d.strip_prefix("sha256:")?;
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
    }
    // The colon of a port stands before a slash.
    let slash = rest.rfind('/').map_or(0, |i| i + 1);
    let (path, tag) = match rest[slash..].find(':') {
        Some(i) => (&rest[..slash + i], Some(&rest[slash + i + 1..])),
        None => (rest, None),
    };
    let good = |t: &str, more: &str| {
        t.starts_with(|c: char| c.is_ascii_alphanumeric())
            && t.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c))
    };
    if tag.is_some_and(|t| t.len() > 128 || !(good(t, "._-") || t.starts_with('_') && good(&t[1..], "._-"))) {
        return None;
    }
    let (host, path) = match path.split_once('/') {
        Some((h, p)) if h == "localhost" || h.contains(['.', ':']) => (h, p.to_owned()),
        Some(_) => ("docker.io", path.to_owned()),
        None => ("docker.io", format!("library/{path}")),
    };
    let lower = !path.chars().any(|c| c.is_ascii_uppercase());
    if !good(host, ".:-") || !lower || !path.split('/').all(|p| good(p, "._-")) {
        return None;
    }
    Some(match (tag, digest) {
        (_, Some(d)) => format!("{host}/{path}@{d}"),
        (t, None) => format!("{host}/{path}:{}", t.unwrap_or("latest")),
    })
}

/// Whether a registry can be asked for it: not what was built here, nor what is named by its own
/// contents and never changes.
pub fn fetchable(name: &str) -> bool {
    !name.starts_with("localhost/") && !name.contains('@') && name.split_once('/').is_some_and(|(h, _)| h.contains('.'))
}

/// What Podman has said of one image so far.
#[derive(Default)]
struct Layers(HashMap<String, (u64, u64, bool)>);

impl Layers {
    /// Takes one line of its answer.
    fn take(&mut self, line: &str) -> io::Result<()> {
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct Line {
            id: String,
            status: String,
            error: String,
            #[serde(rename = "progressDetail")]
            detail: Option<Detail>,
        }
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct Detail {
            current: u64,
            total: u64,
        }
        let Ok(l) = serde_json::from_str::<Line>(line) else { return Ok(()) };
        if !l.error.is_empty() {
            return Err(io::Error::other(l.error));
        }
        if l.id.is_empty() {
            return Ok(());
        }
        let of = self.0.entry(l.id).or_default();
        if let Some(d) = l.detail.filter(|d| d.total > 0) {
            (of.0, of.1) = (d.current.min(d.total), d.total);
        }
        if matches!(l.status.as_str(), "Download complete" | "Already exists" | "Pull complete") {
            (of.0, of.2) = (of.1, true);
        }
        Ok(())
    }

    fn far(&self) -> Far {
        let sum = |f: fn(&(u64, u64, bool)) -> u64| self.0.values().map(f).sum::<u64>();
        match sum(|l| l.1) {
            0 => Far { done: sum(|l| u64::from(l.2)), of: self.0.len() as u64, bytes: false },
            of => Far { done: sum(|l| l.0), of, bytes: true },
        }
    }
}

fn one(socket: &Path, name: &str, stop: &Stop, tell: impl Fn(Far)) -> io::Result<()> {
    // Podman's own way of fetching does not say how far it is; the one it has for Docker's programs does.
    let asked = http::post(socket, &format!("/v1.41/images/create?fromImage={}", http::part(name)), LONG)?;
    stop.holds(asked.closer()?);
    let mut layers = Layers::default();
    let mut last = Far::default();
    for line in BufReader::new(asked.answer()?).lines() {
        layers.take(&line?)?;
        let far = layers.far();
        if far != last {
            last = far;
            tell(far);
        }
    }
    Ok(())
}

/// Names, and the images they lead to.
pub fn names(images: &[Image]) -> HashMap<String, String> {
    images.iter().flat_map(|i| i.names.iter().map(|n| (n.clone(), i.id.clone()))).collect()
}

/// Fetches one after another; their layers come side by side.
pub fn fetch(socket: &Path, all: &[String], stop: &Stop, tell: impl Fn(Word)) {
    let list = || podman::fetch(socket, "/images/json", podman::images);
    let mut out = Fetched::default();
    let before = match list() {
        Ok(l) => names(&l),
        Err(e) => {
            out.failed = all.iter().map(|n| (n.clone(), e.to_string())).collect();
            return tell(Word::Fetched(out));
        }
    };
    let mut came = Vec::new();
    for (i, name) in all.iter().enumerate() {
        if stop.is() {
            break;
        }
        tell(Word::At(i, Far::default()));
        match one(socket, name, stop, |far| tell(Word::At(i, far))) {
            // Closed by us, the answer may look whole.
            _ if stop.is() => break,
            Ok(()) => came.push(name.clone()),
            Err(e) => out.failed.push((name.clone(), e.to_string())),
        }
    }
    out.stopped = stop.is();
    let now = list().ok();
    let after = now.as_deref().map(names).unwrap_or_default();
    for name in came {
        match (before.get(&name), after.get(&name)) {
            (Some(a), Some(b)) if a == b => out.same.push(name),
            _ => out.new.push(name),
        }
    }
    out.images = now;
    tell(Word::Fetched(out));
}

/// Whether the registry has another image under this name. Nothing is fetched.
fn is_newer(said: &[u8], digests: &[String]) -> io::Result<bool> {
    #[derive(serde::Deserialize)]
    struct Index {
        manifests: Option<Vec<One>>,
    }
    #[derive(serde::Deserialize)]
    struct One {
        digest: String,
    }
    let there = serde_json::from_slice::<Index>(said)?.manifests.unwrap_or_default();
    if there.is_empty() || digests.is_empty() {
        // One made for a single kind of processor has no list, and Podman does not give its own number.
        return Err(io::Error::other("only fetching it tells"));
    }
    Ok(!there.iter().any(|m| digests.contains(&m.digest)))
}

/// Asks the registries about each of these names.
pub fn look(socket: &Path, all: &[(String, Vec<String>)], stop: &Stop, tell: impl Fn(Word) + Sync) {
    let out = Mutex::new((Looked::default(), 0));
    let next = AtomicUsize::new(0);
    thread::scope(|s| {
        for _ in 0..AT_ONCE.min(all.len()) {
            s.spawn(|| {
                while let Some((name, digests)) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if stop.is() {
                        return;
                    }
                    let said = http::get(socket, &format!("{API}/manifests/{}/json", http::part(name)));
                    let said = said.and_then(|s| is_newer(&s, digests));
                    let mut out = out.lock().unwrap_or_else(PoisonError::into_inner);
                    match said {
                        Ok(true) => out.0.newer.push(name.clone()),
                        Ok(false) => out.0.same += 1,
                        Err(e) => out.0.unknown.push((name.clone(), e.to_string())),
                    }
                    out.1 += 1;
                    tell(Word::At(out.1, Far::default()));
                }
            });
        }
    });
    let mut out = out.into_inner().unwrap_or_else(PoisonError::into_inner).0;
    out.newer.sort();
    out.unknown.sort();
    out.stopped = stop.is();
    tell(Word::Looked(out));
}

/// A registry's words, put plainly.
pub fn plainly(why: &str) -> String {
    let low = why.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|w| low.contains(w));
    if has(&["toomanyrequests", "too many requests", "rate limit"]) {
        "the registry wants a pause: too much was fetched from it lately".into()
    } else if has(&["manifest unknown", "not found", "name unknown"]) {
        "the registry has no image of that name".into()
    } else if has(&["denied", "unauthorized", "authentication required"]) {
        "there is no such image, or it wants you to sign in with: podman login".into()
    } else if has(&["no such host", "dial tcp", "network is unreachable", "i/o timeout"]) {
        "its registry cannot be reached".into()
    } else if has(&["no space left"]) {
        "the disk is full".into()
    } else {
        crate::act::plainly(why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_completed_as_docker_does() {
        let f = |t: &str| full(t).unwrap_or_default();
        assert_eq!(f("nginx"), "docker.io/library/nginx:latest");
        assert_eq!(f(" podman pull nginx:1.29 "), "docker.io/library/nginx:1.29");
        assert_eq!(f("deluan/navidrome"), "docker.io/deluan/navidrome:latest");
        assert_eq!(f("quay.io/keycloak/keycloak:26.8"), "quay.io/keycloak/keycloak:26.8");
        assert_eq!(f("attic:5000/web"), "attic:5000/web:latest");
        let digest = format!("sha256:{}", "a".repeat(64));
        assert_eq!(f(&format!("nginx:1.29@{digest}")), format!("docker.io/library/nginx@{digest}"));
        for bad in ["", "ng inx", "Nginx", "nginx:", "-x", "a//b", "nginx@sha256:12", "a/../b", "nginx?x=1", "x:t/"] {
            assert_eq!(full(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_what_a_registry_has_is_asked_for() {
        assert!(fetchable("docker.io/library/mongo:9"));
        assert!(!fetchable("localhost/web:latest") && !fetchable("web:latest"));
        assert!(!fetchable("docker.io/library/mongo@sha256:12"));
    }

    #[test]
    fn progress_counts_layers_until_bytes_are_known() {
        let mut l = Layers::default();
        l.take(r#"{"status":"Pulling fs layer","progressDetail":{},"id":"a"}"#).unwrap();
        l.take(r#"{"status":"Already exists","progressDetail":{},"id":"b"}"#).unwrap();
        assert_eq!(l.far(), Far { done: 1, of: 2, bytes: false });
        l.take(r#"{"status":"Downloading","progressDetail":{"current":30,"total":100},"id":"a"}"#).unwrap();
        assert_eq!(l.far(), Far { done: 30, of: 100, bytes: true });
        l.take(r#"{"status":"Download complete","progressDetail":{},"id":"a"}"#).unwrap();
        assert_eq!(l.far(), Far { done: 100, of: 100, bytes: true });
        assert!(l.take(r#"{"error":"unexpected EOF"}"#).is_err());
    }

    #[test]
    fn newer_is_what_has_none_of_our_numbers() {
        let said = br#"{"manifests":[{"digest":"sha256:1"},{"digest":"sha256:2"}]}"#;
        assert!(!is_newer(said, &["sha256:9".into(), "sha256:2".into()]).unwrap());
        assert!(is_newer(said, &["sha256:9".into()]).unwrap());
        assert!(is_newer(said, &[]).is_err(), "what cannot be compared is not called new");
        assert!(is_newer(br#"{"manifests":null}"#, &["sha256:9".into()]).is_err());
    }

    /// It fetches three small images from docker.io.
    #[test]
    #[ignore = "needs the Podman of tools/test-podman.sh, and the internet"]
    fn real_images_are_compared_fetched_and_stopped() {
        let socket = std::path::PathBuf::from(std::env::var_os("BERTH_TEST_SOCKET").expect("tools/test-podman.sh"));
        let words = Mutex::new(Vec::new());
        let tell = |w| words.lock().unwrap().push(w);
        let last = || words.lock().unwrap().pop().unwrap();
        let (old, new) = ("docker.io/library/busybox:1.35".to_owned(), "docker.io/library/busybox:1.36".to_owned());
        let none = "docker.io/library/busybox:no-such-tag".to_owned();
        fetch(&socket, &[old.clone(), none.clone()], &Stop::default(), tell);
        let Word::Fetched(f) = last() else { panic!() };
        assert_eq!((f.new, f.failed.len()), (vec![old.clone()], 1));
        assert!(plainly(&f.failed[0].1).contains("no image of that name"), "{:?}", f.failed);

        // The older one under the newer one's name is what a tag looks like that has moved on.
        let podman = std::env::var("BERTH_TEST_PODMAN").unwrap();
        let mut p = podman.split(' ');
        let done = std::process::Command::new(p.next().unwrap()).args(p).args(["tag", &old, &new]).status().unwrap();
        assert!(done.success());
        let list = || podman::fetch(&socket, "/images/json", podman::images).unwrap();
        let of = |n: &String| (n.clone(), list().into_iter().find(|i| i.names.contains(n)).unwrap().digests);
        look(&socket, &[of(&old), of(&new)], &Stop::default(), tell);
        let Word::Looked(l) = last() else { panic!() };
        assert_eq!((l.newer, l.same, l.unknown.len()), (vec![new.clone()], 1, 0));
        fetch(&socket, &[new.clone(), old.clone()], &Stop::default(), tell);
        let Word::Fetched(f) = last() else { panic!() };
        assert_eq!((f.new, f.same), (vec![new.clone()], vec![old]));

        let stop = Stop::default();
        let large = "docker.io/library/node:22-alpine".to_owned();
        fetch(&socket, std::slice::from_ref(&large), &stop, |w| {
            if matches!(w, Word::At(_, f) if f.of > 0) {
                stop.stop();
            }
            tell(w);
        });
        let Word::Fetched(f) = last() else { panic!() };
        assert!(f.stopped && f.new.is_empty() && f.failed.is_empty(), "{f:?}");
        assert!(!names(&list()).contains_key(&large));
    }
}
