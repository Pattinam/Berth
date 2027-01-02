//! Quadlet: containers that belong to systemd, by files such as `web.container`.
//!
//! systemd takes such a container away when it stops, and brings back at once what someone else has
//! stopped. So these are started and stopped by systemd, and what does not run is known by its file.
//!
//! All of it is asked in a shell, here or through SSH: systemd listens on no socket for others. The
//! scripts have no two backslashes together and no `\'`: a login shell may be fish, which reads them
//! differently even within quotes.

use std::{
    collections::{HashMap, HashSet},
    io::{self, Write as _},
    process::{Command, Stdio},
};

use crate::{
    away::quote,
    podman::{Container, Health, Said, State},
};

/// What a file makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Container,
    Pod,
    Volume,
    Network,
    Image,
    Build,
    Kube,
}

impl Kind {
    fn of(file: &str) -> Option<Kind> {
        Some(match file.rsplit_once('.')?.1 {
            "container" => Kind::Container,
            "pod" => Kind::Pod,
            "volume" => Kind::Volume,
            "network" => Kind::Network,
            "image" => Kind::Image,
            "build" => Kind::Build,
            "kube" => Kind::Kube,
            _ => return None,
        })
    }

    /// What Quadlet puts after the name of the file, for the name of the service.
    fn tail(self) -> &'static str {
        match self {
            Kind::Container | Kind::Kube => "",
            Kind::Pod => "-pod",
            Kind::Volume => "-volume",
            Kind::Network => "-network",
            Kind::Image => "-image",
            Kind::Build => "-build",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Now {
    Up,
    /// On its way up or down.
    Moving,
    #[default]
    Down,
    Failed,
}

/// One file, and what systemd says of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    pub path: String,
    /// `web.container`
    pub file: String,
    pub kind: Kind,
    /// `web.service`
    pub service: String,
    pub text: String,
    /// The folder of units that it is in, whose files Quadlet reads together.
    pub root: String,
    /// It is the user's own; the others only an administrator can change.
    pub own: bool,
    /// A number that is another when the file is.
    pub mark: String,
    /// Seconds since 1970.
    pub changed: i64,
    /// So many more files change it: `web.container.d/*.conf`.
    pub more: usize,
    pub now: Now,
    /// Its last end was with this error.
    pub exit: i32,
    pub ended: i64,
    /// systemd knows it.
    pub known: bool,
    /// systemd has read an older one of this file.
    pub old: bool,
}

// ---- what is written in it -----------------------------------------------------------------------

/// The values of a key, in their order. A line that ends with a backslash goes on in the next.
fn values(text: &str, part: &str, name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut within = false;
    let mut long: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with(['#', ';']) {
            continue;
        }
        let whole = match long.take() {
            Some(l) => format!("{l} {line}"),
            None => line.to_owned(),
        };
        if let Some(start) = whole.strip_suffix('\\') {
            long = Some(start.trim_end().to_owned());
            continue;
        }
        if let Some(title) = whole.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            within = title == part;
        } else if within
            && let Some((key, value)) = whole.split_once('=')
            && key.trim_end() == name
        {
            // An empty one takes back those before it.
            match value.trim() {
                "" => out.clear(),
                v => out.push(v.to_owned()),
            }
        }
    }
    out
}

impl Unit {
    fn stem(&self) -> &str {
        self.file.rsplit_once('.').map_or(&self.file, |(s, _)| s)
    }

    fn last(&self, part: &str, name: &str) -> Option<String> {
        let v = values(&self.text, part, name).pop()?;
        // The two that people use in names.
        Some(v.replace("%p", self.stem()).replace("%N", self.stem()))
    }

    /// What Podman calls the thing that it makes.
    pub fn makes(&self) -> String {
        let (part, name) = match self.kind {
            Kind::Container => ("Container", "ContainerName"),
            Kind::Pod => ("Pod", "PodName"),
            Kind::Volume => ("Volume", "VolumeName"),
            Kind::Network => ("Network", "NetworkName"),
            Kind::Image => ("Image", "Image"),
            Kind::Build => ("Build", "ImageTag"),
            Kind::Kube => ("Kube", "Yaml"),
        };
        self.last(part, name).unwrap_or_else(|| format!("systemd-{}", self.stem()))
    }

