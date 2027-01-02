//! An image from a Containerfile: finding the files of a computer, and `podman build` with what it says.
//!
//! It does not go through Podman's socket like the rest: a build that is stopped there lets the command it was at
//! go on behind it. On another computer it runs there, by SSH, where the files are.

use std::{
    io::{self, Read as _},
    process::{Child, Stdio},
    sync::{Arc, Mutex},
    thread,
};

use crate::quadlet;

/// A file by which an image can be built.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Recipe {
    pub path: String,
}

impl Recipe {
    pub fn folder(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(f, _)| if f.is_empty() { "/" } else { f })
    }

    pub fn file(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// `web:latest` for `web.Containerfile` and `Dockerfile.web`, and otherwise after its folder.
    pub fn image(&self) -> String {
        let file = self.file();
        let own = file
            .strip_suffix(".Containerfile")
            .or(file.strip_suffix(".Dockerfile"))
            .or(file.strip_suffix(".containerfile"))
            .or(file.strip_suffix(".dockerfile"))
            .or(file.strip_prefix("Containerfile."))
            .or(file.strip_prefix("Dockerfile."));
        // A folder that is there for such files alone says nothing.
        let folders = self.folder().rsplit('/').filter(|f| !matches!(*f, "docker" | "containers" | "deploy" | "build"));
        let name = own.or(folders.into_iter().find(|f| !f.is_empty())).unwrap_or("image");
        let name: String =
            name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let name = name.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
        format!("{}:latest", if name.is_empty() { "image" } else { &name })
    }
}

/// Looks through the home and the folders of the projects, not where only programs put things.
const FIND: &str = r#"
# A Mac keeps the programs' own things there, and asks its user about each that looks into them.
skip=
[ "$(uname)" != Darwin ] || skip=$HOME/Library
one() {
    find "$@" '(' -name '.?*' -o -path "$skip" -o -name node_modules -o -name target -o -name vendor -o -name venv -o -name site-packages ')' -prune \
        -o -type f '(' -name Containerfile -o -name Dockerfile -o -name 'Containerfile.*' -o -name 'Dockerfile.*' \
        -o -name '*.Containerfile' -o -name '*.Dockerfile' -o -name '*.containerfile' -o -name '*.dockerfile' ')' -print 2>/dev/null
}
{
    one "$HOME" -maxdepth 6
    for d in "$@"; do [ ! -d "$d" ] || one "$d" -maxdepth 4; done
} | head -n 2000 | sort -u
"#;

/// The same where there is no `find`: what lies in a folder, and `deep` folders below it.
#[cfg(any(windows, test))]
fn look(folder: &std::path::Path, deep: usize, out: &mut Vec<String>) {
    const NOT: [&str; 6] = ["node_modules", "target", "vendor", "venv", "site-packages", "AppData"];
    let is = |n: &str| {
        let ends = |e: &str| n.strip_suffix(e).is_some_and(|n| !n.is_empty());
        matches!(n, "Containerfile" | "Dockerfile")
            || ["Containerfile.", "Dockerfile."].iter().any(|b| n.starts_with(b))
            || [".Containerfile", ".Dockerfile", ".containerfile", ".dockerfile"].into_iter().any(ends)
    };
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // A link is followed by nobody: it may lead back up.
        let Ok(kind) = e.file_type() else { continue };
        if out.len() >= 2000 || name.starts_with('.') || NOT.contains(&name.as_str()) {
            continue;
        }
        if kind.is_dir() && deep > 0 {
            look(&e.path(), deep - 1, out);
        } else if kind.is_file() && is(&name) {
            out.push(crate::words::slashes(&e.path().to_string_lossy()));
        }
    }
}

