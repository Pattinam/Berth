//! Ctrl+P: every project, container and command, by any part of its name.
//!
//! After BoltTorrent's command palette (2.4.1, `views/palette.rs`), Copyright 2026 Piwqust,
//! Apache-2.0: it opens with what is likely, and the best answer comes first.

use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window,
    component::input::{Input, InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    act::What,
    app::{Berth, Page},
    bar::glyph,
    chrome,
    doing::Of,
    motion,
    podman::{Container, State},
    prefs::Mode,
    settings::Section,
    shelf::tidy,
    stores::Kind,
    theme::{Palette, Words as _, icon, key, u},
};

#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    Project(usize, String),
    Box(usize, String),
    Computer(usize),
    Open(String),
    Mode(Mode),
    Settings(Section),
    Page(Page),
    /// To what is on one of the computers.
    Do(usize, What, Of),
    Shell(usize, String),
    Folder(String),
    /// Compose makes the project anew.
    Compose(usize, String),
    /// Fetches newer images for a project, or makes it anew if that was done.
    Update(usize, String),
    /// Makes a project anew from newer images, after a question.
    Anew(usize, String),
    /// Opens the box to write an image's name in.
    Get,
    Fetch(String),
    FetchNewer(usize),
    /// The sheet for a new container from an image.
    Run(usize, String),
    /// Opens the box to choose what to build from.
    AskBuild,
    /// The sheet to build from a file.
    BuildFrom(usize, String),
    ShowBuild,
    StopBuild,
    StopFetching,
    Details(usize, String),
    /// The file of a container's unit, to be changed.
    Unit(usize, String),
    DeletePicked(Kind),
    SearchLogs,
    /// The logs in the whole window, or back in their place.
    FullLogs,
    FoldProjects,
    FoldBoxes,
    /// Higher, lower, or as high as there is room for.
    LogsHigh(i8),
    SearchSettings,
    /// Text larger (1), smaller (-1), or of the usual size.
    Text(i8),
    Quit,
    CloseWindow,
}

#[derive(Clone)]
pub struct Item {
    pub name: SharedString,
    /// Where it is, or what it is.
    pub more: SharedString,
    pub sign: Sign,
    pub key: Option<&'static str>,
    pub go: Go,
}

#[derive(Clone, Copy, PartialEq)]
enum Writes {
    /// The name of an image.
    Image,
    /// The file to build one from.
    Recipe,
}