    pub fn image(&self) -> String {
        self.last("Container", "Image").unwrap_or_default()
    }

    /// systemd starts it by itself.
    pub fn by_itself(&self) -> bool {
        ["WantedBy", "RequiredBy", "UpheldBy"].iter().any(|k| !values(&self.text, "Install", k).is_empty())
    }

    /// One file for many: `web@.container`.
    fn pattern(&self) -> bool {
        self.stem().ends_with('@')
    }

    /// The other files that it names.
    pub fn names<'a>(&self, all: &'a [Unit]) -> Vec<&'a Unit> {
        let words: HashSet<&str> = self
            .text
            .lines()
            .filter(|l| !l.trim_start().starts_with(['#', ';']))
            .flat_map(|l| l.split([' ', '=', ':', ',', '\t']))
            .collect();
        all.iter().filter(|u| u.path != self.path && words.contains(u.file.as_str())).collect()
    }
}

/// What Podman calls something that a unit names: by the unit that makes it, or by itself.
fn called(word: &str, all: &[Unit]) -> Option<String> {
    let word = word.split(':').next().unwrap_or(word);
    if word.is_empty() || word.starts_with(['/', '.', '%', '~']) {
        return None;
    }
    match Kind::of(word) {
        Some(Kind::Container) => None,
        Some(kind @ (Kind::Volume | Kind::Network | Kind::Pod)) => {
            let made = all.iter().find(|u| u.file == word).map(Unit::makes);
            let stem = &word[..word.rfind('.').unwrap_or(word.len())];
            debug_assert!(!stem.is_empty() || kind != Kind::Pod);
            Some(made.unwrap_or_else(|| format!("systemd-{stem}")))
        }
        _ => Some(word.to_owned()),
    }
}

/// The volumes of a unit's container, by their names.
pub fn volumes(u: &Unit, all: &[Unit]) -> Vec<String> {
    values(&u.text, "Container", "Volume").iter().filter(|v| v.contains(':')).filter_map(|v| called(v, all)).collect()
}

// ---- beside what Podman lists --------------------------------------------------------------------

/// The id of a container that is not there, for its unit does not run.
pub fn id_of(service: &str) -> String {
    format!("unit:{service}")
}

/// The unit of such an id.
pub fn unit_in(id: &str) -> Option<&str> {
    id.strip_prefix("unit:")
}

/// The containers that units would make, and that are not there: stopped ones, as anyone would say.
pub fn missing(all: &[Unit], there: &[Container]) -> Vec<Container> {
    let out = all.iter().filter(|u| u.kind == Kind::Container && !u.pattern());
    out.filter(|u| {
        let name = u.makes();
        !there.iter().any(|c| c.unit.as_ref() == Some(&u.service) || c.name == name)
    })
    .map(|u| Container {
        id: id_of(&u.service),
        name: u.makes(),
        image: u.image(),
        image_id: String::new(),
        state: if u.now == Now::Moving { State::Moving } else { State::Stopped },
        health: Health::None,
        started: 0,
        ended: u.ended,
        exit: if u.now == Now::Failed { u.exit.max(1) } else { 0 },
        ports: Vec::new(),
        networks: values(&u.text, "Container", "Network").iter().filter_map(|n| called(n, all)).collect(),
        pod: u.last("Container", "Pod").and_then(|p| called(&p, all)).unwrap_or_default(),
        project: None,
        folder: None,
        service: None,
        files: Vec::new(),
        unit: Some(u.service.clone()),
    })
    .collect()
}

// ---- asking --------------------------------------------------------------------------------------

const FILES: &str = "-name '*.container' -o -name '*.pod' -o -name '*.volume' -o -name '*.network' -o -name \
                     '*.image' -o -name '*.build' -o -name '*.kube'";

