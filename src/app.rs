//! What berth knows and what is chosen. The views in `bar`, `side`, `project`, `drawer`, `shelf`,
//! `finder` and `settings` draw from it; what it does to containers is in `doing`.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use async_channel::Sender;
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement,
    KeyBinding, ParentElement as _, Pixels, Render, ScrollHandle, SharedString, Styled as _, Subscription, Task,
    UniformListScrollHandle, Window, WindowAppearance, actions,
    component::input::{InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
};

use crate::{
    act::{Phase, Step, What},
    chrome, deck,
    doing::{Ask, Job, Notice, Of},
    finder::Finder,
    logs::{Hold, Mark},
    machine::{Logs, Machine, News, Place},
    motion::Presence,
    own::{self, Own},
    podman::{self, Container, Details, Room, Said, Sample, State},
    prefs::{Computer, Files, Mode, Motion, Prefs, Seen},
    projects::{self, Project},
    settings::Section,
    side::{Foot, STRIP},
    stores::{Kind, Stores},
    theme::{self, Words as _},
    words,
};

actions!(
    berth,
    [
        Down,
        Up,
        Left,
        Right,
        First,
        Last,
        Enter,
        Back,
        Find,
        Settings,
        Search,
        NextComputer,
        OpenAddress,
        Quit,
        CloseWindow,
        StartStop,
        Restart,
        Pause,
        Delete,
        Shell,
        Folder,
        Menu,
        Undo,
        Projects,
        Images,
        Volumes,
        NextTab,
        Pick,
        Copy,
        Reveal,
        Newer,
        Get,
        EditUnit,
        Build,
        Submit,
        NextField,
        LastField,
        Save,
        Earlier,
        Later,
        PageDown,
        PageUp,
        Yes,
        No,
        Larger,
        Smaller,
        UsualSize,
        Shortcuts,
        FullLogs,
        HigherLogs,
        LowerLogs,
        UsualLogs,
        FoldProjects,
        FoldBoxes,
        Oldest,
        Newest,
        Minimize
    ]
);

/// With Ctrl, or with Cmd on a Mac.
macro_rules! main_key {
    ($key:literal) => {
        if cfg!(target_os = "macos") { concat!("cmd-", $key) } else { concat!("ctrl-", $key) }
    };
}

pub fn keys(cx: &mut App) {
    // Letters are keys only while nothing is being written.
    let k = Some("Keys");
    let all = Some("Berth");
    cx.bind_keys([
        KeyBinding::new("j", Down, k),
        KeyBinding::new("down", Down, k),
        KeyBinding::new("k", Up, k),
        KeyBinding::new("up", Up, k),
        KeyBinding::new("h", Left, k),
        KeyBinding::new("left", Left, k),
        KeyBinding::new("l", Right, k),
        KeyBinding::new("right", Right, k),
        KeyBinding::new("g g", First, k),
        KeyBinding::new("home", First, k),
        KeyBinding::new("shift-g", Last, k),
        KeyBinding::new("end", Last, k),
        KeyBinding::new("enter", Enter, k),
        KeyBinding::new("/", Search, k),
        KeyBinding::new("s", StartStop, k),
        KeyBinding::new("r", Restart, k),
        KeyBinding::new("p", Pause, k),
        KeyBinding::new("d", Delete, k),
        KeyBinding::new("delete", Delete, k),
        KeyBinding::new("t", Shell, k),
        KeyBinding::new("f", Folder, k),
        KeyBinding::new(".", Menu, k),
        KeyBinding::new("u", Undo, k),
        KeyBinding::new("1", Projects, k),
        KeyBinding::new("2", Images, k),
        KeyBinding::new("3", Volumes, k),
        KeyBinding::new("tab", NextTab, k),
        KeyBinding::new("space", Pick, k),
        KeyBinding::new("c", Copy, k),
        KeyBinding::new("v", Reveal, k),
        KeyBinding::new("n", Newer, k),
        KeyBinding::new("a", Get, k),
        KeyBinding::new("e", EditUnit, k),
        KeyBinding::new("b", Build, k),
        KeyBinding::new("?", Shortcuts, k),
        KeyBinding::new(main_key!("s"), Save, all),
        // In a sheet these leave the field, and are not written into it.
        KeyBinding::new(main_key!("enter"), Submit, all),
        KeyBinding::new(main_key!("enter"), Submit, Some("Sheet > Input")),
        KeyBinding::new("tab", NextField, Some("Sheet > Input")),
        KeyBinding::new("shift-tab", LastField, Some("Sheet > Input")),
        KeyBinding::new("[", Earlier, k),
        KeyBinding::new("]", Later, k),
        KeyBinding::new("pagedown", PageDown, all),
        KeyBinding::new("pageup", PageUp, all),
        KeyBinding::new(main_key!("home"), Oldest, all),
        KeyBinding::new(main_key!("end"), Newest, all),
        KeyBinding::new("z", FullLogs, k),
        KeyBinding::new("shift-k", HigherLogs, k),
        KeyBinding::new("shift-up", HigherLogs, k),
        KeyBinding::new("shift-j", LowerLogs, k),
        KeyBinding::new("shift-down", LowerLogs, k),
        KeyBinding::new("0", UsualLogs, k),
        // A question is answered by its own keys: an Enter held too long must not delete anything.
        KeyBinding::new("y", Yes, Some("Ask")),
        KeyBinding::new("n", No, Some("Ask")),
        KeyBinding::new("m", NextComputer, k),
        KeyBinding::new("o", OpenAddress, k),
        KeyBinding::new("escape", Back, all),
        KeyBinding::new(main_key!("p"), Find, all),
        KeyBinding::new(main_key!("f"), Search, all),
        KeyBinding::new(main_key!("b"), FoldProjects, all),
        KeyBinding::new(main_key!("shift-b"), FoldBoxes, all),
        // The plus is above the equals sign on many keyboards, and has a key of its own on others.
        KeyBinding::new(main_key!("="), Larger, all),
        KeyBinding::new(main_key!("+"), Larger, all),
        KeyBinding::new(main_key!("shift-+"), Larger, all),
        KeyBinding::new(main_key!("shift-="), Larger, all),
        KeyBinding::new(main_key!("-"), Smaller, all),
        KeyBinding::new(main_key!("0"), UsualSize, all),
        KeyBinding::new(main_key!(","), Settings, all),
        KeyBinding::new(main_key!("q"), Quit, all),
        KeyBinding::new(main_key!("w"), CloseWindow, all),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-m", Minimize, all),
        // Most desktops see to it themselves; the others leave it to the program.
        KeyBinding::new("alt-f4", CloseWindow, all),
        // The finder's own: its text box takes the letters.
        KeyBinding::new("down", Down, Some("Finder")),
        KeyBinding::new("up", Up, Some("Finder")),
        KeyBinding::new("ctrl-n", Down, Some("Finder")),
        KeyBinding::new("ctrl-j", Down, Some("Finder")),
        KeyBinding::new("ctrl-k", Up, Some("Finder")),
    ]);
}

/// The keys as Settings lists them.
pub const KEYS: [(&str, &[&str]); 43] = [
    ("Move up and down", &["J", "K"]),
    ("Projects, containers", &["H", "L"]),
    ("First, last", &["G G", "Shift G"]),
    ("Start or stop what is chosen", &["S"]),
    ("Restart it", &["R"]),
    ("Pause it, or let it go on", &["P"]),
    ("Delete it, after a question", &["D"]),
    ("Everything that can be done with it", &["."]),
    ("Undo, while Berth offers it", &["U"]),
    ("Open the container beside the list", &["Enter"]),
    ("Its logs, its settings, its unit", &["Tab"]),
    ("Show what is secret in its settings", &["V"]),
    ("An earlier or later stretch of its graph", &["[", "]"]),
    ("Logs in full size, and back", &["Z"]),
    ("There: another container, another project", &["H", "L", "Tab"]),
    ("Higher or lower logs, under the list", &["Shift K", "Shift J"]),
    ("There: the usual height", &["0"]),
    ("Oldest and newest line of the logs", &["Ctrl Home", "Ctrl End"]),
    ("A page of the logs up or down", &["Page Up", "Page Down"]),
    ("Fold the projects into a strip, and back", &["Ctrl B"]),
    ("The same with the containers beside an open one", &["Ctrl Shift B"]),
    ("Shell in the container", &["T"]),
    ("Its unit file, to change it", &["E"]),
    ("Folder of the project", &["F"]),
    ("Open the address", &["O"]),
    ("Search what is on screen", &["/", "Ctrl F"]),
    ("Projects, images, volumes", &["1", "2", "3"]),
    ("Choose an image or a volume", &["Space"]),
    ("Save copies of the chosen volumes", &["C"]),
    ("Newer images, for the project or for all", &["N"]),
    ("Get an image", &["A"]),
    ("Run the image at the cursor", &["R"]),
    ("Build an image", &["B"]),
    ("Do what a sheet says: run, build", &["Ctrl Enter"]),
    ("Next computer", &["M"]),
    ("Find anything, or run a command", &["Ctrl P"]),
    ("Larger or smaller text", &["Ctrl +", "Ctrl -"]),
    ("Text of the usual size", &["Ctrl 0"]),
    ("Settings", &["Ctrl ,"]),
    ("All these keys", &["?"]),
    ("Close what is open", &["Esc"]),
    ("Close the window", &["Ctrl W"]),
    ("Quit", &["Ctrl Q"]),
];

