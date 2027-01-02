//! What Podman says about its containers, in the words berth uses.

pub mod http;
mod more;

pub use more::*;

use std::{collections::HashMap, path::Path};

use serde::Deserialize;

pub const API: &str = "/v5.0.0/libpod";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    /// Not yet, or no longer, but on its way: created and starting, stopping, restarting.
    Moving,
    Paused,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    None,
    Starting,
    Good,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub host: u16,
    pub inside: u16,
    pub tcp: bool,
    /// Other computers on the network can reach it.
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub image_id: String,
    pub state: State,
    pub health: Health,
    /// Seconds since 1970.
    pub started: i64,
    pub ended: i64,
    pub exit: i32,
    pub ports: Vec<Port>,
    pub networks: Vec<String>,
    pub pod: String,
    pub project: Option<String>,
    pub folder: Option<String>,
    pub service: Option<String>,
    /// The files compose read, where they are not the usual one.
    pub files: Vec<String>,
    /// The systemd unit that makes it anew each time it starts: Quadlet's.
    pub unit: Option<String>,
}

impl Container {
    pub fn up(&self) -> bool {
        matches!(self.state, State::Running | State::Paused)
    }
}

/// One look at how much a container uses.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub id: String,
    pub memory: u64,
    /// Processor time in all, and when that was read, in nanoseconds.
    pub cpu: u64,
    pub at: u64,
    /// Bytes that came in and went out by the network, in all.
    pub came: u64,
    pub went: u64,
}

fn list<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

fn map<'de, D>(d: D) -> Result<HashMap<String, String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<HashMap<String, String>>::deserialize(d)?.unwrap_or_default())
}