/// Each file: a line with whose it is, when it changed, its size, its mark, how many more files change it,
/// its folder's length and its path; then what is in it. At the end what systemd says of all that were made.
const READ: &str = r#"
own=${XDG_CONFIG_HOME:-$HOME/.config}/containers/systemd
me=$(id -u)
for root in "$own" "$XDG_RUNTIME_DIR/containers/systemd" /etc/containers/systemd/users /usr/share/containers/systemd/users; do
    [ -d "$root" ] || continue
    if [ "$root" = "$own" ]; then who=own; else who=other; fi
    find -L "$root" -type f @FILES@ 2>/dev/null | sort | while IFS= read -r f; do
        case $f in /etc/containers/systemd/users/$me/*) ;; /etc/containers/systemd/users/*/*) continue ;; esac
        [ -r "$f" ] || continue
        size=$(wc -c < "$f"); [ "$size" -le 200000 ] || continue
        more=$(ls "$f.d" 2>/dev/null | grep -c '[.]conf$')
        mark=$(cksum < "$f" | tr ' ' -)
        echo "@@file $who $(stat -L -c %Y "$f") $((size)) $mark $more ${#root} $f"
        cat "$f"
        echo
    done
done
echo "@@units"
names=$(systemctl --user list-unit-files --type=service --state=generated --no-legend --plain | awk '$1 !~ /@[.]service$/ {print $1}')
[ -z "$names" ] || systemctl --user show --timestamp=unix -p Id,SourcePath,ActiveState,ExecMainStatus,InactiveEnterTimestamp,InactiveExitTimestamp,ActiveEnterTimestamp,NeedDaemonReload -- $names
"#;

/// A shell with a script, on a computer; empty: this one.
pub fn shell(computer: &str, script: &str, args: &[&str]) -> Command {
    let script = format!(": \"${{XDG_RUNTIME_DIR:=/run/user/$(id -u)}}\"; export XDG_RUNTIME_DIR LC_ALL=C\n{script}");
    debug_assert!(!script.contains(r"\\") && !script.contains(r"\'"));
    let mut words = vec!["sh".to_owned(), "-c".into(), script, "berth".into()];
    words.extend(args.iter().map(|a| (*a).to_owned()));
    if computer.is_empty() {
        let mut c = crate::away::program(&words[0]);
        c.args(&words[1..]);
        c
    } else {
        let mut c = crate::machine::ssh();
        c.args(["--", computer]).arg(words.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" "));
        c
    }
}

/// Asks a computer; empty: this one. What it said, or why not.
pub fn ask(computer: &str, script: &str, args: &[&str], give: &str) -> io::Result<(i32, Vec<u8>, String)> {
    let mut c = shell(computer, script, args);
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    if let Some(mut to) = child.stdin.take() {
        // One that does not want it all has its reasons, and tells them.
        let _ = to.write_all(give.as_bytes());
    }
    let out = child.wait_with_output()?;
    let code = out.status.code().unwrap_or(-1);
    if !computer.is_empty() && code == 255 {
        return Err(io::Error::other(format!("{computer} cannot be reached")));
    }
    Ok((code, out.stdout, String::from_utf8_lossy(&out.stderr).into_owned()))
}

/// All units of a computer.
pub fn read(computer: &str) -> io::Result<Vec<Unit>> {
    // Only Linux has a systemd to run them.
    if cfg!(not(target_os = "linux")) && computer.is_empty() {
        return Ok(Vec::new());
    }
    // A shell must see the brackets around the names, and `find` as words of their own.
    let script = READ.replace("@FILES@", &format!("'(' {FILES} ')'"));
    let (_, said, why) = ask(computer, &script, &[], "")?;
    parse(&said).ok_or_else(|| io::Error::other(first(&why).unwrap_or("its units could not be read").to_owned()))
}

fn first(said: &str) -> Option<&str> {
    said.lines().map(str::trim).find(|l| !l.is_empty())
}