/// The recipes of a computer; empty: this one. `folders`: those of its projects.
pub fn find(computer: &str, folders: &[String]) -> io::Result<Vec<Recipe>> {
    #[cfg(windows)]
    if computer.is_empty() {
        let mut all = Vec::new();
        if let Some(home) = std::env::home_dir() {
            look(&home, 5, &mut all);
        }
        folders.iter().for_each(|f| look(f.as_ref(), 3, &mut all));
        all.sort();
        all.dedup();
        all.retain(|l| is_recipe(l));
        return Ok(all.into_iter().map(|path| Recipe { path }).collect());
    }
    let folders: Vec<&str> = folders.iter().map(String::as_str).collect();
    let (_, said, _) = quadlet::ask(computer, FIND, &folders, "")?;
    let all = String::from_utf8_lossy(&said);
    Ok(all.lines().filter(|l| l.starts_with('/') && is_recipe(l)).map(|l| Recipe { path: l.into() }).collect())
}

/// Others have such names too.
fn is_recipe(file: &str) -> bool {
    ![".dockerignore", ".containerignore", ".md", ".txt", ".orig", ".bak"].iter().any(|e| file.ends_with(e))
}

/// What is asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub file: String,
    pub folder: String,
    pub image: String,
}

/// The full name of an image that is built: one without a registry is of this computer.
pub fn full(name: &str) -> Option<String> {
    let name = name.trim();
    let (path, tag) = match name.rsplit_once(':') {
        Some((p, t)) if !t.contains('/') => (p, t),
        _ => (name, "latest"),
    };
    let part = |p: &str| {
        p.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
            && p.ends_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
            && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c))
    };
    let first = path.split('/').next().unwrap_or_default();
    let registry = path.contains('/') && (first.contains(['.', ':']) || first == "localhost");
    let rest = if registry { path.split_once('/').map_or("", |(_, r)| r) } else { path };
    let tagged = tag.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && tag.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    let good = tagged && !rest.is_empty() && rest.split('/').all(part);
    good.then(|| if registry { format!("{path}:{tag}") } else { format!("localhost/{path}:{tag}") })
}

/// How far a build is, by a line of what it says: the stage, how many there are, the step, and of how many.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Far {
    pub stage: u32,
    pub stages: u32,
    pub step: u32,
    pub steps: u32,
}

impl Far {
    /// 0 to 1. Steps are counted by the stage, and how many the others have is not said.
    pub fn part(&self) -> f32 {
        let stage = (self.step.saturating_sub(1)) as f32 / self.steps.max(1) as f32;
        (self.stage.saturating_sub(1) as f32 + stage) / self.stages.max(1) as f32
    }
}

/// `[1/2] STEP 3/8: RUN make`, or without the stage.
pub fn far(line: &str) -> Option<Far> {
    let two = |t: &str| t.split_once('/').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
    let (stage, rest) = match line.strip_prefix('[').and_then(|l| l.split_once("] ")) {
        Some((s, rest)) => (two(s)?, rest),
        None => ((1, 1), line),
    };
    let (step, steps) = two(rest.strip_prefix("STEP ")?.split_once(':')?.0)?;
    Some(Far { stage: stage.0, stages: stage.1, step, steps })
}

/// Why it failed, in few words, from all that it said.
pub fn why(said: &[String]) -> String {
    let error = said.iter().rev().find_map(|l| l.strip_prefix("Error: "));
    let Some(error) = error else {
        return said.iter().rev().find(|l| !l.trim().is_empty()).cloned().unwrap_or_else(|| "it said nothing".into());
    };
    // `building at STEP "RUN make": while running runtime: exit status 2`
    let step = error.split_once("building at STEP \"").and_then(|(_, r)| r.split_once("\": "));
    match step {
        Some((step, why)) => match why.rsplit_once("exit status ") {
            Some((_, code)) => format!("{step} ended with error {code}"),
            None => format!("{step}: {}", crate::act::plainly(why)),
        },
        None if error.contains("no such file or directory") && error.contains("ontainerfile") => {
            "the file is not there any more".into()
        }
        None => crate::act::plainly(error),
    }
}

/// Stops a build, from any thread. What it stops is told by its end.
#[derive(Clone, Default)]
pub struct Stop(Arc<Mutex<(bool, Option<Held>)>>);

/// What a build holds on to: it ends when this is dropped.
#[cfg(unix)]
type Held = std::process::ChildStdin;