/// The files of a project, seen from its folder. None if compose finds them by itself.
fn compose_files(label: &str) -> Vec<String> {
    const USUAL: [&str; 4] = ["compose.yaml", "compose.yml", "docker-compose.yml", "docker-compose.yaml"];
    // A path that is not whole was written from wherever compose was called; its folder is the project's.
    let seen = |f: &str| if f.starts_with('/') { f.to_owned() } else { f.rsplit('/').next().unwrap_or(f).to_owned() };
    let all: Vec<String> = label.split(',').map(str::trim).filter(|f| !f.is_empty()).map(seen).collect();
    let usual = |f: &String| USUAL.contains(&f.rsplit('/').next().unwrap_or(f));
    if all.len() == 1 && usual(&all[0]) { Vec::new() } else { all }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawContainer {
    id: String,
    #[serde(default, deserialize_with = "list")]
    names: Vec<String>,
    #[serde(default)]
    image: String,
    #[serde(default, rename = "ImageID")]
    image_id: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    started_at: i64,
    #[serde(default)]
    exited_at: i64,
    #[serde(default)]
    exit_code: i32,
    #[serde(default)]
    is_infra: bool,
    #[serde(default, deserialize_with = "list")]
    ports: Vec<RawPort>,
    #[serde(default, deserialize_with = "list")]
    networks: Vec<String>,
    #[serde(default)]
    pod_name: String,
    #[serde(default, deserialize_with = "map")]
    labels: HashMap<String, String>,
}

#[derive(Deserialize)]
struct RawPort {
    #[serde(default)]
    host_ip: String,
    #[serde(default)]
    container_port: u16,
    #[serde(default)]
    host_port: u16,
    #[serde(default)]
    range: u16,
    #[serde(default)]
    protocol: String,
}

impl From<RawContainer> for Container {
    fn from(mut r: RawContainer) -> Self {
        let state = match r.state.as_str() {
            "running" => State::Running,
            "paused" => State::Paused,
            "initialized" | "stopping" | "removing" | "restarting" => State::Moving,
            _ => State::Stopped,
        };
        let health = match r.status.as_str() {
            "healthy" => Health::Good,
            "unhealthy" => Health::Bad,
            "starting" => Health::Starting,
            _ => Health::None,
        };
        let mut ports: Vec<Port> = Vec::new();
        for p in &r.ports {
            for i in 0..p.range.clamp(1, 16) {
                let port = Port {
                    host: p.host_port.saturating_add(i),
                    inside: p.container_port.saturating_add(i),
                    tcp: p.protocol != "udp",
                    open: !(p.host_ip.starts_with("127.") || p.host_ip == "::1" || p.host_ip == "localhost"),
                };
                // The same port for IPv4 and IPv6 is one address to a person.
                match ports.iter_mut().find(|q| (q.host, q.tcp) == (port.host, port.tcp)) {
                    Some(q) => q.open |= port.open,
                    None if port.host > 0 => ports.push(port),
                    None => {}
                }
            }
        }
        ports.sort_by_key(|p| (!p.tcp, p.host));
        let mut label = |names: [&str; 2]| names.iter().find_map(|n| r.labels.remove(*n)).filter(|v| !v.is_empty());
        let project = label(["com.docker.compose.project", "io.podman.compose.project"]);
        // podman-compose writes the name of a unit too, one that mostly does not exist.
        let unit = label(["PODMAN_SYSTEMD_UNIT", ""]).filter(|u| project.is_none() && u.ends_with(".service"));
        let files = label(["com.docker.compose.project.config_files", ""]);
        Container {
            unit,
            files: files.as_deref().map(compose_files).unwrap_or_default(),
            project,
            folder: label(["com.docker.compose.project.working_dir", ""]).map(|f| crate::words::slashes(&f)),
            service: label(["com.docker.compose.service", "io.podman.compose.service"]),
            name: r.names.into_iter().next().unwrap_or_else(|| r.id.chars().take(12).collect()),
            id: r.id,
            image: r.image,
            image_id: r.image_id,
            state,
            health,
            started: r.started_at,
            ended: r.exited_at,
            exit: r.exit_code,
            ports,
            networks: r.networks,
            pod: r.pod_name,
        }
    }
}

/// Every container, stopped ones too. A pod's own helper is not shown as one.
pub fn containers(json: &[u8]) -> serde_json::Result<Vec<Container>> {
    let raw: Option<Vec<RawContainer>> = serde_json::from_slice(json)?;
    Ok(raw.into_iter().flatten().filter(|r| !r.is_infra).map(Container::from).collect())
}

/// The pods with nothing in them but their helper: a project that was made and never filled.
pub fn empty_pods(json: &[u8]) -> serde_json::Result<Vec<String>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct RawPod {
        name: String,
        #[serde(default)]
        infra_id: String,
        #[serde(default, deserialize_with = "list")]
        containers: Vec<RawIn>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct RawIn {
        id: String,
    }
    let raw: Option<Vec<RawPod>> = serde_json::from_slice(json)?;
    let mut names: Vec<String> = raw
        .into_iter()
        .flatten()
        .filter(|p| p.containers.iter().all(|c| c.id == p.infra_id))
        .map(|p| p.name.strip_prefix("pod_").map(str::to_owned).unwrap_or(p.name))
        .collect();
    names.sort();
    Ok(names)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    pub memory: u64,
    pub free: u64,
    pub processors: u32,
}

/// The computer's memory, from its own `/proc/meminfo`: Podman counts what the system keeps of
/// files as used, and would call a healthy laptop full.
pub fn room(meminfo: &str, processors: u32) -> Option<Room> {
    let kb = |name: &str| -> Option<u64> {
        let l = meminfo.lines().find(|l| l.starts_with(name))?;
        l.split_whitespace().nth(1)?.parse().ok()
    };
    Some(Room { memory: kb("MemTotal:")? * 1024, free: kb("MemAvailable:")? * 1024, processors })
}

/// One line of the figures' stream.
pub fn samples(json: &str) -> serde_json::Result<Vec<Sample>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Line {
        #[serde(default, deserialize_with = "list")]
        stats: Vec<Raw>,
    }
    #[derive(Deserialize)]
    struct Raw {
        #[serde(rename = "ContainerID")]
        id: String,
        #[serde(rename = "MemUsage", default)]
        memory: u64,
        #[serde(rename = "CPUNano", default)]
        cpu: u64,
        #[serde(rename = "SystemNano", default)]
        at: u64,
        #[serde(rename = "Network", default)]
        nets: Option<HashMap<String, Net>>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Net {
        #[serde(default)]
        rx_bytes: u64,
        #[serde(default)]
        tx_bytes: u64,
    }
    let line: Line = serde_json::from_str(json)?;
    let one = |r: Raw| {
        let nets = r.nets.unwrap_or_default();
        Sample {
            id: r.id,
            memory: r.memory,
            cpu: r.cpu,
            at: r.at,
            came: nets.values().map(|n| n.rx_bytes).sum(),
            went: nets.values().map(|n| n.tx_bytes).sum(),
        }
    };
    Ok(line.stats.into_iter().map(one).collect())
}

/// One line that a container wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// Milliseconds since 1970.
    pub at: i64,
    pub text: String,
}

