//! A new container from an image: what was written in the sheet is read here, and Podman is told.
//!
//! The lines are written as for `podman run`, so that what a page on the internet says can be pasted:
//! `127.0.0.1:8080:80`, `shop-data:/data:ro`, `TZ=UTC`.

use std::{collections::BTreeMap, io, path::Path, thread, time::Duration};

use serde_json::{Value, json};

use crate::{
    podman::{API, http},
    words::{absolute, in_machine, slashes},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    /// The address it answers at; empty is every one, for the whole network.
    pub at: String,
    pub host: u16,
    pub inside: u16,
    pub udp: bool,
}

impl Port {
    /// Others in the network can reach it.
    pub fn open(&self) -> bool {
        !(self.at.starts_with("127.") || self.at == "::1" || self.at == "localhost")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// A folder of the computer, by its whole path, or the name of a volume.
    pub from: String,
    pub to: String,
    pub how: Vec<String>,
}

impl Place {
    pub fn folder(&self) -> bool {
        absolute(&self.from)
    }
}

/// All that is said of the container to be.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub image: String,
    pub name: String,
    pub ports: Vec<Port>,
    pub places: Vec<Place>,
    pub vars: Vec<(String, String)>,
    pub command: Vec<String>,
}

/// What an image says of itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wants {
    pub ports: Vec<(u16, bool)>,
    pub places: Vec<String>,
}

// ---- reading what was written ----------------------------------------------------------------------

/// The lines that say something, with their places among all.
pub fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().enumerate().map(|(i, l)| (i, l.trim())).filter(|(_, l)| !l.is_empty() && !l.starts_with('#'))
}

pub fn port(line: &str) -> Result<Port, String> {
    let line = line.strip_prefix("-p ").unwrap_or(line).trim();
    let (rest, udp) = match line.rsplit_once('/') {
        Some((r, "udp")) => (r, true),
        Some((r, "tcp")) => (r, false),
        Some(_) => return Err("ends with /tcp or /udp, or with neither".into()),
        None => (line, false),
    };
    let how = || "write it as 8080:80".to_owned();
    let (outer, inside) = rest.rsplit_once(':').ok_or_else(how)?;
    let (at, host) = outer.rsplit_once(':').unwrap_or(("", outer));
    let number = |n: &str| n.parse::<u16>().ok().filter(|n| *n > 0).ok_or_else(how);
    let at = at.trim_start_matches('[').trim_end_matches(']');
    if !at.is_empty() && at != "localhost" && at.parse::<std::net::IpAddr>().is_err() {
        return Err(format!("{at} is no address"));
    }
    let at = match at {
        "localhost" => "127.0.0.1",
        "0.0.0.0" | "::" => "",
        a => a,
    };
    Ok(Port { at: at.into(), host: number(host)?, inside: number(inside)?, udp })
}

/// `home`: what `~` stands for on the computer where it will run.
pub fn place(line: &str, home: &str) -> Result<Place, String> {
    let line = line.strip_prefix("-v ").unwrap_or(line).trim();
    // The colon of a drive is none of those between the parts: `C:/x:/y`. But `c:/y` is a volume with a short name.
    let whole = slashes(line);
    let drive = !whole.starts_with('/')
        && absolute(&whole)
        && whole[2..].split(':').nth(1).is_some_and(|to| to.starts_with('/'));
    let (drive, rest) = if drive { whole.split_at(2) } else { ("", line) };
    let mut parts = rest.splitn(3, ':');
    let (from, to) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let from = &format!("{drive}{from}");
    if from.is_empty() || to.is_empty() {
        return Err("write it as name:/where/in/it".into());
    }
    if !to.starts_with('/') {
        return Err(format!("{to} has to begin with /"));
    }
    let from = match from.strip_prefix('~') {
        Some(rest) if (rest.is_empty() || rest.starts_with('/')) && !home.is_empty() => format!("{home}{rest}"),
        _ => from.to_owned(),
    };
    if from.starts_with('.') || (!absolute(&from) && from.contains('/')) {
        return Err(if cfg!(windows) { "a folder begins with C:/ or ~" } else { "a folder begins with / or ~" }.into());
    }
    if !absolute(&from) && !named(&from) {
        return Err(format!("{from} is no name for a volume"));
    }
    let how = parts.next().unwrap_or_default().split(',').filter(|o| !o.is_empty()).map(str::to_owned).collect();
    Ok(Place { from, to: to.into(), how })
}

