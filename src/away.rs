//! What opens outside berth: a terminal with a shell in a container, a project's folder.

use std::{
    ffi::OsStr,
    io,
    path::Path,
    process::{Command, Stdio},
    thread,
};

#[cfg(target_os = "linux")]
/// Terminals, and what they want to hear before the command they are to run.
const TERMINALS: [(&str, &str, &[&str]); 11] = [
    ("xdg-terminal-exec", "The system's own", &[]),
    ("konsole", "Konsole", &["-e"]),
    ("ptyxis", "Ptyxis", &["--"]),
    ("gnome-terminal", "GNOME Terminal", &["--"]),
    ("ghostty", "Ghostty", &["-e"]),
    ("kitty", "Kitty", &[]),
    ("alacritty", "Alacritty", &["-e"]),
    ("foot", "Foot", &[]),
    ("wezterm", "WezTerm", &["start", "--"]),
    ("xfce4-terminal", "Xfce Terminal", &["-x"]),
    ("xterm", "xterm", &["-e"]),
];

#[cfg(target_os = "linux")]
fn there(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

/// The terminals on this computer: the program, and its name.
#[cfg(target_os = "macos")]
pub use crate::mac::terminals;

/// The one that the user has chosen in the settings of Windows, which opens whenever a program needs a console.
#[cfg(windows)]
pub fn terminals() -> Vec<(&'static str, &'static str)> {
    vec![("system", "The system's own")]
}

/// The terminals on this computer: the program, and its name.
#[cfg(target_os = "linux")]
pub fn terminals() -> Vec<(&'static str, &'static str)> {
    TERMINALS.iter().filter(|(p, ..)| there(p)).map(|(p, n, _)| (*p, *n)).collect()
}

/// A program that says what it has to say to berth. Windows would show a console for each that is made for one.
pub fn program(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(name);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(
        &mut c,
        windows_sys::Win32::System::Threading::CREATE_NO_WINDOW,
    );
    c
}

/// A word for a shell on the other side of SSH, whatever is in it.
pub fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// `sh`, or `bash` where there is one.
const SHELL: &str = "command -v bash >/dev/null 2>&1 && exec bash || exec sh";

pub fn shell_in(computer: &str, id: &str) -> Vec<String> {
    let all = ["podman", "exec", "-it", id, "sh", "-c", SHELL];
    on(computer, None, &all.map(str::to_owned))
}

/// `podman compose up -d` in the project's folder; the window waits to be read. `files`: those that
/// compose does not find by itself. `anew`: these services are made anew though their file is the
/// same, for not every compose sees by itself that an image is newer.
pub fn compose_up(
    computer: &str,
    folder: &str,
    project: &str,
    files: &[String],
    anew: Option<&[String]>,
) -> Vec<String> {
    if cfg!(windows) && computer.is_empty() {
        return compose_by_powershell(project, files, anew);
    }
    let files: String = files.iter().map(|f| format!(" -f {}", quote(f))).collect();
    let more = anew.map(|all| all.iter().map(|s| format!(" {}", quote(s))).collect::<String>());
    let more = more.map_or(String::new(), |all| format!(" --force-recreate{all}"));
    let say =
        format!("podman compose -p {}{files} up -d{more}; echo; echo 'Press Enter to close.'; read _", quote(project));
    on(computer, Some(folder), &["sh".into(), "-c".into(), say])
}

/// The same where there is no `sh`.
fn compose_by_powershell(project: &str, files: &[String], anew: Option<&[String]>) -> Vec<String> {
    // PowerShell ends a text at a typographic quote too, and takes two of any for one.
    let quote = |word: &str| {
        let twice = |c: char| if matches!(c, '\'' | '\u{2018}'..='\u{201b}') { vec![c, c] } else { vec![c] };
        format!("'{}'", word.chars().flat_map(twice).collect::<String>())
    };
    let files: String = files.iter().map(|f| format!(" -f {}", quote(f))).collect();
    let more = anew.map(|all| all.iter().map(|s| format!(" {}", quote(s))).collect::<String>());
    let more = more.map_or(String::new(), |all| format!(" --force-recreate{all}"));
    let say = format!(
        "podman compose -p {}{files} up -d{more}; Write-Host; $null = Read-Host 'Press Enter to close'",
        quote(project)
    );
    ["powershell", "-NoProfile", "-Command", &say].map(str::to_owned).into()
}

/// The command as it runs on a computer; empty: this one.
fn on(computer: &str, folder: Option<&str>, command: &[String]) -> Vec<String> {
    if computer.is_empty() {
        return command.to_vec();
    }
    let words = command.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" ");
    let line = match folder {
        Some(f) => format!("cd {} && {words}", quote(f)),
        None => words,
    };
    ["ssh", "-t", "--", computer].map(str::to_owned).into_iter().chain([line]).collect()
}