fn parse(said: &[u8]) -> Option<Vec<Unit>> {
    let mut out: Vec<Unit> = Vec::new();
    let mut rest = said;
    while let Some(r) = rest.strip_prefix(b"@@file ") {
        let (head, body) = r.split_at(r.iter().position(|b| *b == b'\n')?);
        let (head, body) = (std::str::from_utf8(head).ok()?, &body[1..]);
        let h: Vec<&str> = head.splitn(7, ' ').collect();
        let [who, changed, size, mark, more, root, path] = h.as_slice() else { return None };
        let size: usize = size.parse().ok()?;
        let text = body.get(..size)?;
        rest = body[size..].strip_prefix(b"\n")?;
        // One that is no proper text is shown, but berth would spoil it by writing it.
        let whole = std::str::from_utf8(text).is_ok();
        let text = String::from_utf8_lossy(text).into_owned();
        let file = path.rsplit('/').next().unwrap_or(path).to_owned();
        let Some(kind) = Kind::of(&file) else { continue };
        let mut u = Unit {
            root: path.get(..root.parse().ok()?)?.to_owned(),
            path: (*path).to_owned(),
            file,
            kind,
            service: String::new(),
            text,
            own: *who == "own" && whole,
            mark: (*mark).to_owned(),
            changed: changed.parse().unwrap_or(0),
            more: more.trim().parse().unwrap_or(0),
            now: Now::Down,
            exit: 0,
            ended: 0,
            known: false,
            old: false,
        };
        let part = match kind {
            Kind::Container => "Container",
            Kind::Pod => "Pod",
            Kind::Volume => "Volume",
            Kind::Network => "Network",
            Kind::Image => "Image",
            Kind::Build => "Build",
            Kind::Kube => "Kube",
        };
        u.service = match u.last(part, "ServiceName") {
            Some(n) => format!("{}.service", n.trim_end_matches(".service")),
            None => format!("{}{}.service", u.stem(), kind.tail()),
        };
        // Of two with one name the first is the one that counts.
        if !out.iter().any(|o| o.file == u.file) {
            out.push(u);
        }
    }
    let units = String::from_utf8_lossy(rest.strip_prefix(b"@@units\n")?);
    for part in units.split("\n\n") {
        let of: HashMap<&str, &str> = part.lines().filter_map(|l| l.split_once('=')).collect();
        let get = |k: &str| of.get(k).copied().unwrap_or("");
        let Some(u) = out.iter_mut().find(|u| u.service == get("Id") || u.path == get("SourcePath")) else { continue };
        u.known = true;
        u.now = match get("ActiveState") {
            "active" => Now::Up,
            "activating" | "deactivating" | "reloading" => Now::Moving,
            "failed" => Now::Failed,
            _ => Now::Down,
        };
        u.exit = get("ExecMainStatus").parse().unwrap_or(0);
        let at = |k: &str| get(k).trim_start_matches('@').parse::<i64>().unwrap_or(0);
        u.ended = at("InactiveEnterTimestamp");
        // It ran, and its program ended well: only what Podman did after it failed, as with its network.
        let ran = at("ActiveEnterTimestamp") > 0 && at("ActiveEnterTimestamp") >= at("InactiveExitTimestamp");
        if u.now == Now::Failed && u.exit == 0 {
            (u.now, u.exit) = if ran { (Now::Down, 0) } else { (Now::Failed, 1) };
        }
        u.old = get("NeedDaemonReload") == "yes";
    }
    Some(out)
}

/// `start`, `stop` or `restart` for all of them at once: systemd knows in which order.
/// Which of them did not do it, and why.
pub fn tell(computer: &str, word: &str, units: &[String]) -> io::Result<Vec<(String, String)>> {
    let script = r#"
word=$1; shift
said=$(systemctl --user "$word" -- "$@" 2>&1) && exit 0
echo "$said"
for u in "$@"; do
    now=$(systemctl --user is-active -- "$u")
    if [ "$word" = stop ]; then case $now in active|activating|deactivating) ;; *) continue ;; esac
    else [ "$now" = active ] && continue; fi
    echo "@@ $u"
    journalctl --user -u "$u" -n 12 -o cat --no-pager 2>/dev/null