/// The sizes of text, in percent.
pub const TEXTS: [(u32, &str); 6] =
    [(80, "80%"), (90, "90%"), (100, "100%"), (110, "110%"), (125, "125%"), (150, "150%")];
/// So many looks at the processor make a small graph.
pub const TRACE: usize = 45;
const LINES: usize = 6000;
/// So much of the past is kept for the graphs, in milliseconds.
const PAST: i64 = 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Projects,
    Store(Kind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Logs,
    Settings,
    /// The file by which systemd makes it.
    Unit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Graph {
    Processor,
    Memory,
    Network,
}

/// One look at a container, for its graphs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// Milliseconds since 1970.
    pub at: i64,
    pub cpu: f32,
    pub memory: u64,
    /// Bytes in a second.
    pub came: f32,
    pub went: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    /// Not asked for.
    Off,
    Waiting,
    Up,
    Lost(String),
}

/// How much one container uses, and has used.
#[derive(Debug, Default)]
pub struct Use {
    pub memory: u64,
    /// The memory its boxes stand for: it follows only when more than half a box has changed, or
    /// the deck would never rest.
    pub boxed: u64,
    /// Percent of one processor.
    pub cpu: Option<f32>,
    pub trace: VecDeque<f32>,
    pub past: VecDeque<Point>,
    last: Option<Sample>,
    pub down: Vec<Instant>,
}

pub struct Site {
    /// The name `ssh` knows it by; empty for this computer.
    pub key: String,
    pub link: Link,
    pub machine: Option<Machine>,
    home: String,
    /// The files from which images can be built; none, if nobody looked yet.
    pub recipes: Option<Vec<crate::build_image::Recipe>>,
    pub recipes_reading: bool,
    /// What Podman listed last, as it was.
    listed: (Vec<Container>, Vec<String>),
    /// The files by which systemd makes containers.
    pub units: Vec<crate::quadlet::Unit>,
    pub units_reading: bool,
    pub units_again: bool,
    /// Containers that went, by their ids, and the ids of those that are what they were.
    pub moved: HashMap<String, String>,
    /// What is being done to containers, by their ids.
    pub doing: HashMap<String, Phase>,
    pub details: HashMap<String, Details>,
    /// What the details are of: the containers, and when each was started.
    details_of: Vec<(String, i64)>,
    pub stores: Option<Result<Stores, String>>,
    /// The names of images, and the ids they lead to.
    pub newest: HashMap<String, String>,
    /// The names under which a registry has another image.
    pub newer: HashSet<String>,
    /// They were asked for, to show the sizes beside an open container. Once is enough.
    pub stores_asked: bool,
    /// One reading at a time: sizes take Podman a second or more. What changed meanwhile is read after it.
    pub stores_reading: bool,
    pub stores_again: bool,
    pub projects: Vec<Project>,
    pub shorts: Vec<Vec<SharedString>>,
    pub empty: Vec<String>,
    pub room: Option<Room>,
    pub uses: HashMap<String, Use>,
    pub project: Option<String>,
    /// The container chosen, by its id.
    pub row: Option<String>,
    /// Figures have come since the link was made.
    measured: bool,
}

impl Site {
    fn new(key: String, seen: &Seen) -> Self {
        Site {
            project: seen.project.get(&key).cloned(),
            key,
            link: Link::Off,
            machine: None,
            home: String::new(),
            recipes: None,
            recipes_reading: false,
            listed: Default::default(),
            units: Vec::new(),
            units_reading: false,
            units_again: false,
            moved: HashMap::new(),
            doing: HashMap::new(),
            details: HashMap::new(),
            details_of: Vec::new(),
            stores: None,
            newest: HashMap::new(),
            newer: HashSet::new(),
            stores_asked: false,
            stores_reading: false,
            stores_again: false,
            projects: Vec::new(),
            shorts: Vec::new(),
            empty: Vec::new(),
            room: None,
            uses: HashMap::new(),
            row: None,
            measured: false,
        }
    }

    /// A path as people write it.
    pub fn tilde(&self, path: &str) -> String {
        projects::tilde(path, &self.home)
    }

    /// The other way round.
    pub fn whole(&self, path: &str) -> String {
        // Who writes a path of Windows may write it in either way.
        let path = &if cfg!(windows) { path.replace('\\', "/") } else { path.to_owned() };
        match path.strip_prefix('~') {
            Some(rest) if (rest.is_empty() || rest.starts_with('/')) && !self.home.is_empty() => {
                format!("{}{rest}", self.home)
            }
            _ => path.to_owned(),
        }
    }

    pub fn home(&self) -> &str {
        &self.home
    }

    pub fn here(&self) -> bool {
        self.key.is_empty()
    }

    pub fn name(&self) -> SharedString {
        if self.here() { "This laptop".into() } else { self.key.clone().into() }
    }

    pub fn at(&self) -> Option<usize> {
        let name = self.project.as_ref()?;
        self.projects.iter().position(|p| p.name == *name)
    }

    pub fn current(&self) -> Option<&Project> {
        self.projects.get(self.at()?)
    }

    /// Any container of it, by its id.
    pub fn find(&self, id: &str) -> Option<(usize, usize)> {
        let at = |p: &Project| p.boxes.iter().position(|c| c.id == id);
        self.projects.iter().enumerate().find_map(|(i, p)| Some((i, at(p)?)))
    }

    /// What it is called among its own.
    pub fn short(&self, id: &str) -> Option<SharedString> {
        let (p, b) = self.find(id)?;
        Some(self.shorts[p][b].clone())
    }

    /// How a container is shown: on its way, if berth is doing something to it.
    pub fn state(&self, c: &Container) -> State {
        match self.doing.get(&c.id) {
            Some(Phase::Starting | Phase::Stopping | Phase::Deleting) => State::Moving,
            _ => c.state,
        }
    }

    pub fn used(&self, p: &Project) -> u64 {
        p.boxes.iter().filter(|c| c.up()).filter_map(|c| self.uses.get(&c.id)).map(|u| u.memory).sum()
    }

    /// How a container's boxes are drawn before its own figures have come.
    pub fn known(&self, id: &str) -> bool {
        !self.measured || self.uses.get(id).is_some_and(|u| u.memory > 0)
    }

    pub fn used_in_all(&self) -> u64 {
        self.projects.iter().map(|p| self.used(p)).sum()
    }
}

pub struct Line {
    pub at: i64,
    /// Its container's place in the project.
    pub who: usize,
    pub when: SharedString,
    pub text: SharedString,
    pub trouble: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Projects,
    Boxes,
}

/// What the threads tell the window.
pub enum Wire {
    News(String, News),
    /// Of which reading of the logs, which container, and what.
    Said(u64, usize, Said),
    /// How far a job is.
    Step(u64, Step),
    Details(String, Vec<Details>),
    /// The reading of a computer's disk is over.
    StoresRead(String),
    Stores(String, Result<Stores, String>),
    /// What was deleted from the disk, and why the rest was not.
    Gone(String, Kind, Vec<String>, Vec<(String, String)>),
    /// So many volumes copied, the folder they are in, and what went wrong.
    Copied(usize, String, Option<String>),
    /// How far the fetching of images is.
    Fetch(u64, crate::pull::Word),
    /// The units of a computer; none, if it did not say.
    Units(String, Option<Vec<crate::quadlet::Unit>>),
    /// A unit's file was written, and what was said to that; or why not.
    Saved(String, String, Result<Option<String>, String>),
    /// What an image says that a container of it wants.
    Wants(u64, Result<crate::run_image::Wants, String>),
    /// A new container runs, by its id; or why not.
    Ran(u64, Result<String, String>),
    /// It ended as soon as it had begun: its computer, its id, and with which error.
    EndedAtOnce(String, String, i32),
    /// The files of a computer from which images can be built; none, if it did not say.
    Recipes(String, Option<Vec<crate::build_image::Recipe>>),
    /// Lines that a build says.
    Building(u64, Vec<String>),
    Built(u64, crate::build_sheet::Done),
    /// What berth itself uses.
    Own(own::Look),
    /// How long a computer's Podman took for an answer.
    Ping(String, Option<Duration>),
}

struct Texts {
    log_box: Entity<InputState>,
    add_box: Entity<InputState>,
    settings_box: Entity<InputState>,
    detail_box: Entity<InputState>,
    shelf_box: Entity<InputState>,
    subs: Vec<Subscription>,
}

pub struct Berth {
    /// In the tray, without a window.
    pub away: bool,
    pub prefs: Prefs,
    pub seen: Seen,
    pub files: Files,
    pub page: Page,
    /// The chosen container is open beside the list.
    pub drawer: bool,
    pub drawer_shown: Presence,
    pub tab: Tab,
    pub graph: Graph,
    /// Minutes.
    pub range: i64,
    /// The stretch of the graph whose logs are shown, in milliseconds since 1970.
    pub span: Option<(i64, i64)>,
    pub drawn_from: Option<i64>,
    pub reveal: HashSet<String>,
    pub drawer_scroll: ScrollHandle,