#[derive(Clone, Copy)]
pub enum Sign {
    Icon(&'static str),
    Box(State, u8),
}

pub struct Finder {
    pub text: Entity<InputState>,
    pub items: Vec<Item>,
    pub at: usize,
    /// Only these are offered: what can be done with one thing.
    only: Option<Vec<Item>>,
    /// Something is written in it, and not only searched.
    writes: Option<Writes>,
    scroll: ScrollHandle,
    _sub: Subscription,
}

/// How well a name answers what was typed; less is better. Every word typed has to begin a word
/// of it, or at least be in it.
pub fn rank(name: &str, more: &str, typed: &str) -> Option<u32> {
    let (name, more) = (name.to_lowercase(), more.to_lowercase());
    let starts = |t: &str, w: &str| t.split(|c: char| !c.is_alphanumeric()).any(|p| p.starts_with(w));
    let mut sum = 0;
    for (i, w) in typed.split_whitespace().enumerate() {
        sum += if name == w {
            0
        } else if i == 0 && name.starts_with(w) {
            1
        } else if starts(&name, w) {
            2
        } else if name.contains(w) {
            5
        } else if starts(&more, w) {
            7
        } else {
            return None;
        };
    }
    Some(sum)
}

fn item(name: String, more: impl Into<SharedString>, sign: &'static str, key: Option<&'static str>, go: Go) -> Item {
    Item { name: name.into(), more: more.into(), sign: Sign::Icon(sign), key, go }
}

impl Berth {
    /// What can be done with a project now. `keys`: it is the chosen one, and they mean it.
    fn of_project(&self, i: usize, name: &str, keys: bool) -> Vec<Item> {
        let s = &self.sites[i];
        let Some(q) = s.projects.iter().find(|q| q.name == name) else { return Vec::new() };
        let (n, up) = (q.boxes.len(), q.up());
        let k = |k: &'static str| keys.then_some(k);
        let act = |what: What, more: String, key| {
            item(format!("{} {name}", what.name()), more, what.sign(), key, Go::Do(i, what, Of::Project(name.into())))
        };
        let whole = |n: usize| format!("the whole project, {}", crate::projects::containers(n));
        let mut out = Vec::new();
        if up > 0 {
            out.push(act(What::Restart, whole(up), k("R")));
            out.push(act(What::Stop, whole(up), k("S")));
        }
        if up < n {
            out.push(act(
                What::Start,
                if up > 0 { format!("the other {}", n - up) } else { whole(n) },
                k("S").filter(|_| up == 0),
            ));
        }
        let behind = s.behind(q).len();
        out.push(if behind > 0 {
            let more = format!("{behind} of {n} run an older image");
            item(format!("Make {name} anew"), more, "arrow-down", k("N"), Go::Update(i, name.into()))
        } else {
            item(format!("Update {name}"), "fetches newer images", "arrow-down", k("N"), Go::Update(i, name.into()))
        });
        if let Some(f) = self.folder_of(i, name) {
            if s.here() {
                out.push(item(
                    format!("Open the folder of {name}"),
                    q.about.clone(),
                    "folder",
                    keys.then_some("F"),
                    Go::Folder(f.clone()),
                ));
            }
            out.push(item(
                format!("Compose up {name}"),
                "makes what its file says",
                "package",
                None,
                Go::Compose(i, name.into()),
            ));
        }
        if q.boxes.iter().any(|c| s.unit_of(c).is_none()) {
            out.push(act(What::Delete, "its containers; volumes stay".into(), k("D")));
        }
        out
    }

    fn of_box(&self, i: usize, c: &Container, name: &str, project: &str, keys: bool) -> Vec<Item> {
        let k = |k: &'static str| keys.then_some(k);
        let act = |what: What, key| {
            item(
                format!("{} {name}", what.name()),
                project.to_owned(),
                what.sign(),
                key,
                Go::Do(i, what, Of::Box(c.id.clone())),
            )
        };
        let mut out = Vec::new();
        match c.state {
            State::Running => {
                out.push(act(What::Restart, k("R")));
                out.push(act(What::Stop, k("S")));
                out.push(item(
                    format!("Shell in {name}"),
                    project.to_owned(),
                    "terminal",
                    k("T"),
                    Go::Shell(i, c.id.clone()),
                ));
                out.push(act(What::Pause, k("P")));
            }
            State::Paused => {
                out.push(act(What::Resume, k("P")));
                out.push(act(What::Stop, None));
            }
            State::Moving => out.push(act(What::Stop, k("S"))),
            State::Stopped => out.push(act(What::Start, k("S"))),
        }
        out.push(item(
            format!("Settings of {name}"),
            project.to_owned(),
            "settings-2",
            None,
            Go::Details(i, c.id.clone()),
        ));
        match self.sites[i].unit_of(c) {
            Some(u) => {
                out.push(item(
                    format!("Unit file of {name}"),
                    u.file.clone(),
                    "type",
                    k("E"),
                    Go::Unit(i, c.id.clone()),
                ));
            }
            None => out.push(act(What::Delete, k("D"))),
        }
        out
    }

    /// Everything that can be done with what is chosen.
    pub fn open_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Projects {
            return;
        }
        let s = self.site();
        let Some((q, row)) = s.current().map(|q| (q, self.row())) else { return };
        let (items, words) = match (self.on_box(), row) {
            (true, Some(r)) => {
                let name = s.shorts[s.at().unwrap_or(0)][r].to_string();
                (self.of_box(self.at, &q.boxes[r], &name, &q.name, true), name)
            }
            _ => (self.of_project(self.at, &q.name, true), q.name.clone()),
        };
        self.offer(items, format!("What to do with {words}"), window, cx);
    }