/// As in an `.env` file: `export` before it and quotes around the value are left out.
pub fn var(line: &str) -> Result<(String, String), String> {
    let line = line.strip_prefix("export ").or(line.strip_prefix("-e ")).unwrap_or(line).trim();
    let (name, value) = line.split_once('=').ok_or("write it as NAME=value")?;
    let name = name.trim_end();
    if name.is_empty() || name.contains(char::is_whitespace) {
        return Err("write it as NAME=value".into());
    }
    let v = value.trim();
    let bare = ['"', '\''].iter().find_map(|q| v.strip_prefix(*q)?.strip_suffix(*q));
    Ok((name.into(), bare.unwrap_or(v).into()))
}

/// A name that Podman takes for containers and volumes.
pub fn named(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

/// The words of a command, where one in quotes may have spaces. Nothing is filled in as a shell would.
pub fn words(text: &str) -> Result<Vec<String>, String> {
    let (mut out, mut word, mut quote) = (Vec::new(), None::<String>, None);
    let mut all = text.chars();
    while let Some(c) = all.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None | Some('"'), '\\') => word.get_or_insert_default().extend(all.next()),
            (None, c) if c.is_whitespace() => out.extend(word.take()),
            (_, c) => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err("The command has a quote that does not end".into());
    }
    out.extend(word);
    Ok(out)
}

// ---- what to begin with ----------------------------------------------------------------------------

/// What is taken on the computer already.
#[derive(Clone, Debug, Default)]
pub struct Taken {
    /// The names of containers.
    pub names: Vec<String>,
    /// Ports, and who has them now.
    pub ports: Vec<(u16, String)>,
    pub volumes: Vec<String>,
}

fn free(name: &str, taken: impl Fn(&str) -> bool) -> String {
    std::iter::once(name.to_owned()).chain((2..).map(|n| format!("{name}-{n}"))).find(|n| !taken(n)).unwrap_or_default()
}

/// A name for the container, after its image.
pub fn name_for(image: &str, taken: &Taken) -> String {
    let last = image.split('@').next().unwrap_or(image).rsplit('/').next().unwrap_or(image);
    let bare = last.split(':').next().unwrap_or(last);
    // One without a name is called by a long number.
    let id = bare.len() == 64 && bare.bytes().all(|b| b.is_ascii_hexdigit());
    let base = if id || !named(bare) { "container" } else { bare };
    free(base, |n| taken.names.iter().any(|t| t == n) || taken.volumes.iter().any(|v| v.starts_with(&format!("{n}-"))))
}

/// The lines for the ports and the volumes that the image speaks of. Ports answer only on that computer:
/// opening one to the network is for the person to say.
pub fn begin_with(wants: &Wants, name: &str, taken: &Taken) -> (String, String) {
    let mut used: Vec<u16> = taken.ports.iter().map(|p| p.0).collect();
    let mut ports = Vec::new();
    for (inside, udp) in &wants.ports {
        // Those under 1024 are kept for the system.
        let first = if *inside < 1024 { 8000 + inside } else { *inside };
        let host = (first..=u16::MAX).find(|p| !used.contains(p)).unwrap_or(first);
        used.push(host);
        ports.push(format!("127.0.0.1:{host}:{inside}{}", if *udp { "/udp" } else { "" }));
    }
    let one = wants.places.len() == 1;
    let volume = |to: &String| {
        let last = to.rsplit('/').find(|p| named(p)).unwrap_or("data");
        format!("{name}-{}:{to}", if one { "data" } else { last })
    };
    (ports.join("\n"), wants.places.iter().map(volume).collect::<Vec<_>>().join("\n"))
}

