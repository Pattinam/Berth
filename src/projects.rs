//! Which containers belong together, and what to call them.

use std::collections::{BTreeMap, HashMap};

use crate::podman::{Container, State};

#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub name: String,
    /// Where it lives, or what holds it together.
    pub about: String,
    pub boxes: Vec<Container>,
}

impl Project {
    pub fn up(&self) -> usize {
        self.boxes.iter().filter(|c| c.up()).count()
    }

    /// Something in it runs or is about to.
    pub fn live(&self) -> bool {
        self.boxes.iter().any(|c| c.state != State::Stopped)
    }

    /// What its containers are called among their own, in their order.
    pub fn shorts(&self) -> Vec<String> {
        let own = |c: &Container| {
            c.service.clone().unwrap_or_else(|| {
                let rest = c.name.strip_prefix(self.name.as_str()).and_then(|r| r.strip_prefix(['-', '_']));
                rest.filter(|r| !r.is_empty()).unwrap_or(bare(c)).to_owned()
            })
        };
        let mut names: Vec<String> = self.boxes.iter().map(own).collect();
        // `bakery-postgres` beside `bakery-mailpit` is just `postgres`.
        if names.len() > 1
            && let Some(start) = shared_start(names.iter().map(String::as_str))
        {
            for n in &mut names {
                if let Some(r) =
                    n.strip_prefix(start.as_str()).and_then(|r| r.strip_prefix(['-', '_'])).filter(|r| !r.is_empty())
                {
                    *n = r.to_owned();
                }
            }
        }
        names
    }
}

/// The name of a container; Quadlet puts `systemd-` before those that were given none.
fn bare(c: &Container) -> &str {
    let own = c.unit.as_ref().and_then(|_| c.name.strip_prefix("systemd-"));
    own.filter(|n| !n.is_empty()).unwrap_or(&c.name)
}

/// Networks that everything is on, which say nothing about who belongs together.
fn common(net: &str) -> bool {
    matches!(net, "podman" | "bridge" | "host" | "none" | "pasta" | "slirp4netns" | "private")
}

/// By the compose label. Without one, containers that share a pod or a network of their own;
/// otherwise alone. Running projects come first, each kind by name.
pub fn group(all: Vec<Container>, home: &str) -> Vec<Project> {
    let mut named: BTreeMap<String, Vec<Container>> = BTreeMap::new();
    let mut loose = Vec::new();
    for c in all {
        match &c.project {
            Some(p) => named.entry(p.clone()).or_default().push(c),
            None => loose.push(c),
        }
    }
    let mut out: Vec<Project> = named
        .into_iter()
        .map(|(name, boxes)| {
            let about = boxes.iter().find_map(|c| c.folder.as_deref()).map(|f| tilde(f, home));
            Project { about: about.unwrap_or_else(|| containers(boxes.len())), name, boxes }
        })
        .collect();

    // Everything that shares a tie gets the same number.
    let mut of: Vec<usize> = (0..loose.len()).collect();
    fn root(of: &mut [usize], mut i: usize) -> usize {
        while of[i] != i {
            of[i] = of[of[i]];
            i = of[i];
        }
        i
    }
    let mut first: HashMap<String, usize> = HashMap::new();
    for (i, c) in loose.iter().enumerate() {
        let nets = c.networks.iter().filter(|n| !common(n)).map(|n| format!("n{n}"));
        let pod = (!c.pod.is_empty()).then(|| format!("p{}", c.pod));
        for tie in nets.chain(pod) {
            let j = *first.entry(tie).or_insert(i);
            let (a, b) = (root(&mut of, i), root(&mut of, j));
            of[a.max(b)] = a.min(b);
        }
    }
    let mut parts: BTreeMap<usize, Vec<Container>> = BTreeMap::new();
    for (i, c) in loose.into_iter().enumerate() {
        let r = root(&mut of, i);
        parts.entry(r).or_default().push(c);
    }
    for boxes in parts.into_values() {
        let mut nets: BTreeMap<&str, usize> = BTreeMap::new();
        for n in boxes.iter().flat_map(|c| &c.networks).filter(|n| !common(n)) {
            *nets.entry(n).or_default() += 1;
        }
        let net = nets.into_iter().max_by_key(|(_, n)| *n).map(|(n, _)| n.to_owned());
        let start = if boxes.len() > 1 { shared_start(boxes.iter().map(bare)) } else { None };
        let name = start.unwrap_or_else(|| match (&net, boxes.len()) {
            (Some(n), 2..) if boxes.iter().any(|c| c.unit.is_some()) => {
                n.strip_prefix("systemd-").unwrap_or(n).to_owned()
            }
            (Some(n), 2..) => n.clone(),
            _ => bare(&boxes[0]).to_owned(),
        });
        let about = match (&net, boxes.len()) {
            (Some(n), 2..) => format!("{} on {n}", containers(boxes.len())),
            (_, 1) if boxes[0].unit.is_some() => "a unit of systemd".into(),
            (_, 1) => "on its own".into(),
            _ => containers(boxes.len()),
        };
        // Two with one name would be one to the eye and to the keys.
        let mut free = name.clone();
        let mut n = 2;
        while out.iter().any(|p| p.name == free) {
            free = format!("{name} {n}");
            n += 1;
        }
        out.push(Project { name: free, about, boxes });
    }
    for p in &mut out {
        p.boxes.sort_by(|a, b| a.name.cmp(&b.name));
    }
    out.sort_by(|a, b| b.live().cmp(&a.live()).then_with(|| a.name.cmp(&b.name)));
    out
}