    fn commands(&self, typed: &str) -> Vec<Item> {
        let mut out = Vec::new();
        let mut add = |name: &str, sign: &'static str, key: Option<&'static str>, go: Go| {
            out.push(Item { name: name.to_owned().into(), more: "".into(), sign: Sign::Icon(sign), key, go });
        };
        let c = self.site().current().zip(self.row()).map(|(p, r)| &p.boxes[r]);
        if let Some(a) = c.and_then(|c| self.link_of(c)) {
            add(&format!("Open {a}"), "external-link", Some("O"), Go::Open(a));
        }
        for (i, s) in self.sites.iter().enumerate().filter(|(i, _)| *i != self.at) {
            add(&format!("Go to {}", s.name()), if s.here() { "laptop" } else { "tower" }, Some("M"), Go::Computer(i));
        }
        let mut all = Vec::new();
        for (page, name, sign, key) in [
            (Page::Projects, "Projects", "layers", "1"),
            (Page::Store(Kind::Images), "Images", "package", "2"),
            (Page::Store(Kind::Volumes), "Volumes", "disk", "3"),
        ] {
            if self.page != page {
                all.push((name, sign, key, page));
            }
        }
        for (name, sign, key, page) in all {
            add(name, sign, Some(key), Go::Page(page));
        }
        add("Get an image", "arrow-down", Some("A"), Go::Get);
        if let Page::Store(Kind::Images) = self.page
            && let Some(name) = &self.image_at
        {
            let shown = crate::words::short_id(tidy(name));
            add(&format!("Run {shown}"), "play", Some("R"), Go::Run(self.at, name.clone()));
        }
        add("Build an image", "hammer", Some("B"), Go::AskBuild);
        if self.build.as_ref().is_some_and(|b| b.going) {
            add("Show the build", "hammer", None, Go::ShowBuild);
            add("Stop the build", "x", None, Go::StopBuild);
        }
        if self.fetch.is_some() {
            add("Stop fetching images", "x", None, Go::StopFetching);
        }
        add("Search the logs", "search", Some("/"), Go::SearchLogs);
        if self.fills() {
            add("Logs back in their place", "minimize", Some("Z"), Go::FullLogs);
        } else if self.site().current().is_some() {
            add("Logs in full size", "maximize", Some("Z"), Go::FullLogs);
        }
        if self.on_lists() {
            let (name, sign) = match self.seen.fold_projects {
                true => ("Unfold the projects", "unfold"),
                false => ("Fold the projects", "fold"),
            };
            add(name, sign, Some("Ctrl B"), Go::FoldProjects);
            if self.beside {
                let (name, sign) = match self.seen.fold_boxes {
                    true => ("Unfold the containers", "unfold"),
                    false => ("Fold the containers", "fold"),
                };
                add(name, sign, Some("Ctrl Shift B"), Go::FoldBoxes);
            }
        }
        if self.wide_logs() {
            add("Higher logs", "arrow-up", Some("Shift K"), Go::LogsHigh(1));
            add("Lower logs", "arrow-down", Some("Shift J"), Go::LogsHigh(-1));
            if self.seen.logs.is_some() {
                add("Logs of the usual height", "list", Some("0"), Go::LogsHigh(0));
            }
        }
        for (mode, name, sign) in [
            (Mode::Dark, "Dark theme", "moon"),
            (Mode::Light, "Light theme", "sun"),
            (Mode::System, "Theme of the system", "sun-moon"),
        ] {
            if self.prefs.mode != mode {
                add(name, sign, None, Go::Mode(mode));
            }
        }
        for s in Section::ALL {
            let key = match s {
                Section::Appearance => Some("Ctrl ,"),
                Section::Keys => Some("?"),
                _ => None,
            };
            add(&format!("Settings: {}", s.name()), s.sign(), key, Go::Settings(s));
        }
        add("Search the settings", "search", None, Go::SearchSettings);
        add("Larger text", "type", Some("Ctrl +"), Go::Text(1));
        add("Smaller text", "type", Some("Ctrl -"), Go::Text(-1));
        add("Text of the usual size", "type", Some("Ctrl 0"), Go::Text(0));
        add("Close the window", "cap-close", Some("Ctrl W"), Go::CloseWindow);
        add("Quit Berth", "x", Some("Ctrl Q"), Go::Quit);
        // What can be done with every project and container is offered only to who asks for it.
        if typed.is_empty() {
            if let Some(q) = self.site().current() {
                out.splice(0..0, self.of_project(self.at, &q.name, !self.on_box()).into_iter().take(2));
            }
            return out;
        }
        for (i, s) in self.sites.iter().enumerate() {
            let far = if i == self.at { String::new() } else { format!(" on {}", s.name()) };
            let mut add = |items: Vec<Item>| {
                out.extend(items.into_iter().map(|mut x| {
                    x.more = format!("{}{far}", x.more).into();
                    x
                }))
            };
            if let Some(Ok(stores)) = &s.stores {
                let names = stores.images.iter().flat_map(|i| &i.names);
                let one = |n: &String| {
                    item(format!("Run {}", tidy(n)), "a new container", "play", None, Go::Run(i, n.clone()))
                };
                add(names.map(one).collect());
            }
            for (q, shorts) in s.projects.iter().zip(&s.shorts) {
                add(self.of_project(i, &q.name, false));
                // Alone, it is called as its project is.
                if q.boxes.len() > 1 {
                    for (c, short) in q.boxes.iter().zip(shorts) {
                        add(self.of_box(i, c, short, &q.name, false));
                    }
                }
            }
        }
        out
    }