    pub jobs: HashMap<u64, Job>,
    pub last_job: u64,
    pub ask: Option<Ask>,
    pub ask_shown: Presence,
    pub notice: Option<Notice>,
    pub last_notice: u64,
    pub terminals: Vec<(&'static str, &'static str)>,
    pub fetch: Option<crate::fetch::Fetch>,
    pub fetch_shown: Presence,
    pub last_fetch: u64,
    /// A unit's file that is being changed.
    pub edit: Option<crate::units::Edit>,
    pub edit_shown: Presence,
    /// A new container that is being described.
    pub run: Option<crate::run_sheet::RunSheet>,
    pub run_shown: Presence,
    pub last_run: u64,
    pub awaited: Option<crate::run_sheet::Awaited>,
    /// An image that is being built, or will be.
    pub build: Option<crate::build_sheet::Build>,
    pub build_shown: Presence,
    pub build_card_shown: Presence,
    pub last_build: u64,
    /// The sheet went by itself: the keys go back to the list.
    pub unwritten: bool,
    pub demo_units: HashMap<String, Vec<crate::quadlet::Unit>>,

    /// Images or volumes that were chosen, by id or name.
    pub picked: HashSet<String>,
    pub shelf_at: usize,
    /// The image at the cursor, by a name or its id, while a command is looked for.
    pub image_at: Option<String>,
    pub shelf_box: Entity<InputState>,
    pub shelf_list: UniformListScrollHandle,
    /// What is being done to the disk, in words.
    pub busy: Option<SharedString>,

    /// What the settings could not be read or kept for.
    pub trouble: Option<String>,
    pub sites: Vec<Site>,
    pub at: usize,
    pub pane: Pane,
    pub focus: FocusHandle,
    pub wire: Sender<Wire>,

    logs: Option<Logs>,
    /// Which reading of the logs is on: lines of an older one that still come are dropped.
    pub reading: u64,
    /// What the logs are of: the containers, and when each was started.
    log_of: Vec<(String, i64)>,
    log_span: Option<(i64, i64)>,
    /// The next line begins them anew; until then the old ones stay on screen.
    pub anew: bool,
    pub lines: VecDeque<Line>,
    pub shown: Vec<usize>,
    /// Of what is shown, the longest line.
    pub longest: Option<usize>,
    /// The same in small, for the scroll bar.
    pub marks: Rc<[Mark]>,
    /// So many lines came below while older ones were read.
    pub unread: usize,
    /// What was being read when the logs were read again.
    pub hold: Option<Hold>,
    /// The logs have the whole window.
    pub full: bool,
    /// The names over the logs, and the last one that was brought into view, with its project.
    pub names_scroll: ScrollHandle,
    pub named: Rc<RefCell<(String, Option<usize>)>>,
    /// Where the thumb of the scroll bar is held, from its top.
    pub held: Option<f32>,
    /// Where the upper edge of the logs is held, from that edge, and where the logs are.
    pub edge: Option<f32>,
    pub log_place: Rc<Cell<Bounds<Pixels>>>,
    /// The pointer is on the scroll bar.
    pub rail_lit: bool,
    pub only: Option<usize>,
    pub query: String,
    pub log_box: Entity<InputState>,
    pub log_list: UniformListScrollHandle,
    zone: jiff::tz::TimeZone,

    /// How far the deck is slid, for which choice it did so last, and whether it glides there.
    pub slide: f32,
    pub slid_for: Option<(usize, String, usize, bool)>,
    pub glide: bool,
    pub side_scroll: ScrollHandle,
    /// What was last found to be under the strips of projects and of containers.
    pub side_foot: Rc<Cell<Foot>>,
    pub rows_foot: Rc<Cell<Foot>>,
    /// The containers are beside an open one, as a list or a strip.
    pub beside: bool,
    pub open_scroll: ScrollHandle,
    pub rows_scroll: ScrollHandle,

    pub finder: Option<Finder>,
    pub finder_shown: Presence,
    pub settings: Option<Section>,
    pub settings_last: Section,
    pub settings_shown: Presence,
    pub settings_scroll: ScrollHandle,
    pub add_box: Entity<InputState>,
    pub settings_box: Entity<InputState>,
    /// How many settings the search found.
    pub settings_found: usize,
    pub own: Own,
    /// Searches the settings of the open container.
    pub detail_box: Entity<InputState>,

    /// Without threads or files: the tests bring the news themselves.
    pub still: bool,
    /// The demo's containers that are not as they were made, and those that are gone.
    pub demo_state: HashMap<String, State>,
    pub demo_gone: HashSet<String>,
    /// Those that were run from an image, and on which computer.
    pub demo_new: Vec<(String, Container)>,
    /// The images of those that were made anew.
    pub demo_images: HashMap<String, String>,
    /// How long the demo's containers take for each step; none in tests.
    pub demo_pace: Duration,
    _subs: Vec<Subscription>,
    _ears: Option<Task<()>>,
}