pub fn containers(n: usize) -> String {
    if n == 1 { "1 container".into() } else { format!("{n} containers") }
}

pub fn tilde(path: &str, home: &str) -> String {
    match path.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => format!("~{rest}"),
        _ => path.to_owned(),
    }
}

/// The words that all the names start with: `orchard` for `orchard-nginx` and `orchard-mongo`.
fn shared_start<'a>(mut names: impl Iterator<Item = &'a str>) -> Option<String> {
    let words = |n: &'a str| n.split(['-', '_']);
    let mut same: Vec<&str> = words(names.next()?).collect();
    for n in names {
        let k = same.iter().zip(words(n)).take_while(|(a, b)| *a == b).count();
        same.truncate(k);
    }
    (!same.is_empty()).then(|| same.join("-"))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::podman::Health;

    pub fn boxed(name: &str, project: Option<&str>, nets: &[&str], up: bool) -> Container {
        Container {
            files: Vec::new(),
            unit: None,
            id: format!("id-{name}"),
            name: name.into(),
            image: "docker.io/library/mongo:9".into(),
            image_id: String::new(),
            state: if up { State::Running } else { State::Stopped },
            health: Health::None,
            started: 0,
            ended: 0,
            exit: 0,
            ports: vec![],
            networks: nets.iter().map(|n| n.to_string()).collect(),
            pod: String::new(),
            project: project.map(Into::into),
            folder: project.map(|p| format!("/home/me/src/{p}")),
            service: None,
        }
    }

    #[test]
    fn groups_by_label_then_by_network() {
        let got = group(
            vec![
                boxed("printer-web", Some("printer"), &["printer-net"], false),
                boxed("orchard-nginx", None, &["orchard-net"], false),
                boxed("orchard-edge", None, &["orchard-net", "orchard-box"], true),
                boxed("orchard-kitchen", None, &["orchard-box"], false),
                boxed("kiln", None, &["kiln-net"], false),
                boxed("kiln-mermaid", None, &["kiln-net"], false),
                boxed("redis", None, &["podman"], false),
                boxed("scratch", None, &["podman"], false),
            ],
            "/home/me",
        );
        let names: Vec<_> = got.iter().map(|p| (p.name.as_str(), p.about.as_str(), p.boxes.len())).collect();
        assert_eq!(
            names,
            [
                ("orchard", "3 containers on orchard-net", 3),
                ("kiln", "2 containers on kiln-net", 2),
                ("printer", "~/src/printer", 1),
                ("redis", "on its own", 1),
                ("scratch", "on its own", 1),
            ]
        );
    }

    #[test]
    fn names_are_short_among_their_own() {
        let p = group(vec![boxed("kiln", None, &["k"], false), boxed("kiln-mermaid", None, &["k"], false)], "");
        assert_eq!(p[0].shorts(), ["kiln", "mermaid"]);
        let mut boxes = vec![
            boxed("bakery-db", Some("bakery-dev"), &[], false),
            boxed("bakery-web", Some("bakery-dev"), &[], false),
        ];
        for b in &mut boxes {
            b.service = Some(b.name.clone());
        }
        assert_eq!(group(boxes, "")[0].shorts(), ["db", "web"]);
    }

    #[test]
    fn a_loose_group_never_takes_a_named_projects_name() {
        let got = group(vec![boxed("a", Some("printer"), &[], false), boxed("printer", None, &[], false)], "");
        assert_eq!(got.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["printer", "printer 2"]);
    }

    #[test]
    fn home_is_a_tilde_only_when_it_is_home() {
        assert_eq!(tilde("/home/me/x", "/home/me"), "~/x");
        assert_eq!(tilde("/home/mean/x", "/home/me"), "/home/mean/x");
        assert_eq!(tilde("/x", ""), "/x");
    }
}