done
exit 1
"#;
    let mut args = vec![word];
    args.extend(units.iter().map(String::as_str));
    let (code, said, why) = ask(computer, script, &args, "")?;
    if code == 0 {
        return Ok(Vec::new());
    }
    let said = String::from_utf8_lossy(&said);
    let mut parts = said.split("@@ ");
    let general = parts.next().and_then(first).or(first(&why)).unwrap_or("systemd did not say why").to_owned();
    let failed: Vec<(String, String)> = parts
        .map(|p| {
            let (unit, log) = p.split_once('\n').unwrap_or((p, ""));
            (unit.trim().to_owned(), reason(log).unwrap_or_else(|| general.clone()))
        })
        .collect();
    // It said no, and yet all is as it should be: then nobody is to blame by name.
    if failed.is_empty() { Err(io::Error::other(general)) } else { Ok(failed) }
}

/// What the program itself said last before systemd gave it up.
fn reason(log: &str) -> Option<String> {
    let own = |l: &&str| !l.is_empty() && !l.contains(".service: ") && !l.starts_with("Failed to start");
    let l = log.lines().rev().map(str::trim).filter(own).find(|l| l.starts_with("Error"))?;
    Some(l.trim_start_matches("Error:").trim().to_owned())
}

/// The last lines about a unit in the journal: what it wrote, and what systemd says of it.
pub fn journal(computer: &str, service: &str, last: u32) -> io::Result<Vec<Said>> {
    let script = r#"journalctl --user -u "$1" -n "$2" -o json --output-fields=MESSAGE --no-pager"#;
    let (_, said, _) = ask(computer, script, &[service, &last.to_string()], "")?;
    Ok(String::from_utf8_lossy(&said).lines().filter_map(journal_line).filter(|s| !by_podman(&s.text)).collect())
}

/// What Podman tells of its own work, for nobody to read: `2026-12-28 21:10:47 +0000 UTC m=+0.1 container
/// died …`, and the long number of what it made.
fn by_podman(text: &str) -> bool {
    let event = text.starts_with(|c: char| c.is_ascii_digit()) && text.contains(" m=+");
    event || text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn journal_line(line: &str) -> Option<Said> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let at: i64 = v["__REALTIME_TIMESTAMP"].as_str()?.parse().ok()?;
    let text = match &v["MESSAGE"] {
        serde_json::Value::String(s) => s.clone(),
        // One with letters that are none comes as its bytes.
        serde_json::Value::Array(a) => {
            let bytes: Vec<u8> = a.iter().filter_map(|b| b.as_u64()).map(|b| b as u8).collect();
            String::from_utf8_lossy(&bytes).into_owned()
        }
        _ => return None,
    };
    Some(Said { at: at / 1000, text })
}

// ---- writing -------------------------------------------------------------------------------------