impl Berth {
    pub fn new(files: Files, still: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (prefs, trouble) = files.prefs();
        let seen = files.seen();
        let (wire, ears) = async_channel::unbounded::<Wire>();
        let Texts { log_box, add_box, settings_box, detail_box, shelf_box, subs } = Self::texts(window, cx);
        let ears = cx.spawn(async move |this, cx| {
            while let Ok(first) = ears.recv().await {
                // Logs come in thousands: they are taken together, and drawn once.
                let mut heard = vec![first];
                while heard.len() < 4000
                    && let Ok(more) = ears.try_recv()
                {
                    heard.push(more);
                }
                if this.update(cx, |this, cx| this.hear(heard, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(Duration::from_millis(12)).await;
            }
        });
        let mut this = Berth {
            away: false,
            sites: vec![Site::new(String::new(), &seen)],
            at: 0,
            pane: Pane::Projects,
            focus: cx.focus_handle(),
            wire,
            logs: None,
            reading: 0,
            log_of: Vec::new(),
            log_span: None,
            page: Page::Projects,
            drawer: false,
            drawer_shown: Presence::default(),
            tab: Tab::Logs,
            graph: Graph::Processor,
            range: 15,
            span: None,
            drawn_from: None,
            reveal: HashSet::new(),
            drawer_scroll: ScrollHandle::new(),
            jobs: HashMap::new(),
            last_job: 0,
            ask: None,
            ask_shown: Presence::default(),
            notice: None,
            last_notice: 0,
            terminals: crate::away::terminals(),
            fetch: None,
            fetch_shown: Presence::default(),
            last_fetch: 0,
            picked: HashSet::new(),
            shelf_at: 0,
            image_at: None,
            shelf_box,
            shelf_list: UniformListScrollHandle::new(),
            busy: None,
            demo_state: HashMap::new(),
            demo_gone: HashSet::new(),
            demo_new: Vec::new(),
            demo_images: HashMap::new(),
            demo_pace: Duration::ZERO,
            anew: false,
            lines: VecDeque::new(),
            shown: Vec::new(),
            longest: None,
            only: None,
            query: String::new(),
            log_box,
            log_list: UniformListScrollHandle::new(),
            marks: Rc::default(),
            unread: 0,
            hold: None,
            full: false,
            names_scroll: ScrollHandle::new(),
            named: Rc::default(),
            held: None,
            edge: None,
            log_place: Rc::default(),
            rail_lit: false,
            zone: jiff::tz::TimeZone::system(),
            slide: 0.,
            slid_for: None,
            glide: false,
            side_scroll: ScrollHandle::new(),
            side_foot: Rc::default(),
            rows_foot: Rc::default(),
            beside: false,
            open_scroll: ScrollHandle::new(),
            rows_scroll: ScrollHandle::new(),
            finder: None,
            finder_shown: Presence::default(),
            settings: None,
            settings_last: Section::Appearance,
            settings_shown: Presence::default(),
            settings_scroll: ScrollHandle::new(),
            add_box,
            settings_box,
            settings_found: 0,
            edit: None,
            run: None,
            run_shown: Default::default(),
            last_run: 0,
            awaited: None,
            build: None,
            build_shown: Default::default(),
            build_card_shown: Default::default(),
            last_build: 0,
            edit_shown: Presence::default(),
            unwritten: false,
            demo_units: HashMap::new(),
            own: Own::default(),
            detail_box,
            still,
            _subs: subs,
            _ears: Some(ears),
            prefs,
            seen,
            files,
            trouble: trouble.map(|t| format!("settings.toml could not be read: {t}")),
        };
        this.match_sites();
        if let Some(i) = this.sites.iter().position(|s| s.key == this.seen.computer) {
            this.at = i;
        }
        this.dress(window, cx);
        this.link(cx);
        this
    }

    /// The boxes to write in. They belong to one window.
    fn texts(window: &mut Window, cx: &mut Context<Self>) -> Texts {
        let log_box = cx.new(|cx| InputState::new(window, cx).placeholder("Search logs"));
        let add_box = cx.new(|cx| InputState::new(window, cx).placeholder("Name, as you type it after ssh"));
        let settings_box = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let detail_box = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let shelf_box = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subs = vec![
            cx.subscribe_in(&log_box, window, |this, state, e: &InputEvent, window, cx| match e {
                InputEvent::Change => {
                    this.query = state.read(cx).value().to_lowercase();
                    this.sift();
                    this.follow_logs();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => window.focus(&this.focus.clone(), cx),
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }),
            cx.subscribe_in(&shelf_box, window, |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::Change => {
                    this.shelf_at = 0;
                    this.shelf_list.scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => window.focus(&this.focus.clone(), cx),
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }),
            cx.subscribe_in(&settings_box, window, |this, _, e: &InputEvent, _, cx| match e {
                InputEvent::Change => {
                    this.settings_scroll.set_offset(Default::default());
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {}
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }),
            cx.subscribe_in(&detail_box, window, |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::Change => {
                    this.drawer_scroll.set_offset(Default::default());
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => window.focus(&this.focus.clone(), cx),
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }),
            cx.subscribe_in(&add_box, window, |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::PressEnter { .. } => this.add_computer(window, cx),
                _ => cx.notify(),
            }),
            cx.observe_window_appearance(window, |this, window, cx| this.dress(window, cx)),
        ];
        Texts { log_box, add_box, settings_box, detail_box, shelf_box, subs }
    }

    // ---- with and without a window -----------------------------------------------------------------

    /// How large the window is, for the next one.
    pub fn keep_window(&mut self, window: &Window) {
        let of = window.window_bounds();
        let full = !matches!(of, gpui_kit::WindowBounds::Windowed(_));
        let size = of.get_bounds().size;
        let (w, h) = crate::chrome::without_frame((size.width.into(), size.height.into()));
        self.seen.window = Some((w, h, full));
        self.keep_seen();
    }

    /// Into the tray: the links stay, but nothing is read that only a window shows.
    pub fn goes_away(&mut self, cx: &mut Context<Self>) {
        self.away = true;
        self.keep_edit(cx);
        self.keep_run(cx);
        self.keep_build(cx);
        (self.finder, self.ask, self.notice, self.settings) = (None, None, None, None);
        self.link(cx);
    }

    /// Out of it, with a new window.
    pub fn comes_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.away = false;
        let t = Self::texts(window, cx);
        (self.log_box, self.add_box, self.shelf_box) = (t.log_box, t.add_box, t.shelf_box);
        (self.settings_box, self.detail_box, self._subs) = (t.settings_box, t.detail_box, t.subs);
        self.query.clear();
        self.sift();
        self.own.new_window();
        self.edit_again(window, cx);
        self.run_again(window, cx);
        self.build_again(window, cx);
        self.dress(window, cx);
        self.link(cx);
    }

    /// How many containers run on each computer, and of how many, for the tray.
    pub fn in_short(&self) -> Vec<String> {
        let say = |s: &Site| {
            let all = || s.projects.iter().flat_map(|p| &p.boxes);
            let what = match s.link {
                Link::Off => return None,
                Link::Waiting => "connecting".into(),
                Link::Lost(_) => "not connected".into(),
                Link::Up => format!("{}/{}", all().filter(|c| c.up()).count(), all().count()),
            };
            Some(format!("{}: {what}", s.name()))
        };
        self.sites.iter().filter_map(say).collect()
    }

    // ---- computers ------------------------------------------------------------------------------

    /// A site for this computer and for each in the settings.
    pub fn match_sites(&mut self) {
        let now = self.sites.get(self.at).map(|s| s.key.clone()).unwrap_or_default();
        self.sites.retain(|s| s.here() || self.prefs.computers.iter().any(|c| c.ssh == s.key));
        for c in &self.prefs.computers {
            if !self.sites.iter().any(|s| s.key == c.ssh) {
                self.sites.push(Site::new(c.ssh.clone(), &self.seen));
            }
        }
        self.at = self.sites.iter().position(|s| s.key == now).unwrap_or(0);
    }

    /// Links what should be linked, and reads the figures of the computer that is looked at.
    pub fn link(&mut self, cx: &mut Context<Self>) {
        for (i, s) in self.sites.iter_mut().enumerate() {
            let wanted = i == self.at || s.here() || self.prefs.computers.iter().any(|c| c.ssh == s.key && c.connect);
            // The demo's computers are linked once, by what they are told.
            let told = self.still && s.link != Link::Off;
            if wanted && s.machine.is_none() && !told {
                s.link = Link::Waiting;
                s.measured = false;
                if !self.still {
                    let (wire, key) = (self.wire.clone(), s.key.clone());
                    let place = if s.here() { Place::Here } else { Place::Ssh(s.key.clone()) };
                    let tell = Arc::new(move |n| {
                        let _ = wire.try_send(Wire::News(key.clone(), n));
                    });
                    s.machine = Some(Machine::link(place, self.prefs.every, tell));
                }
            } else if !wanted && s.machine.is_some() {
                s.machine = None;
                s.link = Link::Off;
            }
            if let Some(m) = &s.machine {
                m.want_figures(i == self.at && !self.away, self.prefs.every);
            }
        }
        self.read_logs(cx);
    }

    pub fn site(&self) -> &Site {
        &self.sites[self.at]
    }

    pub fn go_to(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.sites.len() || i == self.at {
            return;
        }
        self.at = i;
        self.seen.computer = self.sites[i].key.clone();
        self.only = None;
        self.picked.clear();
        self.shelf_at = 0;
        self.keep_seen();
        self.follow_box();
        self.aim();
        self.link(cx);
        self.look_closely();
        self.read_stores(false);
        cx.notify();
    }

    pub fn add_computer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.add_box.read(cx).value().trim().trim_start_matches("ssh ").to_owned();
        if !crate::prefs::valid_host(&name) || self.prefs.computers.iter().any(|c| c.ssh == name) {
            return;
        }
        self.add_box.update(cx, |b, cx| b.set_value("", window, cx));
        self.change(cx, |p| p.computers.push(Computer { ssh: name, connect: true }));
    }

    // ---- choices --------------------------------------------------------------------------------

    /// Changes a setting, keeps it, and does what follows from it.
    pub fn change(&mut self, cx: &mut Context<Self>, how: impl FnOnce(&mut Prefs)) {
        let was = self.prefs.clone();
        how(&mut self.prefs);
        if self.prefs == was {
            return;
        }
        self.trouble = self.files.keep_prefs(&self.prefs).err().map(|e| format!("The settings could not be kept: {e}"));
        if self.prefs.computers != was.computers {
            self.match_sites();
        }
        if self.prefs.lines != was.lines {
            self.log_of.clear();
        }
        self.link(cx);
        self.dressed(cx.window_appearance(), cx);
        if self.prefs.tray != was.tray {
            // It reads the settings itself, once they are free.
            cx.defer(crate::home::sync);
        }
        cx.notify();
    }

    /// The text one size larger or smaller, or as it was made (0).
    pub fn resize(&mut self, by: i8, cx: &mut Context<Self>) {
        let now = self.prefs.text;
        let to = match by {
            0 => Some(100),
            1.. => TEXTS.iter().map(|t| t.0).find(|t| *t > now),
            _ => TEXTS.iter().rev().map(|t| t.0).find(|t| *t < now),
        };
        let more = match to {
            Some(t) => {
                self.change(cx, |p| p.text = t);
                String::new()
            }
            None if by > 0 => "It does not get larger".into(),
            None => "It does not get smaller".into(),
        };
        self.say(format!("Text {}%", self.prefs.text), more, false, None, cx);
    }

    fn dress(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.dressed(window.appearance(), cx);
        cx.notify();
    }

    fn dressed(&mut self, system: WindowAppearance, cx: &mut Context<Self>) {
        let dark = match self.prefs.mode {
            Mode::System => matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark),
            Mode::Dark => true,
            Mode::Light => false,
        };
        cx.set_reduce_motion(self.prefs.motion == Motion::Off);
        theme::apply(cx, &self.prefs, dark);
    }

    pub fn keep_seen(&self) {
        let _ = self.files.keep_seen(&self.seen);
    }

    // ---- news -----------------------------------------------------------------------------------

    pub fn hear(&mut self, all: Vec<Wire>, cx: &mut Context<Self>) {
        let mut said = false;
        let mut news = false;
        let (mut came, mut went) = (0, 0);
        for w in all {
            match w {
                Wire::News(key, n) => {
                    news |= self.sites.iter().position(|s| s.key == key).is_some_and(|i| self.news(i, n));
                }
                Wire::Said(reading, who, line) if reading == self.reading => {
                    if std::mem::take(&mut self.anew) {
                        self.lines.clear();
                        if self.hold.is_none() {
                            self.unread = 0;
                        }
                    }
                    // What is read again is not new.
                    let known = self.hold.as_ref().is_some_and(|h| line.at <= h.last);
                    let (new, old) = self.line(who, line);
                    came += usize::from(new && !known);
                    went += usize::from(old);
                    said = true;
                }
                Wire::Said(..) => {}
                Wire::Step(job, step) => {
                    self.stepped(job, step, cx);
                    news = true;
                }
                Wire::Details(key, all) => {
                    if let Some(s) = self.sites.iter_mut().find(|s| s.key == key) {
                        s.details.extend(all.into_iter().map(|d| (d.id.clone(), d)));
                        news = true;
                    }
                }
                Wire::Stores(key, stores) => {
                    if let Some(s) = self.sites.iter_mut().find(|s| s.key == key) {
                        if let Ok(new) = &stores {
                            s.know(&new.images);
                        }
                        let was = s.stores.take();
                        s.stores = Some(stores.map(|new| match was {
                            Some(Ok(was)) => new.sized_as(was),
                            _ => new,
                        }));
                        news = true;
                    }
                    self.images_came(cx);
                }
                Wire::StoresRead(key) => {
                    if let Some(i) = self.sites.iter().position(|s| s.key == key) {
                        self.sites[i].stores_reading = false;
                        if std::mem::take(&mut self.sites[i].stores_again) && i == self.at {
                            self.read_stores(true);
                        }
                    }
                }
                Wire::Gone(key, kind, gone, left) => {
                    self.went(&key, kind, gone, left, cx);
                    news = true;
                }
                Wire::Copied(n, folder, trouble) => {
                    self.copied(n, &folder, trouble, cx);
                    news = true;
                }
                Wire::Fetch(nth, word) => self.fetched(nth, word, cx),
                Wire::Units(key, got) => {
                    self.units_came(&key, got);
                    news = true;
                }
                Wire::Saved(key, path, done) => {
                    self.saved(&key, &path, done, cx);
                    news = true;
                }
                Wire::Wants(nth, got) => self.wanted(nth, got, cx),
                Wire::Ran(nth, done) => self.ran(nth, done, cx),
                Wire::EndedAtOnce(key, id, code) => self.ended_at_once(&key, &id, code, cx),
                Wire::Recipes(key, got) => self.recipes_came(&key, got, cx),
                Wire::Building(nth, lines) => self.building(nth, lines, cx),
                Wire::Built(nth, done) => self.built(nth, done, cx),
                Wire::Own(look) => {
                    self.own.take(look);
                    if self.own.watched {
                        self.ping();
                        cx.notify();
                    }
                }
                Wire::Ping(key, took) => {
                    self.own.asked.remove(&key);
                    self.own.pings.insert(key, took);
                }
            }
        }
        if said {
            let end = self.log_list.is_scrolled_to_end().unwrap_or(true);
            self.sift();
            if self.hold_logs() {
                self.unread += came;
            } else if end {
                self.follow_logs();
            } else {
                self.unread = (self.unread + came).min(self.shown.len());
                self.stay(went);
            }
        }
        if news {
            self.meet(cx);
            self.follow_box();
            self.aim();
            self.read_logs(cx);
            self.look_closely();
            crate::home::tell(self.in_short(), cx);
        }
        if news || said {
            cx.notify();
        }
    }

