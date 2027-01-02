//! What the user has chosen (`~/.config/berth/settings.toml`) and what berth has seen
//! (`~/.local/state/berth/seen.json`: colors, last use of memory, the place of the window). On Windows both are in the
//! folder `berth` of `%APPDATA%` and `%LOCALAPPDATA%`.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rows {
    #[default]
    Auto,
    Roomy,
    Compact,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    #[default]
    Full,
    Off,
}

/// When berth goes on in the tray, without its window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tray {
    Never,
    /// When the window is closed.
    Closed,
    /// When it is closed or minimized.
    #[default]
    Both,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    /// The name that `ssh` knows it by.
    pub ssh: String,
    #[serde(default = "yes")]
    pub connect: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub mode: Mode,
    pub dark: String,
    pub light: String,
    /// In hundredths.
    pub text: u32,
    pub rows: Rows,
    pub motion: Motion,
    pub tray: Tray,
    /// The figures are read every so many seconds.
    pub every: u32,
    /// So many lines of each container's log to begin with.
    pub lines: u32,
    /// One box, in MB; 0: as large as it takes for all to fit.
    pub unit: u32,
    pub empty: bool,
    /// The program that shells open in; empty: the first that berth finds.
    pub terminal: String,
    pub computers: Vec<Computer>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            mode: Mode::System,
            dark: "berth-dark".into(),
            light: "berth-light".into(),
            text: 100,
            rows: Rows::Auto,
            motion: Motion::Full,
            tray: Tray::Both,
            every: 2,
            lines: 200,
            unit: 0,
            empty: true,
            terminal: String::new(),
            computers: Vec::new(),
        }
    }
}

impl Prefs {
    /// A file edited by hand may say anything.
    fn sane(mut self) -> Self {
        self.text = self.text.clamp(80, 150);
        self.every = self.every.clamp(1, 60);
        self.lines = self.lines.clamp(10, 5000);
        self.computers.retain(|c| valid_host(&c.ssh));
        self
    }
}

/// A name for `ssh`, and not an option or a command.
pub fn valid_host(name: &str) -> bool {
    !name.is_empty()
        && name.len() < 256
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_alphanumeric() || ".-_@:[]%".contains(c))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    /// A project keeps its color on every computer.
    pub colours: BTreeMap<String, u8>,
    /// Computer, then container: its last use of memory, in bytes.
    pub memory: BTreeMap<String, BTreeMap<String, u64>>,
    /// Computer, then the project last looked at.
    pub project: BTreeMap<String, String>,
    /// Computer, then a compose project and its folder: to start it when nothing of it is left.
    pub folders: BTreeMap<String, BTreeMap<String, String>>,
    pub computer: String,
    /// Width and height, and whether it filled the screen.
    pub window: Option<(f32, f32, bool)>,
    /// How high the logs under the list are at the usual size of text, if that was chosen.
    pub logs: Option<f32>,
    /// The projects, and the containers beside an open one, are folded into strips.
    pub fold_projects: bool,
    pub fold_boxes: bool,
}

pub struct Files {
    dirs: Option<(PathBuf, PathBuf)>,
}

impl Files {
    pub fn own() -> Self {
        let dir = |var: &str, rest: &str| {
            let set = std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute());
            set.or_else(|| Some(std::env::home_dir()?.join(rest))).map(|p| p.join("berth"))
        };
        if cfg!(windows) {
            return Files { dirs: dir("APPDATA", "AppData/Roaming").zip(dir("LOCALAPPDATA", "AppData/Local")) };
        }
        Files { dirs: dir("XDG_CONFIG_HOME", ".config").zip(dir("XDG_STATE_HOME", ".local/state")) }
    }

    /// Nothing is read or kept: for the demo and the tests.
    pub fn none() -> Self {
        Files { dirs: None }
    }

    #[cfg(test)]
    pub fn at(dir: &std::path::Path) -> Self {
        Files { dirs: Some((dir.join("config"), dir.join("state"))) }
    }

    /// The choices, and what was wrong with the file if it could not be read. It is then left as
    /// it is until something is changed in berth.
    pub fn prefs(&self) -> (Prefs, Option<String>) {
        let Some((config, _)) = &self.dirs else { return Default::default() };
        match fs::read_to_string(config.join("settings.toml")) {
            Ok(text) => match toml::from_str::<Prefs>(&text) {
                Ok(p) => (p.sane(), None),
                Err(e) => (Prefs::default(), Some(e.message().to_owned())),
            },
            Err(_) => Default::default(),
        }
    }

    pub fn seen(&self) -> Seen {
        let text = self.dirs.as_ref().and_then(|(_, s)| fs::read_to_string(s.join("seen.json")).ok());
        text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn keep_prefs(&self, p: &Prefs) -> io::Result<()> {
        let Some((config, _)) = &self.dirs else { return Ok(()) };
        write(&config.join("settings.toml"), &toml::to_string_pretty(p).map_err(io::Error::other)?)
    }

    pub fn keep_seen(&self, s: &Seen) -> io::Result<()> {
        let Some((_, state)) = &self.dirs else { return Ok(()) };
        write(&state.join("seen.json"), &serde_json::to_string(s)?)
    }
}

/// A folder that only its user can look into. On Windows those of the home are so by themselves.
pub fn private_folder(at: &Path) -> io::Result<()> {
    let mut how = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut how, 0o700);
    how.recursive(true).create(at)
}

/// A new file that only its user can read.
pub fn private_file(at: &Path) -> io::Result<fs::File> {
    let mut how = fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    how.write(true).create_new(true).open(at)
}

/// Whole or not at all: a full disk or a crash leaves the old file.
fn write(to: &Path, text: &str) -> io::Result<()> {
    fs::create_dir_all(to.parent().unwrap_or(Path::new("/")))?;
    let new = to.with_extension("new");
    fs::write(&new, text)?;
    fs::rename(new, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_come_back_as_they_were_kept() {
        let p = Prefs {
            mode: Mode::Dark,
            text: 110,
            computers: vec![Computer { ssh: "attic".into(), connect: false }],
            ..Prefs::default()
        };
        assert_eq!(toml::from_str::<Prefs>(&toml::to_string_pretty(&p).unwrap()).unwrap(), p);
        assert_eq!(toml::from_str::<Prefs>("").unwrap(), Prefs::default());
    }

    #[test]
    fn a_file_edited_by_hand_cannot_do_harm() {
        let p: Prefs = toml::from_str(
            "text = 9000\nevery = 0\n[[computers]]\nssh = \"-oProxyCommand=x\"\n[[computers]]\nssh = \"me@nas.lan\"",
        )
        .unwrap();
        let p = p.sane();
        assert_eq!((p.text, p.every), (150, 1));
        assert_eq!(p.computers, [Computer { ssh: "me@nas.lan".into(), connect: true }]);
        assert!(!valid_host("a b") && !valid_host("a;b") && !valid_host(""));
    }
}