// ---- Podman ----------------------------------------------------------------------------------------

fn wants_in(said: &[u8]) -> io::Result<Wants> {
    let v: Value = serde_json::from_slice(said)?;
    let keys = |k: &str| -> Vec<String> {
        v["Config"][k].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default()
    };
    let port = |p: String| {
        let (n, kind) = p.split_once('/').unwrap_or((&p, "tcp"));
        Some((n.parse().ok()?, kind == "udp"))
    };
    let (mut ports, mut places): (Vec<(u16, bool)>, _) =
        (keys("ExposedPorts").into_iter().filter_map(port).collect(), keys("Volumes"));
    ports.sort_unstable();
    places.sort();
    Ok(Wants { ports, places })
}

pub fn wants(socket: &Path, image: &str) -> io::Result<Wants> {
    wants_in(&http::get(socket, &format!("{API}/images/{}/json", http::part(image)))?)
}

fn spec(p: &Plan) -> Value {
    let ports: Vec<Value> = p
        .ports
        .iter()
        .map(|x| {
            let kind = if x.udp { "udp" } else { "tcp" };
            json!({"host_ip": x.at, "host_port": x.host, "container_port": x.inside, "protocol": kind})
        })
        .collect();
    let (folders, volumes): (Vec<&Place>, Vec<&Place>) = p.places.iter().partition(|x| x.folder());
    let folders: Vec<Value> = folders
        .iter()
        .map(|x| {
            let how: Vec<&str> = ["rbind"].into_iter().chain(x.how.iter().map(String::as_str)).collect();
            json!({"Type": "bind", "Source": in_machine(&x.from), "Destination": x.to, "Options": how})
        })
        .collect();
    let volumes: Vec<Value> = volumes.iter().map(|x| json!({"Name": x.from, "Dest": x.to, "Options": x.how})).collect();
    // The last of two with one name counts, as it does for `podman run`.
    let vars: BTreeMap<&str, &str> = p.vars.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
    let mut out = json!({
        "image": p.image, "name": p.name, "env": vars, "portmappings": ports, "mounts": folders, "volumes": volumes,
    });
    if !p.command.is_empty() {
        out["command"] = json!(p.command);
    }
    out
}

/// Makes the container and starts it. One that does not start is taken away again, so that its name is free
/// for the next try. Its id.
pub fn run(socket: &Path, plan: &Plan) -> io::Result<String> {
    let made =
        http::give(socket, &format!("{API}/containers/create"), &spec(plan).to_string(), Duration::from_secs(60))?;
    let made: Value = serde_json::from_slice(&made)?;
    let id = made["Id"].as_str().ok_or_else(|| io::Error::other("Podman did not say what it made"))?.to_owned();
    let at = format!("{API}/containers/{}", http::part(&id));
    match http::tell(socket, "POST", &format!("{at}/start"), Duration::from_secs(120)) {
        Ok(_) => Ok(id),
        Err(e) => {
            // Without `v`: its volumes stay, whoever else they belong to.
            let _ = http::tell(socket, "DELETE", &format!("{at}?force=true"), Duration::from_secs(30));
            Err(e)
        }
    }
}