    // ---- berth itself ---------------------------------------------------------------------------

    /// Begins to read what berth itself uses.
    pub fn read_itself(&mut self) {
        let wire = self.wire.clone();
        self.own.looked_at = Some(own::read(move |l| wire.try_send(Wire::Own(l)).is_ok()));
    }

    /// Reads it often only while it is on screen.
    fn watch_itself(&mut self, cx: &App) {
        let on = self.settings.is_some_and(|s| s == Section::Usage || !self.settings_box.read(cx).value().is_empty());
        if self.own.watched != on {
            self.own.watched = on;
            if let Some(to) = &self.own.looked_at {
                let _ = to.send(on);
            }
        }
    }

    /// Asks each connected Podman whether it is there, and takes the time.
    fn ping(&mut self) {
        for s in &self.sites {
            let socket = s.machine.as_ref().and_then(Machine::socket).filter(|_| s.link == Link::Up);
            let Some(socket) = socket else {
                self.own.pings.remove(&s.key);
                continue;
            };
            // One at a time: a slow line is not made slower.
            if self.own.asked.insert(s.key.clone()) {
                let (wire, key) = (self.wire.clone(), s.key.clone());
                std::thread::spawn(move || {
                    let begun = Instant::now();
                    let patience = Some(Duration::from_secs(5));
                    let answer = podman::http::ask(&socket, "/_ping", patience).and_then(|a| a.answer());
                    let _ = wire.try_send(Wire::Ping(key, answer.ok().map(|_| begun.elapsed())));
                });
            }
        }
    }

    /// Whether anything on screen may have changed.
    fn news(&mut self, i: usize, n: News) -> bool {
        let looked_at = i == self.at;
        let s = &mut self.sites[i];
        match n {
            News::Found { home } => {
                s.link = Link::Up;
                s.home = home;
                s.measured = false;
                self.read_units(i);
                true
            }
            News::Lost(why) => {
                s.link = Link::Lost(why);
                true
            }
            News::Room(r) => {
                // To a tenth of a GB, as it is written: less is no news.
                let same = |a: Room, b: Room| a.free / 107_374_182 == b.free / 107_374_182 && a.memory == b.memory;
                let new = s.room.is_none_or(|was| !same(was, r));
                if new {
                    s.room = Some(r);
                }
                new && looked_at
            }
            News::Listing { all, empty } => {
                self.listing(i, all, empty);
                if !self.sites[i].units.is_empty() {
                    self.read_units(i);
                }
                // Another container may use what was free, or have left what it used.
                if looked_at {
                    self.read_stores(true);
                }
                true
            }
            News::Figures(f) => {
                self.figures(i, f);
                // With nothing running there is nothing to draw.
                looked_at && self.sites[i].projects.iter().any(Project::live)
            }
        }
    }

    fn listing(&mut self, i: usize, all: Vec<Container>, empty: Vec<String>) {
        self.sites[i].listed = (all, empty);
        self.arrange(i);
    }

    /// Puts together what Podman lists and what systemd could start.
    pub fn arrange(&mut self, i: usize) {
        let s = &mut self.sites[i];
        let (mut all, empty) = s.listed.clone();
        all.extend(crate::quadlet::missing(&s.units, &all));
        s.carry_over(&all);
        let remembered = self.seen.memory.entry(s.key.clone()).or_default();
        remembered.retain(|name, _| all.iter().any(|c| c.name == *name));
        s.uses.retain(|id, _| all.iter().any(|c| c.id == *id));
        for c in &all {
            let u = s.uses.entry(c.id.clone()).or_default();
            let last = remembered.get(&c.name).copied().unwrap_or(0);
            if !c.up() {
                // The next time it runs its boxes come down again.
                *u = Use { boxed: last, past: std::mem::take(&mut u.past), ..Use::default() };
            } else if u.boxed == 0 && !s.measured {
                // It takes its old room until the first figures come, a moment later.
                u.boxed = last;
            }
        }
        s.details.retain(|id, _| all.iter().any(|c| c.id == *id));
        let folders = self.seen.folders.entry(s.key.clone()).or_default();
        for c in &all {
            if let (Some(p), Some(f)) = (&c.project, &c.folder) {
                folders.insert(p.clone(), f.clone());
            }
        }
        s.empty = empty;
        s.projects = projects::group(all, &s.home);
        // Large containers first, so that a stack rests on them; the rest by name.
        for p in &mut s.projects {
            p.boxes.sort_by_key(|c| std::cmp::Reverse(remembered.get(&c.name).copied().unwrap_or(0) >> 25));
        }
        s.shorts = s.projects.iter().map(|p| p.shorts().into_iter().map(SharedString::from).collect()).collect();
        for p in &s.projects {
            if !self.seen.colours.contains_key(&p.name) {
                let least = (0..theme::COLOURS)
                    .min_by_key(|c| self.seen.colours.values().filter(|v| *v == c).count())
                    .unwrap_or(0);
                self.seen.colours.insert(p.name.clone(), least);
            }
        }
        if s.at().is_none() {
            s.project = s.projects.first().map(|p| p.name.clone());
        }
        let ids: Vec<&String> = s.current().map(|p| p.boxes.iter().map(|c| &c.id).collect()).unwrap_or_default();
        if s.row.as_ref().is_none_or(|r| !ids.contains(&r)) {
            s.row = ids.first().map(|r| (*r).clone());
        }
        self.keep_seen();
    }

    fn figures(&mut self, i: usize, all: Vec<Sample>) {
        let s = &mut self.sites[i];
        let first = !std::mem::replace(&mut s.measured, true);
        let names: HashMap<&str, &str> =
            s.projects.iter().flat_map(|p| &p.boxes).map(|c| (c.id.as_str(), c.name.as_str())).collect();
        let remembered = self.seen.memory.entry(s.key.clone()).or_default();
        let mut keep = false;
        for f in all {
            let Some(name) = names.get(f.id.as_str()) else { continue };
            let u = s.uses.entry(f.id.clone()).or_default();
            let new = u.memory == 0;
            u.memory = f.memory;
            if new || u.boxed.abs_diff(f.memory) > 20 << 20 {
                u.boxed = f.memory;
            }
            if let Some(was) = &u.last
                && f.at > was.at
                && f.cpu >= was.cpu
            {
                let took = (f.at - was.at) as f64;
                let v = (f.cpu - was.cpu) as f64 / took * 100.;
                let rate = |now: u64, was: u64| (now.saturating_sub(was) as f64 / took * 1e9) as f32;
                let at = (f.at / 1_000_000) as i64;
                u.past.push_back(Point {
                    at,
                    cpu: v as f32,
                    memory: f.memory,
                    came: rate(f.came, was.came),
                    went: rate(f.went, was.went),
                });
                while u.past.front().is_some_and(|p| p.at < at - PAST) {
                    u.past.pop_front();
                }
                u.cpu = Some(v as f32);
                if u.trace.len() == TRACE {
                    u.trace.pop_front();
                }
                u.trace.push_back(v as f32);
            }
            // What was running before berth looked just stands there; what starts now comes down.
            let n = deck::boxes(u.boxed, 32);
            if u.down.len() > n {
                u.down.truncate(n);
            } else if !first && u.down.len() < n {
                u.down.extend(deck::set_down(n - u.down.len(), Instant::now()));
            } else if first {
                let long_ago = Instant::now().checked_sub(Duration::from_secs(5)).unwrap_or_else(Instant::now);
                u.down.resize(n, long_ago);
            }
            let was = remembered.get(*name).copied().unwrap_or(0);
            if was.abs_diff(f.memory) > 48 << 20 || was == 0 {
                remembered.insert((*name).to_owned(), f.memory);
                keep = true;
            }
            u.last = Some(f);
        }
        if keep {
            if first {
                let top = s.current().and_then(|p| p.boxes.first()).map(|c| c.id.clone());
                for p in &mut s.projects {
                    p.boxes.sort_by_key(|c| std::cmp::Reverse(remembered.get(&c.name).copied().unwrap_or(0) >> 25));
                }
                s.shorts =
                    s.projects.iter().map(|p| p.shorts().into_iter().map(SharedString::from).collect()).collect();
                if s.row == top {
                    s.row = s.current().and_then(|p| p.boxes.first()).map(|c| c.id.clone());
                }
            }
            self.keep_seen();
        }
    }