/// Cuts a log's stream into lines, as it comes. Podman puts eight bytes before each piece (which output, and
/// how long), except for a container with a terminal, whose output comes bare.
#[derive(Default)]
pub struct Cutter {
    /// A piece that is not whole yet.
    raw: Vec<u8>,
    bare: Option<bool>,
    /// The two outputs are told apart, so that halves of their lines do not mix.
    rest: [Vec<u8>; 2],
}

impl Cutter {
    pub fn take(&mut self, new: &[u8], line: &mut impl FnMut(Said)) -> std::io::Result<()> {
        self.raw.extend_from_slice(new);
        let mut at = 0;
        while self.bare != Some(true) {
            let Some((head, more)) = self.raw[at..].split_first_chunk::<8>() else { break };
            if head[0] > 2 || head[1..4] != [0, 0, 0] {
                if self.bare == Some(false) {
                    return Err(std::io::ErrorKind::InvalidData.into());
                }
                self.bare = Some(true);
                break;
            }
            self.bare = Some(false);
            let len = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
            let Some(piece) = more.get(..len) else { break };
            let rest = &mut self.rest[usize::from(head[0] == 2)];
            rest.extend_from_slice(piece);
            // A piece ends a line whether or not it says so: Podman frames by the line.
            if !rest.ends_with(b"\n") {
                rest.push(b'\n');
            }
            lines(rest, line);
            at += 8 + len;
        }
        self.raw.drain(..at);
        if self.bare == Some(true) {
            self.rest[0].append(&mut self.raw);
            lines(&mut self.rest[0], line);
        }
        Ok(())
    }

    /// Nothing more comes: a terminal's last line may have no end.
    pub fn end(mut self, line: &mut impl FnMut(Said)) {
        if self.bare != Some(false) {
            self.rest[0].append(&mut self.raw);
        }
        if let Some(said) = said(&self.rest[0]) {
            line(said);
        }
    }
}

/// Takes the whole lines out of `rest`.
fn lines(rest: &mut Vec<u8>, line: &mut impl FnMut(Said)) {
    let Some(end) = rest.iter().rposition(|b| *b == b'\n') else { return };
    rest[..end].split(|b| *b == b'\n').filter_map(said).for_each(line);
    rest.drain(..=end);
}

fn said(line: &[u8]) -> Option<Said> {
    let line = String::from_utf8_lossy(line);
    let line = line.trim_end_matches(['\n', '\r']);
    let (when, text) = line.split_once(' ').unwrap_or((line, ""));
    let at = when.parse::<jiff::Timestamp>().ok()?.as_millisecond();
    Some(Said { at, text: plain(text) })
}

/// Without the colors and cursor moves meant for a terminal; at most 2000 letters of it.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(2000));
    let mut it = text.chars().peekable();
    let mut n = 0;
    while let Some(c) = it.next() {
        if n >= 2000 {
            out.push('…');
            break;
        }
        match c {
            '\u{1b}' => match it.next() {
                Some('[') => while it.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => while it.next().is_some_and(|c| c != '\u{7}' && c != '\u{1b}') {},
                _ => {}
            },
            '\t' => {
                out.push_str("    ");
                n += 4
            }
            c if c.is_control() => {}
            c => {
                out.push(c);
                n += 1
            }
        }
    }
    out
}