/// Watches it for a moment: many a program finds at once that something is missing, and ends. Its error then.
pub fn ended(socket: &Path, id: &str) -> Option<i32> {
    for _ in 0..8 {
        thread::sleep(Duration::from_millis(250));
        let d = crate::act::details(socket, id).ok()?;
        if !d.running {
            return Some(d.exit);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_read_as_for_podman_run() {
        let p = |at: &str, host, inside, udp| Port { at: at.into(), host, inside, udp };
        assert_eq!(port("8080:80"), Ok(p("", 8080, 80, false)));
        assert_eq!(port("-p 127.0.0.1:53:5353/udp"), Ok(p("127.0.0.1", 53, 5353, true)));
        assert_eq!(port("[::1]:8080:80/tcp"), Ok(p("::1", 8080, 80, false)));
        assert_eq!(port("localhost:1:2").unwrap().at, "127.0.0.1");
        assert!(port("8080:80").unwrap().open() && port("0.0.0.0:1:2").unwrap().open());
        assert!(!port("localhost:1:2").unwrap().open() && !port("[::1]:1:2").unwrap().open());
        for wrong in ["80", "a:80", "0:80", "70000:80", "8080:80/sctp", "home:8080:80", "8000-8010:80", ":80"] {
            assert!(port(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn folders_and_volumes_are_told_apart() {
        let p = place("~/src/shop:/app:ro,z", "/home/you").unwrap();
        assert_eq!((p.from.as_str(), p.to.as_str(), p.folder()), ("/home/you/src/shop", "/app", true));
        assert_eq!(p.how, ["ro", "z"]);
        let p = place(r"C:\Users\you\shop:/app:ro", "").unwrap();
        assert_eq!((p.from.as_str(), p.to.as_str(), p.how.len(), p.folder()), ("C:/Users/you/shop", "/app", 1, true));
        let p = place("v:/data:ro", "").unwrap();
        assert_eq!((p.from.as_str(), p.to.as_str(), p.folder()), ("v", "/data", false));
        assert!(!place("shop-data:/data", "").unwrap().folder());
        for wrong in ["/data", "data", "x:data", "./here:/x", "a/b:/x", "a b:/x", "~you:/x", ":/x"] {
            assert!(place(wrong, "/home/you").is_err(), "{wrong}");
        }
    }

    #[test]
    fn variables_may_be_pasted_from_an_env_file() {
        let text = "# a remark\nA=1\n\nexport B=\"two words\"\nC='x=y'\n D = 4\nE=\nF=it's\n";
        let all: Vec<_> = lines(text).map(|(_, l)| var(l).unwrap()).collect();
        let want = [("A", "1"), ("B", "two words"), ("C", "x=y"), ("D", "4"), ("E", ""), ("F", "it's")];
        assert_eq!(all, want.map(|(a, b)| (a.to_owned(), b.to_owned())));
        assert!(var("A").is_err() && var("=1").is_err() && var("A B=1").is_err());
        assert_eq!(lines(text).map(|l| l.0).collect::<Vec<_>>(), [1, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn a_command_is_cut_into_words() {
        let w = |t: &str| words(t).unwrap();
        assert_eq!(w(r#"sh -c "echo \"a b\"; x" '' it\ is"#), ["sh", "-c", "echo \"a b\"; x", "", "it is"]);
        assert_eq!(w(r#"a'b "c'd"#), ["ab \"cd"]);
        assert!(w("  ").is_empty() && words("a 'b").is_err());
    }

    #[test]
    fn it_begins_with_what_the_image_says_and_what_is_free() {
        let said =
            br#"{"Config":{"ExposedPorts":{"80/tcp":{},"5353/udp":{}},"Volumes":{"/data/db":{},"/data/configdb":{}}}}"#;
        let wants = wants_in(said).unwrap();
        assert_eq!(wants.ports, [(80, false), (5353, true)]);
        assert_eq!(wants_in(br#"{"Config":{"ExposedPorts":null}}"#).unwrap(), Wants::default());
        let taken = Taken {
            names: vec!["mongo".into()],
            ports: vec![(8080, "web".into())],
            volumes: vec!["mongo-2-data".into()],
        };
        let name = name_for("docker.io/library/mongo:9.0", &taken);
        assert_eq!(name, "mongo-3", "neither the name nor the volumes of another");
        let (ports, places) = begin_with(&wants, &name, &taken);
        assert_eq!(ports, "127.0.0.1:8081:80\n127.0.0.1:5353:5353/udp");
        assert_eq!(places, "mongo-3-configdb:/data/configdb\nmongo-3-db:/data/db");
        assert_eq!(name_for(&"ab".repeat(32), &Taken::default()), "container");
        // What it begins with has to be right by its own measure.
        assert!(ports.lines().all(|l| port(l).is_ok_and(|p| !p.open())));
        assert!(places.lines().all(|l| place(l, "").is_ok()));
    }

    #[test]
    fn podman_is_told_all_of_it() {
        let plan = Plan {
            image: "x:1".into(),
            name: "x".into(),
            ports: vec![port("127.0.0.1:8080:80").unwrap()],
            places: vec![place("/src:/app:ro", "").unwrap(), place("data:/data", "").unwrap()],
            vars: vec![("A".into(), "1".into()), ("A".into(), "2".into())],
            command: Vec::new(),
        };
        let s = spec(&plan);
        assert_eq!(s["env"], json!({"A": "2"}));
        assert_eq!(s["mounts"][0]["Options"], json!(["rbind", "ro"]));
        assert_eq!(s["volumes"], json!([{"Name": "data", "Dest": "/data", "Options": []}]));
        assert_eq!(s["portmappings"][0]["host_port"], 8080);
        assert!(s.get("command").is_none(), "the image has its own");
    }

    /// `tools/test-podman.sh cargo test real -- --ignored --skip real_computer`
    #[test]
    #[ignore = "needs the Podman of tools/test-podman.sh"]
    fn real_containers_are_made_and_run() {
        let socket = std::env::var("BERTH_TEST_SOCKET").expect("tools/test-podman.sh");
        let socket = Path::new(&socket);
        let list = crate::podman::fetch(socket, "/images/json", crate::podman::images).unwrap();
        let image = list.iter().flat_map(|i| &i.names).next().unwrap().clone();
        assert_eq!(wants(socket, &image).unwrap(), Wants::default());
        let port_free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let plan = |name: &str, command: &str| Plan {
            image: image.clone(),
            name: name.into(),
            ports: vec![port(&format!("127.0.0.1:{port_free}:80")).unwrap()],
            places: vec![place("real-run-data:/data", "").unwrap()],
            vars: vec![var("GREETING='good morning'").unwrap()],
            command: words(command).unwrap(),
        };
        let id = run(socket, &plan("real-run", "sh -c 'echo \"$GREETING\" > /data/x; sleep 100'")).unwrap();
        assert_eq!(ended(socket, &id), None);
        let d = crate::act::details(socket, &id).unwrap();
        assert!(d.env.contains(&("GREETING".into(), "good morning".into())));
        assert_eq!(d.mounts[0].volume.as_deref(), Some("real-run-data"));

        let why = |p: &Plan| crate::act::plainly(&run(socket, p).unwrap_err().to_string());
        assert_eq!(why(&plan("real-run", "true")), "another container has that name");
        assert_eq!(why(&plan("real-two", "sleep 9")), format!("port {port_free} is taken by another program"));
        let mut p = plan("real-two", "nosuch --x");
        p.ports.clear();
        assert_eq!(why(&p), "nosuch is no program in the image");
        p.places = vec![place("/no/such/folder:/x", "").unwrap()];
        assert_eq!(why(&p), "there is no folder /no/such/folder");
        p.places.clear();
        p.command = words("sh -c 'exit 7'").unwrap();
        // None of the tries that failed left anything with its name.
        let id = run(socket, &p).unwrap();
        assert_eq!(ended(socket, &id), Some(7));
        for name in ["real-run", "real-two"] {
            http::tell(
                socket,
                "DELETE",
                &format!("{API}/containers/{name}?force=true&v=true"),
                Duration::from_secs(30),
            )
            .unwrap();
        }
    }
}