    // ---- logs -----------------------------------------------------------------------------------

    /// Reads the logs of the project that is looked at, if that is not what is being read.
    pub fn read_logs(&mut self, _: &mut Context<Self>) {
        let s = &self.sites[self.at];
        let of: Vec<(String, i64)> =
            s.current().map(|p| p.boxes.iter().map(|c| (c.id.clone(), when(c))).collect()).unwrap_or_default();
        let socket = s.machine.as_ref().and_then(Machine::socket);
        let on = !self.away && (self.still || (s.link == Link::Up && socket.is_some()));
        if !on {
            // The link broke: what was read stays, and is read anew when it is back.
            self.logs = None;
            self.log_of.clear();
            return;
        }
        if of == self.log_of && self.span == self.log_span {
            return;
        }
        let same = of.iter().map(|x| &x.0).eq(self.log_of.iter().map(|x| &x.0));
        if same && !of.is_empty() && self.still {
            // The demo has written all it has.
            (self.log_of, self.log_span) = (of, self.span);
            return;
        }
        // One of them started again: whoever reads older lines is not taken away from them.
        self.hold = if same && self.span == self.log_span { self.held_logs() } else { None };
        if !same {
            // Another project's lines are not left standing under this one's name.
            self.lines.clear();
            self.shown.clear();
        }
        self.reading += 1;
        self.anew = true;
        self.logs = None;
        if self.only.is_some_and(|o| o >= of.len()) {
            self.only = None;
        }
        self.log_span = self.span;
        if let Some((from, to)) = self.span.filter(|_| !self.still) {
            // Nothing may have been written then: the old lines do not stay for it.
            self.lines.clear();
            self.shown.clear();
            let of = self.only.and_then(|o| of.get(o)).map(|o| o.0.clone());
            if let Some((socket, id)) = socket.zip(of) {
                let (wire, reading, who) = (self.wire.clone(), self.reading, self.only.unwrap_or(0));
                self.logs = Some(Logs::between(&socket, &id, from, to, move |said| {
                    let _ = wire.try_send(Wire::Said(reading, who, said));
                }));
            }
        } else if let Some(socket) = socket.filter(|_| !self.still) {
            let mut ids: Vec<String> = of.iter().map(|o| o.0.clone()).collect();
            let (wire, reading) = (self.wire.clone(), self.reading);
            // Those that only systemd knows have their last words in its journal.
            for (who, id) in ids.iter_mut().enumerate() {
                let Some(unit) = crate::quadlet::unit_in(id).map(str::to_owned) else { continue };
                let (wire, key, last) = (wire.clone(), s.key.clone(), self.prefs.lines);
                std::thread::spawn(move || {
                    for said in crate::quadlet::journal(&key, &unit, last.min(300)).unwrap_or_default() {
                        let _ = wire.try_send(Wire::Said(reading, who, said));
                    }
                });
                id.clear();
            }
            self.logs = Some(Logs::follow(&socket, &ids, self.prefs.lines, move |who, said| {
                let _ = wire.try_send(Wire::Said(reading, who, said));
            }));
        }
        self.log_of = of;
        if self.still {
            self.demo_logs();
        }
        if self.hold.is_none() {
            self.follow_logs();
        }
    }

    /// Takes in a line. Whether it is one of those that are shown, and whether the oldest, which
    /// made way for it, was.
    pub fn line(&mut self, who: usize, said: Said) -> (bool, bool) {
        let today = jiff::Timestamp::now().to_zoned_datetime(self.zone.clone()).date();
        let line = Line {
            at: said.at,
            who,
            when: words::clock(said.at, &self.zone, today).into(),
            trouble: words::trouble(&said.text),
            text: said.text.into(),
        };
        // Mostly the newest; but each container is read by itself, and their old lines mix.
        let i = self.lines.partition_point(|l| l.at <= line.at);
        let new = self.fits(&line);
        self.lines.insert(i, line);
        let old = if self.lines.len() > LINES { self.lines.pop_front() } else { None };
        (new, old.is_some_and(|l| self.fits(&l)))
    }

    /// Whether a line is of those that were asked for.
    fn fits(&self, l: &Line) -> bool {
        self.only.is_none_or(|o| l.who == o)
            && self.span.is_none_or(|(a, b)| (a..=b).contains(&l.at))
            && (self.query.is_empty() || l.text.to_lowercase().contains(&self.query))
    }

    /// Chooses the lines to show.
    pub fn sift(&mut self) {
        self.shown = (0..self.lines.len()).filter(|i| self.fits(&self.lines[*i])).collect();
        self.longest = (0..self.shown.len()).max_by_key(|i| self.lines[self.shown[*i]].text.len());
        self.marks = self.shown.iter().map(|i| Mark::of(&self.lines[*i])).collect();
    }

    // ---- the open container ---------------------------------------------------------------------

    pub fn open_box(&mut self, cx: &mut Context<Self>) {
        if self.row().is_some() {
            self.drawer = true;
            self.pane = Pane::Boxes;
            self.follow_box();
            self.look_closely();
            self.show_only(self.only, cx);
            self.show_row();
        }
    }

    pub fn close_box(&mut self, cx: &mut Context<Self>) {
        self.drawer = false;
        self.only = None;
        self.reveal.clear();
        self.set_span(None, cx);
        self.show_only(None, cx);
        self.show_row();
    }

    /// The list has another height when a container opens or closes: the chosen one stays in view.
    pub fn show_row(&self) {
        if let Some(row) = self.row() {
            self.rows_scroll.scroll_to_item(row);
        }
    }

    /// The open container is the chosen one, and its logs are its own.
    fn follow_box(&mut self) {
        if !self.drawer {
            return;
        }
        let row = self.row();
        self.drawer = row.is_some();
        if self.only != row {
            self.only = row;
            self.span = None;
            self.reveal.clear();
            self.sift();
            self.follow_logs();
        }
    }

    pub fn set_span(&mut self, span: Option<(i64, i64)>, cx: &mut Context<Self>) {
        self.span = span;
        self.read_logs(cx);
        self.sift();
        self.follow_logs();
        cx.notify();
    }

    /// The stretch of the graph one step earlier or later; the first is the latest tenth of it.
    fn move_span(&mut self, by: i64, cx: &mut Context<Self>) {
        if !self.drawer {
            return;
        }
        let now = jiff::Timestamp::now().as_millisecond();
        let step = self.range * 6000;
        let (from, to) = match self.span {
            Some((a, b)) => (a + by * (b - a), b + by * (b - a)),
            None => (now - step, now),
        };
        // One that is mostly still to come is now.
        if from < now - (to - from) / 2 && to > now - self.range * 60_000 {
            self.set_span(Some((from, to)), cx);
        } else if by > 0 {
            self.set_span(None, cx);
        }
    }

    /// Looks closely at the containers of the project, once for each time one was started.
    pub fn look_closely(&mut self) {
        if !self.drawer {
            return;
        }
        let s = self.site();
        if s.stores.is_none() && !s.stores_asked && s.link == Link::Up {
            // How big its volumes are.
            self.sites[self.at].stores_asked = true;
            self.read_stores(false);
        }
        let s = &mut self.sites[self.at];
        let of: Vec<(String, i64)> =
            s.at().map(|p| s.projects[p].boxes.iter().map(|c| (c.id.clone(), c.started)).collect()).unwrap_or_default();
        if of == s.details_of {
            return;
        }
        if self.still {
            let all = s.current().map(|p| p.boxes.iter().map(crate::demo::details).collect::<Vec<_>>());
            s.details.extend(all.into_iter().flatten().map(|d| (d.id.clone(), d)));
        } else if let Some(socket) = s.machine.as_ref().and_then(Machine::socket) {
            let (wire, key, ids) = (self.wire.clone(), s.key.clone(), of.clone());
            std::thread::spawn(move || {
                let all = ids.iter().filter_map(|(id, _)| crate::act::details(&socket, id).ok()).collect();
                let _ = wire.try_send(Wire::Details(key, all));
            });
        } else {
            return;
        }
        s.details_of = of;
    }

    pub fn show_only(&mut self, who: Option<usize>, cx: &mut Context<Self>) {
        self.only = who;
        self.aim();
        self.sift();
        self.follow_logs();
        cx.notify();
    }

    // ---- choosing -------------------------------------------------------------------------------

    pub fn choose_project(&mut self, name: &str, cx: &mut Context<Self>) {
        let s = &mut self.sites[self.at];
        if s.project.as_deref() != Some(name) {
            s.project = Some(name.to_owned());
            s.row = s.current().and_then(|p| p.boxes.first()).map(|c| c.id.clone());
            self.only = None;
            self.seen.project.insert(s.key.clone(), name.to_owned());
            self.keep_seen();
            self.rows_scroll.scroll_to_item(0);
            self.follow_box();
            self.aim();
            self.read_logs(cx);
            self.look_closely();
        }
        if let Some(i) = self.site().at() {
            self.side_scroll.scroll_to_item(i);
        }
        cx.notify();
    }