/// Runs a command in a terminal. `chosen` is the user's; else the first that is there.
pub fn in_terminal(chosen: &str, folder: Option<&Path>, command: &[String]) -> io::Result<()> {
    let found = terminals();
    let one = found.iter().find(|(p, _)| *p == chosen).or(found.first());
    let Some((program, _)) = one else {
        return Err(io::Error::other("no terminal was found on this computer"));
    };
    #[cfg(target_os = "macos")]
    return go("open", ["-a".as_ref(), program.as_ref(), crate::mac::to_run(folder, command)?.as_os_str()], None);
    #[cfg(target_os = "linux")]
    let before = TERMINALS.iter().find(|(p, ..)| p == program).map(|(.., b)| *b).unwrap_or_default();
    #[cfg(target_os = "linux")]
    return go(program, before.iter().map(|b| (*b).to_owned()).chain(command.iter().cloned()), folder);
    #[cfg(windows)]
    {
        let _ = program;
        let (first, rest) = command.split_first().ok_or(io::ErrorKind::InvalidInput)?;
        let mut c = Command::new(first);
        // The console is its own, and so is what is written to it and typed.
        std::os::windows::process::CommandExt::creation_flags(
            &mut c,
            windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE,
        );
        c.args(rest);
        start(c, folder)
    }
}

pub fn open_folder(folder: &str) -> io::Result<()> {
    if !Path::new(folder).is_dir() {
        return Err(io::Error::other(format!("{folder} is not there any more")));
    }
    // The Explorer takes only its own way to write a path for one.
    #[cfg(windows)]
    return go("explorer", [folder.replace('/', "\\")], None);
    #[cfg(unix)]
    go(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }, [folder], None)
}

/// It lives on when berth goes, and hears nothing of the keys pressed in the terminal that berth
/// may have been started from.
fn go<S: AsRef<OsStr>>(program: &str, args: impl IntoIterator<Item = S>, folder: Option<&Path>) -> io::Result<()> {
    let mut c = Command::new(program);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    start(c, folder)
}

fn start(mut c: Command, folder: Option<&Path>) -> io::Result<()> {
    if let Some(f) = folder {
        c.current_dir(f);
    }
    let mut child = c.spawn()?;
    thread::Builder::new().name("berth-away".into()).stack_size(64 * 1024).spawn(move || child.wait())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_opens_here_or_through_ssh() {
        assert_eq!(shell_in("", "abc")[..4], ["podman", "exec", "-it", "abc"]);
        let far = shell_in("attic", "abc");
        assert_eq!(far[..4], ["ssh", "-t", "--", "attic"]);
        assert!(far[4].starts_with("'podman' 'exec' '-it' 'abc' 'sh' '-c' 'command -v bash"));
    }

    #[test]
    fn powershell_makes_the_same() {
        let all = ["web".to_owned()];
        let words = compose_by_powershell("toy", &["C:/it's/a\u{2019}b.yaml".to_owned()], Some(&all));
        assert_eq!(words[..3], ["powershell", "-NoProfile", "-Command"]);
        let line = "podman compose -p 'toy' -f 'C:/it''s/a\u{2019}\u{2019}b.yaml' up -d --force-recreate 'web'; ";
        assert!(words[3].starts_with(line), "{}", words[3]);
    }

    #[cfg(unix)]
    #[test]
    fn compose_makes_the_same_project_from_the_same_files() {
        let of = |files: &[&str], anew: Option<&[String]>| {
            let files: Vec<String> = files.iter().map(|f| (*f).to_owned()).collect();
            compose_up("", "/x", "toy", &files, anew)[2].clone()
        };
        assert!(of(&[], None).starts_with("podman compose -p 'toy' up -d; echo"));
        let all = ["web".to_owned(), "a b".to_owned()];
        let line = of(&["dev.yaml", "o'k.yaml"], Some(&all));
        assert!(
            line.starts_with(
                "podman compose -p 'toy' -f 'dev.yaml' -f 'o'\\''k.yaml' up -d --force-recreate 'web' 'a b'; echo"
            ),
            "{line}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_with_any_name_stays_one_word() {
        let far = compose_up("attic", "/home/you/it's; rm -rf x", "it", &[], None);
        assert!(far[4].starts_with("cd '/home/you/it'\\''s; rm -rf x' && 'sh' '-c' "), "{}", far[4]);
        // And a shell reads it as it was meant.
        let out = Command::new("sh").args(["-c", &format!("printf %s {}", quote("a'b $c `d`"))]).output().unwrap();
        assert_eq!(out.stdout, b"a'b $c `d`");
    }
}