pub fn fetch<T>(socket: &Path, path: &str, read: impl Fn(&[u8]) -> serde_json::Result<T>) -> std::io::Result<T> {
    let body = http::get(socket, &format!("{API}{path}"))?;
    read(&body).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_container_is_read_with_its_project_and_ports() {
        let json = br#"[
          {"Id":"a1","Names":["printer-dev"],"Image":"localhost/printer:latest","State":"running","Status":"healthy",
           "StartedAt":1796756285,"ExitedAt":-62135596800,"IsInfra":false,"Networks":["printer-net"],"PodName":"pod_printer",
           "Ports":[{"host_ip":"127.0.0.1","container_port":80,"host_port":8000,"range":2,"protocol":"tcp"},
                    {"host_ip":"","container_port":27017,"host_port":27017,"range":1,"protocol":"tcp"}],
           "Labels":{"com.docker.compose.project":"printer","com.docker.compose.service":"web","com.docker.compose.project.working_dir":"/src/printer"}},
          {"Id":"b2","Names":["lone"],"State":"exited","Status":"","ExitCode":137,"Ports":null,"Labels":null,"Networks":null},
          {"Id":"c3","Names":["infra"],"State":"running","IsInfra":true}]"#;
        let all = containers(json).unwrap();
        assert_eq!(all.len(), 2, "a pod's helper is left out");
        let c = &all[0];
        assert_eq!((c.state, c.health), (State::Running, Health::Good));
        assert_eq!(
            (c.project.as_deref(), c.service.as_deref(), c.folder.as_deref()),
            (Some("printer"), Some("web"), Some("/src/printer"))
        );
        assert_eq!(
            c.ports.iter().map(|p| (p.host, p.inside, p.open)).collect::<Vec<_>>(),
            [(8000, 80, false), (8001, 81, false), (27017, 27017, true)]
        );
        assert_eq!((all[1].state, all[1].exit), (State::Stopped, 137));
        assert!(containers(b"null").unwrap().is_empty());
    }

    #[test]
    fn a_pod_with_only_its_helper_is_empty() {
        let json = br#"[{"Name":"pod_quarry","InfraId":"","Containers":[]},{"Name":"pod_printer","InfraId":"i","Containers":[{"Id":"i"},{"Id":"a"}]},{"Name":"mine","InfraId":"i","Containers":[{"Id":"i"}]}]"#;
        assert_eq!(empty_pods(json).unwrap(), ["mine", "quarry"]);
    }

    fn framed(parts: &[(u8, &str)]) -> Vec<u8> {
        parts
            .iter()
            .flat_map(|(w, t)| {
                let mut v = vec![*w, 0, 0, 0];
                v.extend((t.len() as u32).to_be_bytes());
                v.extend(t.as_bytes());
                v
            })
            .collect()
    }

    /// The lines of a log: the same, whether it comes at once or in crumbs.
    fn lines(bytes: &[u8]) -> Vec<(i64, String)> {
        let cut = |size: usize| {
            let (mut out, mut cutter) = (Vec::new(), Cutter::default());
            let mut line = |s: Said| out.push((s.at, s.text));
            for part in bytes.chunks(size) {
                cutter.take(part, &mut line).unwrap();
            }
            cutter.end(&mut line);
            out
        };
        let out = cut(usize::MAX);
        assert_eq!(out, cut(3));
        out
    }

    #[test]
    fn a_log_is_cut_into_plain_lines() {
        let got = lines(&framed(&[
            (1, "2026-12-24T18:55:24-08:00 \u{1b}[32mINFO\u{1b}[0m ready\n"),
            (2, "2026-12-25T02:55:25.5Z a\tb"),
            (1, "2026-12-25T02:55:26Z \n"),
        ]));
        assert_eq!(
            got,
            [(1798167324000, "INFO ready".into()), (1798167325500, "a    b".into()), (1798167326000, String::new())]
        );
    }

    #[test]
    fn a_containers_terminal_is_read_without_frames() {
        let got = lines(b"2026-12-25T02:55:25Z one\r\n2026-12-25T02:55:26Z two");
        assert_eq!(got.iter().map(|g| g.1.as_str()).collect::<Vec<_>>(), ["one", "two"]);
        assert!(lines(b"").is_empty());
    }

    #[test]
    fn a_broken_letter_or_an_endless_line_does_no_harm() {
        let mut bytes = b"2026-12-25T02:55:25Z ".to_vec();
        bytes.extend([0xff, 0xfe]);
        bytes.extend("ē".repeat(5000).bytes());
        let got = lines(&bytes);
        assert_eq!(got[0].1.chars().count(), 2001);
    }

    #[test]
    fn figures_are_read() {
        let s = samples(
            r#"{"Error":null,"Stats":[{"ContainerID":"a","CPUNano":5,"SystemNano":9,"MemUsage":32,
            "Network":{"eth0":{"RxBytes":7,"TxBytes":1},"eth1":{"RxBytes":3,"TxBytes":1}}}]}"#,
        )
        .unwrap();
        assert_eq!(s, [Sample { id: "a".into(), memory: 32, cpu: 5, at: 9, came: 10, went: 2 }]);
        assert!(samples(r#"{"Error":null,"Stats":null}"#).unwrap().is_empty());
    }

    #[test]
    fn free_memory_counts_what_the_system_would_give_back() {
        let r = room("MemTotal: 100 kB\nMemFree: 5 kB\nMemAvailable:   60 kB\n", 8).unwrap();
        assert_eq!((r.memory, r.free), (100 * 1024, 60 * 1024));
    }
}