    pub fn choose_box(&mut self, id: &str, cx: &mut Context<Self>) {
        let s = &mut self.sites[self.at];
        let Some((project, row)) =
            s.projects.iter().find_map(|p| Some((p.name.clone(), p.boxes.iter().position(|c| c.id == id)?)))
        else {
            return;
        };
        self.choose_project(&project, cx);
        self.sites[self.at].row = Some(id.to_owned());
        self.page = Page::Projects;
        self.follow_box();
        self.read_logs(cx);
        self.pane = Pane::Boxes;
        // Logs of one container are those of the chosen one, wherever they are shown.
        if self.full || (self.only.is_some() && !self.drawer) {
            self.show_only(Some(row), cx);
        }
        self.rows_scroll.scroll_to_item(row);
        cx.notify();
    }

    /// The place of the chosen container in its project.
    pub fn row(&self) -> Option<usize> {
        let s = self.site();
        s.current()?.boxes.iter().position(|c| Some(&c.id) == s.row.as_ref())
    }

    fn step(&mut self, to: impl Fn(usize, usize) -> usize, cx: &mut Context<Self>) {
        if let Page::Store(kind) = self.page {
            let n = self.shelf(kind, cx).len();
            self.shelf_at = to(self.shelf_at, n.max(1)).min(n.saturating_sub(1));
            self.shelf_list.scroll_to_item(self.shelf_at, gpui_kit::ScrollStrategy::Nearest);
            cx.notify();
            return;
        }
        let s = self.site();
        match self.pane {
            Pane::Projects => {
                let n = s.projects.len();
                if n > 0 {
                    let name = s.projects[to(s.at().unwrap_or(0), n).min(n - 1)].name.clone();
                    self.choose_project(&name, cx);
                }
            }
            Pane::Boxes => {
                let now = self.row().unwrap_or(0);
                if let Some(p) = self.site().current().filter(|p| !p.boxes.is_empty()) {
                    let i = to(now, p.boxes.len()).min(p.boxes.len() - 1);
                    let id = p.boxes[i].id.clone();
                    self.choose_box(&id, cx);
                }
            }
        }
    }

    /// Whether letters are being typed into a box, and are not keys.
    fn writing(&self, window: &Window, cx: &App) -> bool {
        self.sheet()
            || [&self.log_box, &self.add_box, &self.shelf_box, &self.settings_box, &self.detail_box]
                .iter()
                .any(|b| b.focus_handle(cx).is_focused(window))
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finder.is_some() {
            self.close_finder(window, cx);
        } else if self.ask.take().is_some() {
        } else if self.edit.is_some() {
            self.leave_unit(window, cx);
            return;
        } else if self.run.is_some() {
            return self.leave_run(window, cx);
        } else if self.sheet() {
            return self.leave_build(window, cx);
        } else if self.settings.is_some() {
            // First what is written, then the settings.
            let empty = self.settings_box.read(cx).value().is_empty();
            if empty && !self.add_box.focus_handle(cx).is_focused(window) {
                return self.close_settings(window, cx);
            }
            self.settings_box.update(cx, |b, cx| b.set_value("", window, cx));
            self.rest(window, cx);
        } else if self.writing(window, cx) {
            let of = self.search_box();
            of.update(cx, |b, cx| b.set_value("", window, cx));
            if of == self.log_box {
                self.query.clear();
                self.sift();
            }
            window.focus(&self.focus.clone(), cx);
        } else if matches!(self.page, Page::Store(_)) {
            if self.picked.is_empty() {
                self.page = Page::Projects;
            }
            self.picked.clear();
        } else if self.fills() {
            self.fill(cx);
        } else if self.span.is_some() {
            self.set_span(None, cx);
        } else if self.drawer {
            self.close_box(cx);
        } else if self.only.is_some() {
            self.show_only(None, cx);
        } else {
            self.pane = Pane::Projects;
        }
        cx.notify();
    }

    pub fn open_settings(&mut self, at: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = Some(at);
        self.settings_last = at;
        self.settings_scroll.set_offset(Default::default());
        self.settings_box.update(cx, |b, cx| b.set_value("", window, cx));
        self.rest(window, cx);
        cx.notify();
    }

    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = None;
        self.rest(window, cx);
        cx.notify();
    }

    /// The keys go where they belong when no other box has them: in the settings to their search.
    pub fn rest(&self, window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.settings.is_some() { self.settings_box.focus_handle(cx) } else { self.focus.clone() };
        window.focus(&to, cx);
    }

    /// The address to open for a container: its first port that a browser can use.
    pub fn link_of(&self, c: &Container) -> Option<String> {
        let s = self.site();
        let port = c.ports.iter().find(|p| c.state == State::Running && words::web(p) && (s.here() || p.open))?;
        Some(words::address(port, (!s.here()).then_some(s.key.as_str())))
    }

    pub fn open_address(&self, address: &str, cx: &mut Context<Self>) {
        let scheme = if address.ends_with("443") { "https" } else { "http" };
        cx.open_url(&format!("{scheme}://{address}"));
    }
}

/// When a container last began, or ended if only its unit is there: then there is something new to read.
fn when(c: &Container) -> i64 {
    if crate::units::only_unit(c) { c.ended } else { c.started }
}