/// What a build holds on to: it ends when this is dropped.
#[cfg(windows)]
struct Held(std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl Drop for Held {
    fn drop(&mut self) {
        // Podman's service sees that nobody listens any more, and gives up the build.
        // SAFETY: the handle is our own child's, and open. One that has ended already is not touched by it.
        unsafe {
            let it = std::os::windows::io::AsRawHandle::as_raw_handle(&self.0);
            windows_sys::Win32::System::Threading::TerminateProcess(it, 1);
        }
    }
}

impl Stop {
    pub fn stop(&self) {
        // The shell around the build waits for its input to end. That comes too when SSH is gone.
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = (true, None);
    }

    pub fn stopped(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).0
    }
}

#[cfg(unix)]
const BUILD: &str = r#"
exec 3<&0
file=$1 folder=$2
shift 2
# Of a folder it is the file with the usual name.
case $file in
    */) if [ ! -e "${file}Containerfile" ] && [ -e "${file}Dockerfile" ]; then file=${file}Dockerfile
        else file=${file}Containerfile; fi ;;
esac
below() { for p in $(cat /proc/"$1"/task/*/children); do echo "$p"; below "$p"; done; }
# If Podman ends first, what it runs in the container goes on. So the helper that watches over that is told
# first, and it ends it; then Podman says that the step failed, and clears up by itself.
stop() {
    all=$(below "$build")
    for p in $all; do
        case $(tr '\0' ' ' < /proc/"$p"/cmdline) in
            buildah-*) kill "$p"; for _ in 1 2 3 4 5 6 7 8 9 10; do sleep 0.2; kill -0 "$build" || break; done ;;
        esac
    done
    kill "$build"
    sleep 0.2
    for p in $all; do [ ! -e /proc/"$p" ] || kill -9 "$p" || "$1" unshare kill -9 "$p"; done
}
"$@" -f "$file" -- "$folder" 2>&1 3<&- < /dev/null &
build=$!
{ read -r _ <&3; trap '' TERM; stop "$1"; } > /dev/null 2>&1 &
ear=$!
wait "$build"
end=$?
# If it is stopping the build, it is let finish.
kill "$ear" 2> /dev/null
wait "$ear" 2> /dev/null
exit "$end"
"#;

/// The command for Podman on this computer. `tools/desktop.sh` puts another in its place, which has storage of
/// its own.
pub fn podman() -> Vec<String> {
    let other = std::env::var("BERTH_PODMAN").unwrap_or_default();
    let words: Vec<String> = other.split_whitespace().map(str::to_owned).collect();
    if words.is_empty() { vec!["podman".into()] } else { words }
}

/// A build that goes on, what stops it, and what it says.
type Begun = (Child, Option<Held>, Option<Box<dyn io::Read>>);

#[cfg(unix)]
fn by_shell(computer: &str, podman: &[String], plan: &Plan) -> io::Result<Begun> {
    let mut args: Vec<&str> = vec![&plan.file, &plan.folder];
    args.extend(podman.iter().map(String::as_str));
    args.extend(["build", "-t", &plan.image]);
    let mut child = quadlet::shell(computer, BUILD, &args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let (held, out) = (child.stdin.take(), child.stdout.take());
    Ok((child, held, out.map(|o| Box::new(o) as Box<dyn io::Read>)))
}

/// Windows has no shell for the script. What Podman's service does with a build that is stopped is its own affair:
/// the command it was at may go on until it is through.
#[cfg(windows)]
fn by_podman(podman: &[String], plan: &Plan) -> io::Result<Begun> {
    let (first, rest) = podman.split_first().ok_or(io::ErrorKind::InvalidInput)?;
    let mut file = plan.file.clone();
    // Of a folder it is the file with the usual name.
    if file.ends_with('/') {
        let other = !std::path::Path::new(&format!("{file}Containerfile")).exists()
            && std::path::Path::new(&format!("{file}Dockerfile")).exists();
        file.push_str(if other { "Dockerfile" } else { "Containerfile" });
    }
    let (out, to) = io::pipe()?;
    let mut c = crate::away::program(first);
    c.args(rest).args(["build", "-t", &plan.image, "-f", &file, "--", &plan.folder]);
    let child = c.stdin(Stdio::null()).stdout(to.try_clone()?).stderr(to).spawn()?;
    // It holds the writing ends, and what it says would never end.
    drop(c);
    let held = std::os::windows::io::AsHandle::as_handle(&child).try_clone_to_owned()?;
    Ok((child, Some(Held(held)), Some(Box::new(out))))
}

/// Builds with this command for Podman, and tells every line. Whether an image came of it.
pub fn build(
    computer: &str,
    podman: &[String],
    plan: &Plan,
    stop: &Stop,
    tell: &dyn Fn(Vec<String>),
) -> io::Result<bool> {
    #[cfg(windows)]
    let (mut child, held, out) = by_podman(podman, plan)?;
    #[cfg(unix)]
    let (mut child, held, out) = by_shell(computer, podman, plan)?;
    #[cfg(windows)]
    let _ = computer;
    {
        let mut to = stop.0.lock().unwrap_or_else(|e| e.into_inner());
        // It may have been stopped before it began.
        to.1 = held.filter(|_| !to.0);
    }
    let errors = child.stderr.take().map(|mut e| {
        thread::spawn(move || {
            let mut all = Vec::new();
            let _ = e.read_to_end(&mut all);
            String::from_utf8_lossy(&all).into_owned()
        })
    });
    if let Some(mut out) = out {
        let (mut some, mut open) = ([0u8; 16384], Vec::new());
        loop {
            let n = out.read(&mut some)?;
            open.extend_from_slice(&some[..n]);
            let end = if n == 0 { open.len() } else { open.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1) };
            let whole: Vec<u8> = open.drain(..end).collect();
            let lines: Vec<String> = String::from_utf8_lossy(&whole).lines().map(clean).collect();
            if !lines.is_empty() {
                tell(lines);
            }
            if n == 0 {
                break;
            }
        }
    }
    let end = child.wait()?;
    let errors = errors.and_then(|e| e.join().ok()).unwrap_or_default();
    if !end.success() && !errors.trim().is_empty() {
        tell(errors.lines().map(clean).collect());
    }
    Ok(end.success())
}

/// What a line looks like in the end: without colors, and only the last of what was written over itself.
fn clean(line: &str) -> String {
    let last = line.trim_end_matches('\r').rsplit('\r').next().unwrap_or_default();
    let (mut out, mut all) = (String::new(), last.chars().peekable());
    while let Some(c) = all.next() {
        match c {
            '\u{1b}' if all.peek() == Some(&'[') => {
                all.next();
                while all.next().is_some_and(|c| !('@'..='~').contains(&c)) {}
            }
            '\t' => out.push_str("    "),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipes_are_found_without_a_shell() {
        let root = std::env::temp_dir().join(format!("berth-look-{}", std::process::id()));
        let all = ["shop/Containerfile", "web.Dockerfile", "a/b/c/Dockerfile.dev", "shop/.git/Dockerfile"];
        for f in all.iter().chain(&["x/node_modules/Dockerfile", "a/b/c/d/Dockerfile", "notes.txt", ".Dockerfile"]) {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), "").unwrap();
        }
        let mut found = Vec::new();
        look(&root, 3, &mut found);
        found.sort();
        let at = crate::words::slashes(&root.to_string_lossy());
        let want = ["a/b/c/Dockerfile.dev", "shop/Containerfile", "web.Dockerfile"];
        assert_eq!(found, want.map(|f| format!("{}/{f}", at.trim_end_matches('/'))));
        std::fs::remove_dir_all(&root).unwrap();
    }
    use std::{
        path::Path,
        time::{Duration, Instant},
    };

    #[test]
    fn an_image_is_named_after_its_file_or_folder() {
        let of = |p: &str| Recipe { path: p.into() }.image();
        assert_eq!(of("/home/you/src/Bakery Shop/Containerfile"), "bakery-shop:latest");
        assert_eq!(of("/src/bakery/docker/Dockerfile"), "bakery:latest");
        assert_eq!(of("/src/bakery/web.Containerfile"), "web:latest");
        assert_eq!(of("/src/bakery/Dockerfile.web_api"), "web-api:latest");
        assert_eq!(of("/Containerfile"), "image:latest");
        for p in ["/a/B__c/Dockerfile", "/x/-/Dockerfile", "/Containerfile"] {
            assert!(full(&of(p)).is_some(), "{p}");
        }
    }

    #[test]
    fn a_name_without_a_registry_is_of_this_computer() {
        let is = |n: &str| full(n).unwrap();
        assert_eq!(is("bakery"), "localhost/bakery:latest");
        assert_eq!(is(" shop/web:1.2 "), "localhost/shop/web:1.2");
        assert_eq!(is("quay.io/you/web"), "quay.io/you/web:latest");
        assert_eq!(is("localhost:5000/web:x"), "localhost:5000/web:x");
        for wrong in ["", "Bakery", "a b", "web:", "web:-x", "/web", "web/", "-web", "web@sha256:12", "quay.io/"] {
            assert_eq!(full(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn what_podman_says_tells_how_far_it_is() {
        let f = far("STEP 3/8: RUN make").unwrap();
        assert_eq!((f.stage, f.stages, f.step, f.steps, f.part()), (1, 1, 3, 8, 0.25));
        assert_eq!(far("[2/2] STEP 1/4: FROM x").unwrap().part(), 0.5);
        assert_eq!([far("--> Using cache 12"), far("COMMIT x"), far("[x] STEP 1/2: y"), far("STEP 1: y")], [None; 4]);
    }

    #[test]
    fn why_it_failed_is_said_plainly() {
        let all = |t: &str| t.lines().map(str::to_owned).collect::<Vec<_>>();
        let said =
            "make: *** no rule\nError: building at STEP \"RUN make -j8\": while running runtime: exit status 2\n";
        assert_eq!(why(&all(said)), "RUN make -j8 ended with error 2");
        assert_eq!(why(&[]), "it said nothing");
        assert_eq!(why(&all("sh: 1: podman: not found")), "sh: 1: podman: not found");
        assert_eq!(clean("10%\r50%\r\u{1b}[32mdone\u{1b}[0m\there\r"), "done    here");
    }

    /// `tools/test-podman.sh cargo test real -- --ignored --skip real_computer`
    #[test]
    #[ignore = "needs the Podman of tools/test-podman.sh"]
    fn real_images_are_built_and_a_build_is_stopped() {
        let socket = std::env::var("BERTH_TEST_SOCKET").expect("tools/test-podman.sh");
        let socket = Path::new(&socket);
        let podman = std::env::var("BERTH_TEST_PODMAN").expect("tools/test-podman.sh");
        let podman: Vec<String> = podman.split_whitespace().map(str::to_owned).collect();
        let list = || crate::podman::fetch(socket, "/images/json", crate::podman::images).unwrap();
        let base = list().iter().flat_map(|i| &i.names).next().unwrap().clone();
        let folder = std::env::temp_dir().join(format!("berth build {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("greeting"), "good morning\n").unwrap();
        let file = folder.join("web.Containerfile").display().to_string();
        let run = |text: &str, stop: &Stop, on: &(dyn Fn(&str) + Sync)| {
            std::fs::write(&file, format!("FROM {base}\n{text}\n")).unwrap();
            let said = Mutex::new(Vec::new());
            let plan = Plan {
                file: file.clone(),
                folder: folder.display().to_string(),
                image: "localhost/real-built:1".into(),
            };
            let good = build("", &podman, &plan, stop, &|l| {
                l.iter().for_each(|l| on(l));
                said.lock().unwrap().extend(l);
            });
            (good.unwrap(), said.into_inner().unwrap())
        };
        let (good, said) = run("COPY greeting /\nRUN cat /greeting", &Stop::default(), &|_| {});
        assert!(good && said.iter().any(|l| l == "good morning"), "{said:?}");
        assert_eq!(said.iter().filter_map(|l| far(l)).next_back().unwrap().part(), 2. / 3.);
        assert!(list().iter().any(|i| i.names.contains(&"localhost/real-built:1".into())));
        // A folder is enough, when its file has one of the usual names.
        for name in ["Dockerfile", "Containerfile"] {
            std::fs::write(folder.join(name), format!("FROM {base}\nRUN echo from the {name}\n")).unwrap();
            let plan = Plan {
                file: format!("{}/", folder.display()),
                folder: folder.display().to_string(),
                image: "localhost/real-built:1".into(),
            };
            let said = Mutex::new(Vec::new());
            assert!(build("", &podman, &plan, &Stop::default(), &|l| said.lock().unwrap().extend(l)).unwrap());
            assert!(said.into_inner().unwrap().contains(&format!("from the {name}")));
        }
        let (good, said) = run("RUN exit 3", &Stop::default(), &|_| {});
        assert!(!good);
        assert_eq!(why(&said), "RUN exit 3 ended with error 3");
        // Stopped while it works; and nothing goes on behind it, however soon it was: that once hung on luck.
        for (i, text) in ["RUN", "RUN", "USER nobody\nRUN", "RUN", "RUN"].iter().enumerate() {
            let (stop, begun, nap) = (Stop::default(), Instant::now(), format!("sleep 6{i}.1"));
            let (good, said) = run(&format!("{text} echo at work; {nap}; echo done"), &stop, &|l| {
                if l == "at work" {
                    thread::sleep(Duration::from_millis(20 * i as u64));
                    stop.stop();
                }
            });
            assert!(!good && stop.stopped() && begun.elapsed() < Duration::from_secs(20), "{said:?}");
            thread::sleep(Duration::from_millis(500));
            let left = std::process::Command::new("pgrep").args(["-fx", &nap]).output().unwrap().stdout;
            assert_eq!(String::from_utf8(left).unwrap(), "", "what it ran is gone too");
        }
        let found = find("", &[folder.display().to_string()]).unwrap();
        assert!(found.iter().any(|r| r.path == file), "{found:?}");
        std::fs::remove_dir_all(&folder).unwrap();
        crate::podman::http::tell(
            socket,
            "DELETE",
            &format!(
                "{}/images/{}?force=true",
                crate::podman::API,
                crate::podman::http::part("localhost/real-built:1")
            ),
            Duration::from_secs(30),
        )
        .unwrap();
    }

    /// `tools/test-computer.sh cargo test real_computer -- --ignored`
    #[test]
    #[ignore = "needs the computer of tools/test-computer.sh"]
    fn real_computer_builds_an_image() {
        let computer = std::env::var("BERTH_TEST_COMPUTER").expect("tools/test-computer.sh");
        let there = |script: &str| {
            let out =
                crate::quadlet::shell(&computer, script, &[]).stdin(std::process::Stdio::null()).output().unwrap();
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        let base = there("podman images --format '{{.Repository}}:{{.Tag}}' | head -1");
        let write = |text: &str| {
            there(&format!(
                "mkdir -p \"$HOME/a shop\"; printf 'FROM {base}\n{text}\n' > \"$HOME/a shop/Containerfile\""
            ));
        };
        write("COPY Containerfile /\\nRUN echo made there");
        let recipe = find(&computer, &[]).unwrap().into_iter().find(|r| r.path.contains("/a shop/")).unwrap();
        let plan = Plan { file: recipe.path.clone(), folder: recipe.folder().into(), image: "localhost/shop:1".into() };
        let run = |stop: &Stop, on: &(dyn Fn(&str) + Sync)| {
            let said = Mutex::new(Vec::new());
            let good = build(&computer, &["podman".into()], &plan, stop, &|l| {
                l.iter().for_each(|l| on(l));
                said.lock().unwrap().extend(l);
            });
            (good.unwrap(), said.into_inner().unwrap())
        };
        let (good, said) = run(&Stop::default(), &|_| {});
        assert!(good && said.iter().any(|l| l == "made there"), "{said:?}");
        assert!(there("podman images --format '{{.Repository}}:{{.Tag}}'").contains("localhost/shop:1"));
        write("RUN echo at work; sleep 62");
        let stop = Stop::default();
        let (good, said) = run(&stop, &|l| {
            if l == "at work" {
                stop.stop();
            }
        });
        assert!(!good && stop.stopped(), "{said:?}");
        let gone = (0..40).any(|_| {
            thread::sleep(Duration::from_millis(250));
            there("pgrep -fx 'sleep 62' || echo none") == "none"
        });
        assert!(gone, "what it ran there is gone too");
    }
}