    pub fn on_box(&self) -> bool {
        self.pane == crate::app::Pane::Boxes
    }

    /// What is listed for what was typed.
    pub fn answers(&self, typed: &str) -> Vec<Item> {
        let typed = typed.trim().to_lowercase();
        let mut all: Vec<(u32, Item)> = Vec::new();
        for (i, s) in self.sites.iter().enumerate() {
            // What is on the computer looked at comes before the same on another.
            let far = if i == self.at { 0 } else { 1 };
            for (q, shorts) in s.projects.iter().zip(&s.shorts) {
                let colour = self.seen.colours.get(&q.name).copied().unwrap_or(0);
                let state = if q.live() { State::Running } else { State::Stopped };
                let item = Item {
                    name: q.name.clone().into(),
                    more: s.name(),
                    sign: Sign::Box(state, colour),
                    key: None,
                    go: Go::Project(i, q.name.clone()),
                };
                if typed.is_empty() {
                    if far == 0 {
                        all.push((0, item));
                    }
                    continue;
                }
                if let Some(r) = rank(&item.name, &item.more, &typed) {
                    all.push((r * 4 + far, item));
                }
                for (c, short) in q.boxes.iter().zip(shorts) {
                    let more = format!("{} on {}", q.name, s.name());
                    if let Some(r) = rank(short, &more, &typed) {
                        all.push((
                            r * 4 + 2 + far,
                            Item {
                                name: short.clone(),
                                more: more.into(),
                                sign: Sign::Box(c.state, colour),
                                key: None,
                                go: Go::Box(i, c.id.clone()),
                            },
                        ));
                    }
                }
            }
        }
        for c in self.commands(&typed) {
            // What takes something away is never the first answer to a name alone.
            let last = if matches!(c.go, Go::Do(_, What::Delete, _)) { 8 } else { 0 };
            let far = match &c.go {
                Go::Do(i, ..) | Go::Shell(i, _) | Go::Details(i, _) | Go::Compose(i, _) | Go::Update(i, _)
                    if *i != self.at =>
                {
                    1
                }
                _ => 0,
            };
            if typed.is_empty() {
                all.push((1, c));
            } else if let Some(r) = rank(&c.name, &c.more, &typed) {
                all.push((r * 4 + 1 + far + last, c));
            }
        }
        all.sort_by_key(|(r, _)| *r);
        all.into_iter().map(|(_, i)| i).take(if typed.is_empty() { 24 } else { 40 }).collect()
    }