impl Render for Berth {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.see_logs();
        let p = theme::colors(cx);
        let round = chrome::corners(window);
        self.watch_itself(cx);
        let settings = self.settings_layer(&p, window, cx);
        let finder = self.finder_layer(&p, window, cx);
        let ask = self.ask_layer(&p, window, cx);
        let notice = self.notice_layer(&p, cx);
        let fetch = self.fetch_layer(&p, window, cx);
        let build_card = self.build_card(&p, window, cx);
        let run = self.run_layer(&p, window, cx);
        let build = self.build_layer(&p, window, cx);
        let edit = self.edit_layer(&p, window, cx);
        // Under a layer the letters are not the list's.
        let layer = self.settings.is_some() || self.finder.is_some();
        let context = match (self.ask.is_some(), self.writing(window, cx) || layer) {
            (true, _) => "Berth Ask",
            (false, false) => "Berth Keys",
            _ => "Berth",
        };
        div()
            .id("berth")
            .key_context(context)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Down, _, cx| this.step_down(cx)))
            .on_action(cx.listener(|this, _: &Up, _, cx| this.step_up(cx)))
            .on_action(cx.listener(|this, _: &First, _, cx| match this.fills() {
                true => this.show_oldest(cx),
                false => this.step(|_, _| 0, cx),
            }))
            .on_action(cx.listener(|this, _: &Last, _, cx| match this.fills() {
                true => this.show_newest(cx),
                false => this.step(|_, n| n - 1, cx),
            }))
            .on_action(cx.listener(|this, _: &FullLogs, _, cx| this.fill(cx)))
            .on_action(cx.listener(|this, _: &HigherLogs, _, cx| this.step_logs(1., cx)))
            .on_action(cx.listener(|this, _: &LowerLogs, _, cx| this.step_logs(-1., cx)))
            .on_action(cx.listener(|this, _: &UsualLogs, _, cx| this.usual_logs(cx)))
            .on_action(cx.listener(|this, _: &FoldProjects, _, cx| this.fold_projects(cx)))
            .on_action(cx.listener(|this, _: &FoldBoxes, _, cx| this.fold_boxes(cx)))
            .on_action(cx.listener(|this, _: &Oldest, _, cx| {
                if this.on_logs() {
                    this.show_oldest(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Newest, _, cx| {
                if this.on_logs() {
                    this.show_newest(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Left, _, cx| {
                if this.fills() {
                    return this.next_log(-1, cx);
                }
                this.pane = Pane::Projects;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Right, _, cx| {
                if this.fills() {
                    return this.next_log(1, cx);
                }
                this.pane = Pane::Boxes;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Enter, _, cx| {
                if let Page::Store(_) = this.page {
                    this.pick_this(cx);
                } else if this.fills() {
                } else if this.pane == Pane::Projects {
                    this.pane = Pane::Boxes;
                    cx.notify();
                } else {
                    this.open_box(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &StartStop, _, cx| this.start_stop(cx)))
            .on_action(cx.listener(|this, _: &Restart, window, cx| match this.page {
                Page::Store(_) => this.run_this(window, cx),
                Page::Projects => this.do_to_chosen(What::Restart, cx),
            }))
            .on_action(cx.listener(|this, _: &Pause, _, cx| {
                let c = this.site().current().zip(this.row()).map(|(p, r)| p.boxes[r].state);
                match c.filter(|_| this.pane == Pane::Boxes) {
                    Some(State::Paused) => this.do_to_chosen(What::Resume, cx),
                    Some(State::Running) => this.do_to_chosen(What::Pause, cx),
                    _ => {}
                }
            }))
            .on_action(cx.listener(|this, _: &Delete, _, cx| match this.page {
                Page::Store(_) => this.ask_picked(cx),
                Page::Projects => this.do_to_chosen(What::Delete, cx),
            }))
            .on_action(cx.listener(|this, _: &Shell, _, cx| this.shell(cx)))
            .on_action(cx.listener(|this, _: &Folder, _, cx| this.folder(cx)))
            .on_action(cx.listener(|this, _: &Menu, window, cx| this.open_menu(window, cx)))
            .on_action(cx.listener(|this, _: &Undo, window, cx| {
                if let Some((_, go)) = this.notice.as_ref().and_then(|n| n.offer.clone()) {
                    this.notice = None;
                    this.go(go, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Projects, _, cx| this.turn_to(Page::Projects, cx)))
            .on_action(cx.listener(|this, _: &Images, _, cx| this.turn_to(Page::Store(Kind::Images), cx)))
            .on_action(cx.listener(|this, _: &Volumes, _, cx| this.turn_to(Page::Store(Kind::Volumes), cx)))
            .on_action(cx.listener(
                |this, _: &NextTab, _, cx| {
                    if this.fills() { this.next_project(cx) } else { this.next_tab(cx) }
                },
            ))
            .on_action(cx.listener(|this, _: &Pick, _, cx| this.pick_this(cx)))
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy_picked(cx)))
            .on_action(cx.listener(|this, _: &Reveal, _, cx| this.reveal_all(cx)))
            .on_action(cx.listener(|this, _: &Newer, _, cx| this.newer(cx)))
            .on_action(cx.listener(|this, _: &Get, window, cx| this.go(crate::finder::Go::Get, window, cx)))
            .on_action(cx.listener(|this, _: &EditUnit, window, cx| this.edit_unit(window, cx)))
            .on_action(cx.listener(|this, _: &Build, window, cx| this.go(crate::finder::Go::AskBuild, window, cx)))
            .on_action(cx.listener(|this, _: &Submit, _, cx| this.submit(cx)))
            .on_action(|_: &NextField, window, cx| window.focus_next(cx))
            .on_action(|_: &LastField, window, cx| window.focus_prev(cx))
            .on_action(cx.listener(|this, _: &Save, _, cx| this.save_unit(cx)))
            .on_action(cx.listener(|this, _: &Earlier, _, cx| this.move_span(-1, cx)))
            .on_action(cx.listener(|this, _: &Later, _, cx| this.move_span(1, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.turn(-1., cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.turn(1., cx)))
            .on_action(cx.listener(|this, _: &Yes, window, cx| {
                if let Some(a) = this.ask.take() {
                    this.agreed(a.go, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &No, _, cx| {
                this.ask = None;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Back, window, cx| this.back(window, cx)))
            .on_action(cx.listener(|this, _: &Find, window, cx| {
                if this.finder.is_some() { this.close_finder(window, cx) } else { this.open_finder(window, cx) }
            }))
            .on_action(cx.listener(|this, _: &Settings, window, cx| {
                if this.sheet() {
                    return;
                }
                this.close_finder(window, cx);
                match this.settings {
                    Some(_) => this.close_settings(window, cx),
                    None => this.open_settings(this.settings_last, window, cx),
                }
            }))
            .on_action(cx.listener(|this, _: &Shortcuts, window, cx| {
                if !this.sheet() {
                    this.open_settings(Section::Keys, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Search, window, cx| this.search(window, cx)))
            .on_action(cx.listener(|this, _: &NextComputer, _, cx| this.go_to((this.at + 1) % this.sites.len(), cx)))
            .on_action(cx.listener(|this, _: &OpenAddress, _, cx| {
                let c = this.site().current().zip(this.row()).map(|(p, r)| &p.boxes[r]);
                if let Some(a) = c.and_then(|c| this.link_of(c)) {
                    this.open_address(&a, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Larger, _, cx| this.resize(1, cx)))
            .on_action(cx.listener(|this, _: &Smaller, _, cx| this.resize(-1, cx)))
            .on_action(cx.listener(|this, _: &UsualSize, _, cx| this.resize(0, cx)))
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                this.keep_window(window);
                cx.quit();
            }))
            .on_action(|_: &CloseWindow, window, cx| crate::home::close(window, cx))
            .size_full()
            .relative()
            .col()
            .overflow_hidden()
            .bg(p.ground)
            .rounded_tl(round.top_left)
            .rounded_tr(round.top_right)
            .rounded_bl(round.bottom_left)
            .rounded_br(round.bottom_right)
            .font_family(theme::TEXT)
            .font_features(theme::tnum())
            .text(13.5)
            .line_height(theme::u(19.))
            .text_color(p.ink)
            .child(self.bar(&p, window, cx))
            .map(|d| match self.page {
                Page::Projects if self.fills() => d.child(self.full_logs(&p, window, cx)),
                Page::Projects => {
                    let rest = f32::from(self.width(window)) / theme::scale() - 40. - self.side_wide() - 12.;
                    let drawer = self.drawer && self.row().is_some();
                    // Where there is no room for both, the open container has all of it.
                    let (list, open) = match (drawer, rest >= 760.) {
                        (false, _) => (rest, 0.),
                        (true, true) if self.seen.fold_boxes => (STRIP, rest - 12. - STRIP),
                        (true, true) => (rest - 12. - (rest * 0.56).round(), (rest * 0.56).round()),
                        (true, false) => (0., rest),
                    };
                    self.beside = list > 0. && open > 0.;
                    d.child(if drawer || self.low(window) {
                        self.quay(&p, window, cx)
                    } else {
                        self.deck(&p, window, cx)
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .gap(theme::u(12.))
                            .px(theme::u(20.))
                            .pb(theme::u(20.))
                            .child(self.side(&p, cx))
                            .when(list > 0., |d| {
                                d.child(if self.beside && self.seen.fold_boxes {
                                    self.box_strip(&p, cx)
                                } else {
                                    self.project(list, &p, window, cx)
                                })
                            })
                            .when(open > 0., |d| d.child(self.drawer(open, &p, window, cx))),
                    )
                }
                Page::Store(kind) => d.child(self.store(kind, &p, window, cx)),
            })
            .when_some(fetch, |d, f| d.child(f))
            .when_some(notice, |d, n| d.child(n))
            .when_some(build_card, |d, b| d.child(b))
            .when_some(run, |d, r| d.child(r))
            .when_some(build, |d, b| d.child(b))
            .when_some(edit, |d, e| d.child(e))
            .when_some(settings, |d, s| d.child(s))
            .when_some(finder, |d, f| d.child(f))
            .when_some(ask, |d, a| d.child(a))
    }
}

impl Berth {
    pub fn turn_to(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            self.picked.clear();
            self.shelf_at = 0;
            self.read_stores(false);
        }
        cx.notify();
    }

    /// The box that searches what is on screen.
    fn search_box(&self) -> Entity<InputState> {
        match self.page {
            _ if self.settings.is_some() => &self.settings_box,
            Page::Store(_) => &self.shelf_box,
            Page::Projects if self.drawer && self.tab_on() == Tab::Settings && !self.full => &self.detail_box,
            Page::Projects => &self.log_box,
        }
        .clone()
    }

    pub fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finder.is_none() && self.ask.is_none() && !self.sheet() {
            // In a low window the lines are further down.
            self.open_scroll.scroll_to_bottom();
            self.search_box().update(cx, |b, cx| b.focus(window, cx));
        }
    }

    /// Most of a page up or down, in whatever is long.
    fn turn(&mut self, by: f32, cx: &mut Context<Self>) {
        if self.finder.is_some() || self.sheet() {
            return;
        }
        self.open_scroll.scroll_to_bottom();
        let of = match self.page {
            _ if self.settings.is_some() => self.settings_scroll.clone(),
            Page::Store(_) => self.shelf_list.0.borrow().base_handle.clone(),
            Page::Projects if !self.on_logs() => self.drawer_scroll.clone(),
            Page::Projects => self.log_list.0.borrow().base_handle.clone(),
        };
        let (at, high, most) = (of.offset(), of.bounds().size.height, of.max_offset().y);
        let y = (at.y + high * 0.85 * by).min(gpui_kit::px(0.)).max(-most);
        of.set_offset(gpui_kit::point(at.x, y));
        cx.notify();
    }

    fn start_stop(&mut self, cx: &mut Context<Self>) {
        let live = match (self.pane, self.site().current().zip(self.row())) {
            (Pane::Boxes, Some((p, r))) => match p.boxes[r].state {
                State::Paused => return self.do_to_chosen(What::Resume, cx),
                s => s != State::Stopped,
            },
            _ => self.site().current().is_some_and(Project::live),
        };
        self.do_to_chosen(if live { What::Stop } else { What::Start }, cx);
    }

    fn do_to_chosen(&mut self, what: What, cx: &mut Context<Self>) {
        if self.page != Page::Projects {
            return;
        }
        let of = match self.pane {
            Pane::Projects => self.site().project.clone().map(Of::Project),
            Pane::Boxes => self.site().row.clone().map(Of::Box),
        };
        if let Some(of) = of {
            self.want(self.at, what, of, cx);
        }
    }

    fn step_down(&mut self, cx: &mut Context<Self>) {
        if self.finder.is_some() {
            self.finder_step(1, cx)
        } else if self.fills() {
            self.scroll_logs(3., cx)
        } else {
            self.step(|i, _| i + 1, cx)
        }
    }

    fn step_up(&mut self, cx: &mut Context<Self>) {
        if self.finder.is_some() {
            self.finder_step(-1, cx)
        } else if self.fills() {
            self.scroll_logs(-3., cx)
        } else {
            self.step(|i, _| i.saturating_sub(1), cx)
        }
    }
}