/// Quadlet reads a copy of the folder with the new file in it before anything is changed: one file it can
/// not read, and systemd has none of the units any more.
const SAVE: &str = r#"
f=$(readlink -f -- "$1") || exit 3
root=$2; mark=$3; rel=${1#"$2"/}
[ "$(cksum < "$f" | tr ' ' -)" = "$mark" ] || exit 4
q=
for p in /usr/libexec/podman/quadlet /usr/lib/podman/quadlet /usr/local/libexec/podman/quadlet /usr/lib/systemd/user-generators/podman-user-generator; do
    [ -z "$q" ] && [ -x "$p" ] && q=$p
done
[ -n "$q" ] || exit 5
t=$(mktemp -d) || exit 6
trap 'rm -rf "$t"' EXIT
mkdir "$t/units"
(cd "$root" && find -L . -type f @FILES@) | while IFS= read -r x; do
    mkdir -p "$t/units/${x%/*}" && cat "$root/$x" > "$t/units/$x"
done
check() {
    QUADLET_UNIT_DIRS=$t/units "$q" -user -dryrun 2>&1 >/dev/null | sed -e "s|$t/units/||g" -e 's/^[^ ]*quadlet[^ ]*: //' | grep -v '^Loading source unit'
}
check > "$t/before"
cat > "$t/units/$rel" || exit 6
check > "$t/after"
grep -vxF -f "$t/before" "$t/after" > "$t/new"
if grep -qv '^Warning:' "$t/new"; then grep -v '^Warning:' "$t/new"; exit 7; fi
cp -p -- "$f" "$f.berth-new" && cat "$t/units/$rel" > "$f.berth-new" && mv -f -- "$f.berth-new" "$f" || { rm -f -- "$f.berth-new"; exit 8; }
systemctl --user daemon-reload || exit 9
cat "$t/new"
"#;

/// Writes a unit's file anew and has systemd read it. What Quadlet warns of, or why it was not done: then
/// the file is as it was.
pub fn save(computer: &str, u: &Unit, text: &str) -> io::Result<Option<String>> {
    let script = SAVE.replace("@FILES@", &format!("'(' {FILES} -o -name '*.conf' ')'"));
    let (code, said, why) = ask(computer, &script, &[&u.path, &u.root, &u.mark], text)?;
    let (said, why) = (String::from_utf8_lossy(&said), first(&why).unwrap_or("it did not say why"));
    let no = |t: String| Err(io::Error::other(t));
    match code {
        0 => Ok(first(&said).map(|l| plainly(l, &u.file))),
        3 => no("The file is not there any more".into()),
        4 => no("Someone else has changed the file since Berth read it. Close this and open it again".into()),
        5 => no("Quadlet is not on that computer, so the file could not be checked".into()),
        7 => no(first(&said).map_or("Quadlet cannot read it".into(), |l| plainly(l, &u.file))),
        8 => no(format!("The file could not be written: {why}")),
        9 => no(format!("The file is written, but systemd could not read its units anew: {why}")),
        _ => no(format!("The file could not be checked: {why}")),
    }
}

/// Quadlet's words without its own names for things.
fn plainly(said: &str, file: &str) -> String {
    let mut s = said.trim_start_matches("Warning: ").to_owned();
    for start in ["converting ", "error loading "] {
        if let Some(r) = s.strip_prefix(start) {
            // Another file may be the one that suffers: then its name stays.
            s = r.strip_prefix(&format!("{file:?}")).unwrap_or(r).trim_start_matches([':', ',', ' ']).to_owned();
        }
    }
    s = s.replace(&format!(" in {file}"), "").replace("file contains line ", "line ");
    s = s.replace(" which is not a key-value pair, group, or comment", " is no key with a value, and no title");
    s = s.split(". This is not ideal").next().unwrap_or(&s).to_owned();
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn said() -> String {
        let file = |head: &str, path: &str, text: &str| {
            format!("@@file {head} {} 1-2 0 {} {path}\n{text}\n", text.len(), "/home/you/units".len())
        };
        [
            file(
                "own 1700000000",
                "/home/you/units/shop/web.container",
                "[Container]\nImage=localhost/web:1\nContainerName=shop-%N\nNetwork=shop.network:ip=10.0.0.2\n# \
                 Volume=no.volume:/x\nVolume=shop-data.volume:/data\nVolume=/etc/x:/x\nVolume=cache:/cache\n\
                 Environment=A=1 \\\n  B=ē\n[Install]\nWantedBy=default.target\n",
            ),
            file("own 5", "/home/you/units/shop/shop.network", "[Network]\n"),
            file("own 5", "/home/you/units/shop/shop-data.volume", "[Volume]\nVolumeName=data\n"),
            file("own 5", "/home/you/units/lamp.container", "[Container]\nImage=x\nServiceName=light\n"),
            file("other 5", "/home/you/units/many@.container", "[Container]\nImage=x\n"),
            "@@units\nId=web.service\nSourcePath=/home/you/units/shop/web.container\nActiveState=active\n\
             ExecMainStatus=0\nInactiveEnterTimestamp=\nNeedDaemonReload=yes\n\nId=light.service\nSourcePath=x\n\
             ActiveState=failed\nExecMainStatus=125\nInactiveEnterTimestamp=@1700000100\nNeedDaemonReload=no\n\n\
             Id=else.service\nSourcePath=y\nActiveState=active\n"
                .into(),
        ]
        .concat()
    }

    #[test]
    fn units_are_read_with_what_systemd_says() {
        let all = parse(said().as_bytes()).unwrap();
        assert_eq!(all.len(), 5);
        let web = &all[0];
        assert_eq!((web.service.as_str(), web.makes().as_str(), web.now), ("web.service", "shop-web", Now::Up));
        assert!(web.own && web.old && web.known && web.by_itself());
        assert_eq!(web.root, "/home/you/units");
        assert_eq!(volumes(web, &all), ["data", "cache"], "not a folder, and not what is only a remark");
        assert_eq!(values(&web.text, "Container", "Environment"), ["A=1 B=ē"]);
        assert_eq!(
            web.names(&all).iter().map(|u| u.file.as_str()).collect::<Vec<_>>(),
            ["shop.network", "shop-data.volume"]
        );
        assert_eq!((all[1].service.as_str(), all[1].makes().as_str()), ("shop-network.service", "systemd-shop"));
        assert_eq!((all[3].service.as_str(), all[3].now, all[3].exit), ("light.service", Now::Failed, 125));
        assert!(!all[4].own);
        assert!(parse(b"sh: not found").is_none());
        assert!(parse(b"@@units\n").unwrap().is_empty());
    }

    #[test]
    fn what_does_not_run_is_there_as_stopped() {
        let all = parse(said().as_bytes()).unwrap();
        let gone = missing(&all, &[]);
        // One file for many stands for none of them.
        assert_eq!(gone.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["shop-web", "systemd-lamp"]);
        assert_eq!((gone[0].networks.clone(), gone[0].state), (vec!["systemd-shop".to_owned()], State::Stopped));
        assert_eq!((gone[1].exit, gone[1].ended), (125, 1_700_000_100));
        assert_eq!(unit_in(&gone[1].id), Some("light.service"));
        let there = Container { id: "1".into(), unit: Some("web.service".into()), ..gone[0].clone() };
        assert_eq!(missing(&all, &[there]).len(), 1);
    }

    /// What goes through SSH is read by the login shell first, whichever that is.
    #[cfg(unix)]
    #[test]
    fn scripts_reach_the_other_side_as_they_are() {
        for (shell, plain) in
            [("sh", None), ("bash", Some("--norc")), ("fish", Some("--no-config")), ("zsh", Some("-f"))]
        {
            for script in [READ, SAVE] {
                let mut c = Command::new(shell);
                c.args(plain).args(["-c", &format!("printf %s {}", quote(script))]);
                let Ok(out) = c.output() else { continue };
                assert_eq!(String::from_utf8_lossy(&out.stdout), script, "{shell}");
            }
        }
    }

    #[test]
    fn quadlets_words_are_put_plainly() {
        for (said, plain) in [
            (
                r#"converting "web.container": unsupported key 'Imgae' in group 'Container' in web.container"#,
                "Unsupported key 'Imgae' in group 'Container'",
            ),
            (r#"converting "web.container": no Image or Rootfs key specified"#, "No Image or Rootfs key specified"),
            (
                r#"converting "db.container": requested Quadlet unit a.network was not found"#,
                r#""db.container": requested Quadlet unit a.network was not found"#,
            ),
            (
                r#"error loading "web.container", file contains line 1: “[Container” which is not a key-value pair, group, or comment"#,
                "Line 1: “[Container” is no key with a value, and no title",
            ),
            (
                "Warning: web.container specifies the image \"x\" which not a fully qualified image name. This is not ideal for performance",
                "Web.container specifies the image \"x\" which not a fully qualified image name",
            ),
        ] {
            assert_eq!(plainly(said, "web.container"), plain);
        }
        assert!(
            by_podman("2026-12-28 21:10:47.46 +0000 UTC m=+0.119 container died d77e") && by_podman(&"a1".repeat(32))
        );
        assert!(!by_podman("2026-12-28 21:10:47 order 7") && !by_podman("web is ready"));
        let log = "web is ready\nError: no such image\nweb.service: Main process exited\nFailed to start web.service.";
        assert_eq!(reason(log).as_deref(), Some("no such image"));
        assert!(
            journal_line(r#"{"MESSAGE":[104,105],"__REALTIME_TIMESTAMP":"1798491483761739"}"#).unwrap()
                == Said { at: 1_798_491_483_761, text: "hi".into() }
        );
    }

    /// `tools/test-computer.sh cargo test real_computer -- --ignored`
    #[test]
    #[ignore = "needs the computer of tools/test-computer.sh"]
    fn real_computer_has_units_that_start_stop_and_change() {
        let computer = std::env::var("BERTH_TEST_COMPUTER").expect("tools/test-computer.sh");
        let one = |file: &str| read(&computer).unwrap().into_iter().find(|u| u.file == file).unwrap();
        let list = |all: &[&str]| all.iter().map(|u| (*u).to_owned()).collect::<Vec<_>>();
        let (web, db) = (one("web.container"), one("db.container"));
        assert_eq!((web.now, db.now, web.by_itself()), (Now::Up, Now::Up, true));

        // Stopped by systemd it stays so, though its file says that it starts again always.
        assert!(tell(&computer, "stop", &list(&["web.service", "db.service"])).unwrap().is_empty());
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!((one("web.container").now, one("db.container").now), (Now::Down, Now::Down));
        assert!(one("web.container").ended > 1_700_000_000);
        // web brings db with it.
        assert!(tell(&computer, "start", &list(&["web.service"])).unwrap().is_empty());
        assert_eq!(one("db.container").now, Now::Up);

        let failed = tell(&computer, "start", &list(&["web.service", "lamp.service"])).unwrap();
        assert_eq!(failed.len(), 1, "{failed:?}");
        assert!(failed[0].0 == "lamp.service" && failed[0].1.contains("no-such-lamp"), "{failed:?}");
        assert_eq!((one("lamp.container").now, one("lamp.container").exit), (Now::Failed, 125));
        assert!(journal(&computer, "lamp.service", 50).unwrap().iter().any(|s| s.text.contains("no-such-lamp")));

        // A mistake is found before anything is written.
        let why = |u: &Unit, text: &str| save(&computer, u, text).unwrap_err().to_string();
        assert!(why(&web, &web.text.replace("Image=", "Imgae=")).contains("Unsupported key 'Imgae'"));
        assert!(why(&web, &web.text.replace("[Container]", "[Container")).contains("no title"));
        assert!(why(&web, &web.text.replace("shop.network", "gone.network")).contains("gone.network was not found"));
        assert_eq!(one("web.container").text, web.text);
        // So is one that hurts another file.
        let net = one("shop.network");
        assert!(why(&net, "[Network]\nNope=1\n").contains("Nope"));

        let odd = r#"it's "50%" \ \\ ē $HOME `id` \'"#;
        let new = web.text.replace("COLOUR=green", &format!("COLOUR=blue\n# {odd}"));
        assert_eq!(save(&computer, &web, &new).unwrap(), None);
        let now = one("web.container");
        assert_eq!((now.text.as_str(), now.known, now.old), (new.as_str(), true, false));
        // The one who read it before must read it again.
        assert!(why(&web, &web.text).contains("Someone else"));
        assert!(tell(&computer, "restart", &list(&["web.service"])).unwrap().is_empty());
        assert!(save(&computer, &now, &now.text.replace("[Service]", "[Service]\n")).is_ok());
    }
}