    pub fn open_finder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.image_at = self.shelf(Kind::Images, cx).get(self.shelf_at).map(|r| r.names[0].clone());
        self.find(None, None, "A project, a container or a command".into(), window, cx);
    }

    fn offer(&mut self, items: Vec<Item>, words: String, window: &mut Window, cx: &mut Context<Self>) {
        self.find(Some(items), None, words, window, cx);
    }

    /// The projects of this computer, to go to another one.
    pub fn offer_projects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let one = |q: &crate::projects::Project| Item {
            name: q.name.clone().into(),
            more: crate::projects::containers(q.boxes.len()).into(),
            sign: Sign::Box(
                if q.live() { State::Running } else { State::Stopped },
                self.seen.colours.get(&q.name).copied().unwrap_or(0),
            ),
            key: None,
            go: Go::Project(self.at, q.name.clone()),
        };
        let items = self.site().projects.iter().map(one).collect();
        self.offer(items, "Logs of another project".into(), window, cx);
    }

    /// The box to write an image's name in.
    pub fn open_get(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_finder(window, cx);
        let words = "Name of an image, such as nginx:1.29".into();
        self.find(Some(Vec::new()), Some(Writes::Image), words, window, cx);
    }

    /// The box to choose a Containerfile in, or to write where it is.
    pub fn open_recipes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_finder(window, cx);
        self.look_for_recipes(self.at);
        let words = "A Containerfile or a folder to build from".into();
        self.find(Some(Vec::new()), Some(Writes::Recipe), words, window, cx);
    }

    /// The files that answer to what was written, and the path that was.
    fn buildable(&self, typed: &str) -> Vec<Item> {
        let s = self.site();
        let typed = typed.trim();
        let one = |r: &crate::build_image::Recipe| {
            let name = r.image();
            let name = name.strip_suffix(":latest").unwrap_or(&name);
            item(format!("Build {name}"), s.tilde(&r.path), "hammer", None, Go::BuildFrom(self.at, r.path.clone()))
        };
        let words = typed.to_lowercase();
        let known = s.recipes.as_deref().unwrap_or_default();
        let fits = |r: &&crate::build_image::Recipe| {
            let path = s.tilde(&r.path).to_lowercase();
            words.split_whitespace().all(|w| path.contains(w))
        };
        let mut all: Vec<&crate::build_image::Recipe> = known.iter().filter(fits).collect();
        // Those of a project first, and of the rest the ones that lie least deep.
        let folders = self.seen.folders.get(&s.key);
        let of_project = |r: &crate::build_image::Recipe| {
            folders.is_some_and(|f| f.values().any(|f| std::path::Path::new(&r.path).starts_with(f)))
        };
        all.sort_by_key(|r| (!of_project(r), r.path.matches('/').count(), r.path.clone()));
        let mut out: Vec<Item> = all.into_iter().take(40).map(one).collect();
        let path = s.whole(typed);
        if path.len() > 1 && crate::words::absolute(&path) && !known.iter().any(|r| r.path == path) {
            let file = path
                .rsplit('/')
                .next()
                .is_some_and(|f| f.to_lowercase().contains("containerfile") || f.to_lowercase().contains("dockerfile"));
            // Of a folder Podman takes the file that has the usual name.
            let path = if file || path.ends_with('/') { path } else { format!("{path}/") };
            out.push(one(&crate::build_image::Recipe { path }));
        }
        out
    }

    /// The image that was written, and those that are here and called so.
    fn gettable(&self, typed: &str) -> Vec<Item> {
        let here: Vec<&String> = match &self.site().stores {
            Some(Ok(s)) => s.images.iter().flat_map(|i| &i.names).filter(|n| crate::pull::fetchable(n)).collect(),
            _ => Vec::new(),
        };
        let one = |full: &str| {
            let old = here.iter().any(|n| *n == full);
            let from = full.split('/').next().unwrap_or_default();
            let more = if old { format!("from {from}, if it is newer") } else { format!("from {from}") };
            item(format!("Fetch {}", tidy(full)), more, "arrow-down", None, Go::Fetch(full.to_owned()))
        };
        let full = crate::pull::full(typed);
        let word = typed.trim().to_lowercase();
        let mut others: Vec<&String> =
            here.iter().copied().filter(|n| Some(*n) != full.as_ref() && tidy(n).contains(&word)).collect();
        others.sort();
        full.iter().chain(others.into_iter().take(12)).map(|n| one(n)).collect()
    }

    /// What is answered to what was typed.
    fn found(&self, typed: &str) -> Vec<Item> {
        match self.finder.as_ref().and_then(|f| f.writes) {
            Some(Writes::Image) => return self.gettable(typed),
            Some(Writes::Recipe) => return self.buildable(typed),
            None => {}
        }
        let Some(only) = self.finder.as_ref().and_then(|f| f.only.as_ref()) else { return self.answers(typed) };
        let typed = typed.trim().to_lowercase();
        only.iter().filter(|i| rank(&i.name, &i.more, &typed).is_some()).cloned().collect()
    }

    fn find(
        &mut self,
        only: Option<Vec<Item>>,
        writes: Option<Writes>,
        words: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.finder.is_some() || self.ask.is_some() || self.sheet() {
            return;
        }
        let text = cx.new(|cx| InputState::new(window, cx).placeholder(words));
        text.update(cx, |t, cx| t.focus(window, cx));
        let sub = cx.subscribe_in(&text, window, |this, state, e: &InputEvent, window, cx| match e {
            InputEvent::Change => {
                let items = this.found(&state.read(cx).value());
                if let Some(f) = &mut this.finder {
                    f.items = items;
                    f.at = 0;
                    f.scroll.scroll_to_item(0);
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                if let Some(go) = this.finder.as_ref().and_then(|f| f.items.get(f.at)).map(|i| i.go.clone()) {
                    this.go(go, window, cx);
                }
            }
            _ => {}
        });
        let items = match writes {
            Some(Writes::Image) => self.gettable(""),
            Some(Writes::Recipe) => self.buildable(""),
            None => only.clone().unwrap_or_else(|| self.answers("")),
        };
        self.finder = Some(Finder { text, items, at: 0, only, writes, scroll: ScrollHandle::new(), _sub: sub });
        cx.notify();
    }

    /// Someone may be writing already: what came meanwhile is offered too.
    pub fn images_came(&mut self, cx: &mut Context<Self>) {
        let Some(typed) = self.finder.as_ref().filter(|f| f.writes.is_some()).map(|f| f.text.read(cx).value()) else {
            return;
        };
        let items = self.found(&typed);
        if let Some(f) = &mut self.finder {
            f.at = if f.at < items.len() { f.at } else { 0 };
            f.items = items;
        }
    }

    pub fn close_finder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finder.take().is_some() {
            self.rest(window, cx);
            cx.notify();
        }
    }

    pub fn finder_step(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(f) = &mut self.finder
            && !f.items.is_empty()
        {
            f.at = (f.at as isize + by).rem_euclid(f.items.len() as isize) as usize;
            f.scroll.scroll_to_item(f.at);
            cx.notify();
        }
    }

    pub fn go(&mut self, go: Go, window: &mut Window, cx: &mut Context<Self>) {
        self.close_finder(window, cx);
        if !matches!(go, Go::Settings(_) | Go::Mode(_)) {
            self.close_settings(window, cx);
        }
        match go {
            Go::Page(p) => self.turn_to(p, cx),
            Go::Do(i, what, of) => {
                // It is seen where it happens.
                self.go_to(i, cx);
                match &of {
                    Of::Project(name) => {
                        let name = name.clone();
                        self.turn_to(Page::Projects, cx);
                        self.choose_project(&name, cx);
                    }
                    Of::Box(id) => self.choose_box(&id.clone(), cx),
                    Of::These(..) => {}
                }
                self.want(i, what, of, cx);
            }
            Go::Shell(i, id) => self.shell_in(i, &id, cx),
            Go::Folder(f) => self.open_folder(&f, cx),
            Go::Compose(i, name) => self.compose_up(i, &name, cx),
            Go::Update(i, name) => {
                self.go_to(i, cx);
                self.turn_to(Page::Projects, cx);
                self.choose_project(&name, cx);
                self.update(i, &name, cx);
            }
            // Only the answer to its question does it, and that goes through `agreed`.
            Go::Anew(i, name) => self.ask_anew(i, &name, cx),
            Go::Get => {
                // What is here already is offered too.
                self.turn_to(Page::Store(Kind::Images), cx);
                self.open_get(window, cx);
            }
            Go::Fetch(name) => self.fetch(self.at, vec![name], None, cx),
            Go::FetchNewer(i) => {
                let mut names: Vec<String> = self.sites[i].newer.iter().cloned().collect();
                names.sort();
                if !names.is_empty() {
                    self.fetch(i, names, None, cx);
                }
            }
            Go::StopFetching => self.stop_fetching(cx),
            Go::Run(i, image) => {
                self.go_to(i, cx);
                self.open_run(i, &image, window, cx);
            }
            Go::AskBuild => self.open_recipes(window, cx),
            Go::BuildFrom(i, path) => {
                self.go_to(i, cx);
                self.open_build(i, &path, window, cx);
            }
            Go::ShowBuild => self.show_build(window, cx),
            Go::StopBuild => self.stop_build(cx),
            Go::Unit(i, id) => {
                self.go_to(i, cx);
                self.choose_box(&id, cx);
                self.edit_unit(window, cx);
            }
            Go::Details(i, id) => {
                self.go_to(i, cx);
                self.choose_box(&id, cx);
                self.tab = crate::app::Tab::Settings;
                self.full = false;
                self.open_scroll.scroll_to_bottom();
                self.open_box(cx);
            }
            // Only the answer to a question leads there, and that goes through `agreed`.
            Go::DeletePicked(_) => self.ask_picked(cx),
            Go::Project(i, name) => {
                self.turn_to(Page::Projects, cx);
                self.go_to(i, cx);
                self.choose_project(&name, cx);
            }
            Go::Box(i, id) => {
                self.go_to(i, cx);
                self.choose_box(&id, cx);
            }
            Go::Computer(i) => self.go_to(i, cx),
            Go::Open(a) => self.open_address(&a, cx),
            Go::Mode(m) => self.change(cx, |p| p.mode = m),
            Go::Settings(s) => self.open_settings(s, window, cx),
            Go::SearchSettings => {
                self.open_settings(self.settings_last, window, cx);
                self.search(window, cx);
            }
            Go::Text(by) => self.resize(by, cx),
            Go::SearchLogs => {
                self.turn_to(Page::Projects, cx);
                self.tab = crate::app::Tab::Logs;
                self.log_box.update(cx, |b, cx| b.focus(window, cx));
            }
            Go::FoldProjects => self.fold_projects(cx),
            Go::FoldBoxes => self.fold_boxes(cx),
            Go::LogsHigh(0) => self.usual_logs(cx),
            Go::LogsHigh(by) => self.step_logs(by.into(), cx),
            Go::FullLogs => {
                // From another page they are only seen again.
                let back = self.full && self.page != Page::Projects;
                self.turn_to(Page::Projects, cx);
                if !back {
                    self.fill(cx);
                }
            }
            Go::Quit => {
                self.keep_window(window);
                cx.quit();
            }
            // It takes berth itself in hand, which is ours until this is over.
            Go::CloseWindow => window.defer(cx, crate::home::close),
        }
        cx.notify();
    }

    pub fn finder_layer(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.finder.is_some();
        let v = self.finder_shown.tick(open, motion::POP_IN, motion::POP_OUT, window, cx)?;
        let round = chrome::corners(window);
        let smoke = div()
            .id("finder-smoke")
            .cover()
            .flex()
            .justify_center()
            .items_start()
            .pt(u(84.))
            .bg(p.smoke.opacity(p.smoke.a * v))
            .rounded_tl(round.top_left)
            .rounded_tr(round.top_right)
            .rounded_bl(round.bottom_left)
            .rounded_br(round.bottom_right);
        // On its way out only the smoke is left to lift: the answer is already on screen, and clicks go to it.
        let Some(f) = &self.finder else { return Some(smoke.into_any_element()) };
        let rows = f.items.iter().enumerate().map(|(i, item)| {
            let on = i == f.at;
            let go = item.go.clone();
            div()
                .id(SharedString::from(format!("find-{i}")))
                .role(Role::ListItem)
                .aria_label(item.name.clone())
                .aria_selected(on)
                .flex_shrink_0()
                .h(u(38.))
                .row()
                .gap(u(12.))
                .px(u(12.))
                .rounded(px(8.))
                .when(on, |d| d.bg(p.sel))
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if let Some(f) = &mut this.finder
                        && f.at != i
                    {
                        f.at = i;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.go(go.clone(), window, cx)))
                .child(div().w(u(18.)).middle().flex_shrink_0().child(match item.sign {
                    Sign::Icon(s) => icon(s, 17.).text_color(p.soft).into_any_element(),
                    Sign::Box(state, c) => glyph(state, p.project(c), p).into_any_element(),
                }))
                .child(div().rest().truncate().font_weight(FontWeight::MEDIUM).child(item.name.clone()))
                .child(div().flex_shrink_0().text(12.5).text_color(p.faint).child(item.more.clone()))
                .children(item.key.map(|k| key(k, p)))
        });
        let list = div()
            .id("found")
            .col()
            .p(u(8.))
            .max_h(u(392.))
            .overflow_y_scroll()
            .track_scroll(&f.scroll)
            .children(rows)
            .when(f.items.is_empty(), |d| {
                let words = match f.writes {
                    Some(Writes::Image) => "This is not the name of an image",
                    Some(Writes::Recipe) if self.site().recipes_reading => "Looking through your folders",
                    Some(Writes::Recipe) => "No Containerfile is called so. Write where it is, from / or ~",
                    None => "Nothing has that name",
                };
                d.child(div().px(u(12.)).py(u(9.)).text_color(p.soft).child(words))
            });
        let card = div()
            .id("finder")
            .key_context("Finder")
            .occlude()
            .w(u(600.))
            .max_w(gpui_kit::relative(0.92))
            .col()
            .rounded(px(14.))
            .border_1()
            .border_color(p.line)
            .bg(p.raise)
            .shadow(p.shadow())
            .overflow_hidden()
            .child(
                div()
                    .h(u(54.))
                    .row()
                    .gap(u(4.))
                    .px(u(18.))
                    .border_b_1()
                    .border_color(p.line)
                    .child(icon("search", 20.).text_color(p.soft))
                    .child(
                        div().rest().text(17.).child(Input::new(&f.text).appearance(false).px(u(8.)).text_size(u(17.))),
                    )
                    .child(key("Esc", p)),
            )
            .child(list);
        Some(
            smoke
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close_finder(window, cx)))
                .child(
                    motion::rise_by(card, v, -motion::RISE)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::rank;

    #[test]
    fn the_best_answer_comes_first() {
        let r = |n: &str| rank(n, "printer on attic", "po");
        assert!(r("postgres") < r("library-postgres"));
        assert!(r("library-postgres") < r("kitchen-depot"));
        assert_eq!(r("redis"), None);
        assert!(rank("postgres", "printer on attic", "post attic").is_some(), "the place helps to choose");
        assert!(rank("postgres", "printer on attic", "post lap").is_none());
        assert_eq!(rank("printer", "", "PRINTER".to_lowercase().as_str()), Some(0));
    }
}
