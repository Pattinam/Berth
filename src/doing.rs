//! What berth does to containers and to the disk: the questions before it, how far it is, and what
//! is said afterwards.

use std::time::Duration;

use gpui_kit::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, base::TestSupportExt as _, div,
    prelude::FluentBuilder as _, px,
};

use crate::{
    act::{self, Phase, Step, What},
    app::{Berth, Page, Tab, Wire},
    away, chrome,
    finder::Go,
    hint::Hint as _,
    machine::Machine,
    motion,
    podman::{Container, State},
    projects::containers,
    stores::{self, Kind},
    theme::{Palette, Words as _, button, icon, key, u},
};

/// What something is done to.
#[derive(Clone, Debug, PartialEq)]
pub enum Of {
    Project(String),
    Box(String),
    /// Just these, by their ids; and what to call them.
    These(Vec<String>, String),
}

pub struct Job {
    key: String,
    what: What,
    /// What it is done to, as it is called.
    name: String,
    ids: Vec<String>,
    /// With their names, for one that is deleted has none any more.
    names: Vec<String>,
    /// Others of systemd's that ran before: some may need what is stopped, and stop with it.
    others: Vec<String>,
    failed: Vec<(String, String)>,
}

/// A question that has to be answered before something is done.
#[derive(Clone)]
pub struct Ask {
    pub title: String,
    pub more: String,
    /// What to look at twice.
    pub mind: Option<String>,
    pub yes: String,
    pub sign: &'static str,
    pub go: Go,
}

/// Said at the lower edge for a while.
#[derive(Clone)]
pub struct Notice {
    pub nth: u64,
    pub text: String,
    pub more: String,
    pub trouble: bool,
    pub offer: Option<(SharedString, Go)>,
}

impl Berth {
    // ---- containers -----------------------------------------------------------------------------

    /// The containers that something would be done to, and what they are called together.
    fn meant(&self, i: usize, what: What, of: &Of) -> (Vec<String>, String) {
        let s = &self.sites[i];
        let fits = |c: &Container, whole: bool| match what {
            What::Start => c.state == State::Stopped,
            What::Stop => c.state != State::Stopped,
            // Of a project: what runs. The rest did its work, or was stopped on purpose.
            What::Restart => !whole || c.state != State::Stopped,
            What::Pause => c.state == State::Running,
            What::Resume => c.state == State::Paused,
            // Its container goes when it stops, and its file is not berth's to delete.
            What::Delete => s.unit_of(c).is_none(),
        };
        match of {
            Of::Project(name) => {
                let p = s.projects.iter().find(|p| p.name == *name);
                let ids = p.into_iter().flat_map(|p| &p.boxes).filter(|c| fits(c, true)).map(|c| c.id.clone());
                (ids.collect(), name.clone())
            }
            Of::Box(id) => {
                let c = s.find(&s.now_called(id)).map(|(p, b)| &s.projects[p].boxes[b]).filter(|c| fits(c, false));
                (c.map(|c| c.id.clone()).into_iter().collect(), s.short(id).unwrap_or_default().to_string())
            }
            Of::These(ids, name) => {
                let ids: Vec<String> = ids.iter().map(|id| s.now_called(id)).collect();
                let all = s.projects.iter().flat_map(|p| &p.boxes);
                let ids = all.filter(|c| ids.contains(&c.id) && fits(c, false)).map(|c| c.id.clone());
                (ids.collect(), name.clone())
            }
        }
    }

    /// Does it, or asks first: before deleting, and before a whole project on another computer
    /// stops, which others may be using.
    pub fn want(&mut self, i: usize, what: What, of: Of, cx: &mut Context<Self>) {
        let (ids, name) = self.meant(i, what, &of);
        let s = &self.sites[i];
        if ids.is_empty() {
            if what == What::Delete {
                let more = "Stop it, and its container is gone. Its unit file stays.";
                self.say(format!("{name} belongs to systemd"), more.into(), false, None, cx);
            }
            return;
        }
        let far = if s.here() { String::new() } else { format!(" on {}", s.name()) };
        let whole = matches!(of, Of::Project(_));
        let n = ids.len();
        let (title, more, yes) = match what {
            What::Delete => {
                let what_of = if whole { format!("{} of {name}", containers(n)) } else { name.clone() };
                (
                    format!("Delete {what_of}{far}?"),
                    "Volumes and images stay. What was written inside the container and not in a volume is lost, and so \
                     are the logs.",
                    if whole { format!("Delete {n}") } else { "Delete".into() },
                )
            }
            What::Stop | What::Restart if whole && !s.here() => (
                format!("{} {name}{far}?", what.name()),
                if what == What::Stop {
                    "Nobody can use it until it is started again."
                } else {
                    "It is away for a moment."
                },
                what.name().to_owned(),
            ),
            _ => return self.begin(i, what, of, cx),
        };
        let more = if what == What::Delete && n > 1 {
            more.replace("the container and", "the containers and")
        } else {
            more.into()
        };
        let up = s.projects.iter().flat_map(|p| &p.boxes).filter(|c| ids.contains(&c.id) && c.up()).count();
        let mind = (what == What::Delete && up > 0).then(|| match (n, up) {
            (1, _) => "It is running, and is stopped first.".to_owned(),
            (_, u) => format!(
                "{u} of them {} running, and {} stopped first.",
                if u == 1 { "is" } else { "are" },
                if u == 1 { "is" } else { "are" }
            ),
        });
        self.ask = Some(Ask { title, more, mind, yes, sign: what.sign(), go: Go::Do(i, what, of) });
        cx.notify();
    }

    /// The question was answered with yes.
    pub fn agreed(&mut self, go: Go, window: &mut Window, cx: &mut Context<Self>) {
        self.ask = None;
        match go {
            Go::Do(i, what, of) => self.begin(i, what, of, cx),
            Go::DeletePicked(kind) => self.delete_picked(kind, cx),
            Go::Anew(i, name) => self.anew(i, &name, cx),
            go => self.go(go, window, cx),
        }
        cx.notify();
    }

    pub fn begin(&mut self, i: usize, what: What, of: Of, cx: &mut Context<Self>) {
        let (ids, name) = self.meant(i, what, &of);
        let s = &self.sites[i];
        // What is under way is not disturbed.
        let busy = |id: &String| s.doing.get(id).is_some_and(|p| !matches!(p, Phase::Ready(..) | Phase::Still));
        if ids.iter().any(busy) {
            return self.say(format!("{name} is still on its way"), String::new(), false, None, cx);
        }
        let socket = s.machine.as_ref().and_then(Machine::socket);
        if ids.is_empty() || (socket.is_none() && !self.still) {
            if socket.is_none() {
                self.say(format!("{} is not connected", self.sites[i].name()), String::new(), true, None, cx);
            }
            return;
        }
        self.last_job += 1;
        let (job, key) = (self.last_job, s.key.clone());
        let names = ids.iter().map(|id| s.short(id).unwrap_or_default().to_string()).collect();
        let others = if what == What::Stop && !self.under(i, &ids).units.is_empty() {
            let s = &self.sites[i];
            let all = s.projects.iter().flat_map(|p| &p.boxes);
            all.filter(|c| c.up() && !ids.contains(&c.id) && s.unit_of(c).is_some()).map(|c| c.id.clone()).collect()
        } else {
            Vec::new()
        };
        self.jobs.insert(job, Job { key, what, name, ids: ids.clone(), names, others, failed: Vec::new() });
        // Said at once: Podman's first word may take a moment.
        let first = if matches!(what, What::Start) { Phase::Starting } else { Phase::Stopping };
        if !matches!(what, What::Pause | What::Resume) {
            for id in &ids {
                self.sites[i].doing.insert(id.clone(), first.clone());
            }
        }
        match socket {
            Some(socket) if !self.still => {
                let (wire, under) = (self.wire.clone(), self.under(i, &ids));
                std::thread::spawn(move || {
                    act::run(&socket, what, &ids, &under, &|step| {
                        let _ = wire.try_send(Wire::Step(job, step));
                    });
                });
            }
            _ => self.demo_run(job, what, ids, cx),
        }
        cx.notify();
    }

    pub fn stepped(&mut self, job: u64, step: Step, cx: &mut Context<Self>) {
        let Some(j) = self.jobs.get_mut(&job) else { return };
        let Some(i) = self.sites.iter().position(|s| s.key == j.key) else { return };
        let s = &mut self.sites[i];
        match step {
            Step::Phase(id, Phase::Still) => {
                s.doing.remove(&s.now_called(&id));
            }
            Step::Phase(id, phase) => {
                s.doing.insert(s.now_called(&id), phase);
            }
            Step::Failed(id, why) => {
                s.doing.remove(&s.now_called(&id));
                j.failed.push((id, why));
            }
            Step::Over => {
                let Some(j) = self.jobs.remove(&job) else { return };
                self.over(i, j, cx);
            }
        }
    }

    fn over(&mut self, i: usize, j: Job, cx: &mut Context<Self>) {
        let s = &mut self.sites[i];
        for id in &j.ids {
            let id = s.now_called(id);
            if !matches!(s.doing.get(&id), Some(Phase::Ready(..))) {
                s.doing.remove(&id);
            }
        }
        // systemd may have more to say than Podman did: that one failed, and when.
        if !s.units.is_empty() {
            self.read_units(i);
        }
        let name_of = |id: &String| j.ids.iter().position(|x| x == id).map_or("", |k| j.names[k].as_str());
        // Those that only waited for one that failed say nothing of their own.
        if let Some((id, why)) = j.failed.iter().find(|(_, w)| !w.is_empty()) {
            let n = j.failed.len();
            let name = name_of(id);
            let verb = match j.what {
                What::Start => "be started",
                What::Stop => "be stopped",
                What::Restart => "be restarted",
                What::Pause => "be paused",
                What::Resume => "be resumed",
                What::Delete => "be deleted",
            };
            let mut more = act::plainly(why);
            if n > 1 {
                let waited = j.failed.iter().filter(|(_, w)| w.is_empty()).count();
                more = if waited == n - 1 {
                    format!("{more}. {} it", if waited == 1 { "1 more needs" } else { "The others need" })
                } else {
                    format!("{more}. {} more had trouble", n - 1)
                };
            }
            let offer =
                (j.what != What::Delete).then(|| ("See its logs".into(), Go::Box(i, self.sites[i].now_called(id))));
            return self.say(format!("{name} could not {verb}"), more, true, offer, cx);
        }
        match j.what {
            What::Stop => {
                let s = &self.sites[i];
                let now = j.others.iter().map(|id| s.now_called(id));
                let too: Vec<String> =
                    now.filter(|id| s.find(id).is_some_and(|(p, b)| !s.projects[p].boxes[b].up())).collect();
                let names: Vec<String> = too.iter().filter_map(|id| Some(s.short(id)?.to_string())).collect();
                let more = match names.len() {
                    0 => String::new(),
                    1 => format!("{} needs it, and stopped too", names[0]),
                    _ => format!("{} need it, and stopped too", crate::fetch::list(&names)),
                };
                let again = Go::Do(i, What::Start, Of::These([j.ids, too].concat(), j.name.clone()));
                self.say(format!("Stopped {}", j.name), more, false, Some(("Start again".into(), again)), cx);
            }
            What::Delete => self.say(format!("Deleted {}", j.name), "Volumes are kept".into(), false, None, cx),
            // The boxes show it.
            _ => {}
        }
    }

    // ---- notices --------------------------------------------------------------------------------

    pub fn say(
        &mut self,
        text: String,
        more: String,
        trouble: bool,
        offer: Option<(SharedString, Go)>,
        cx: &mut Context<Self>,
    ) {
        self.last_notice += 1;
        let nth = self.last_notice;
        self.notice = Some(Notice { nth, text, more, trouble, offer });
        cx.notify();
        if self.still && self.demo_pace.is_zero() {
            return;
        }
        let stays = Duration::from_secs(if trouble { 15 } else { 7 });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(stays).await;
            let _ = this.update(cx, |this, cx| {
                if this.notice.as_ref().is_some_and(|n| n.nth == nth) {
                    this.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn notice_layer(&mut self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let n = self.notice.clone()?;
        let hover = p.sel;
        // Over the card that tells of images, if it is there.
        let cards = usize::from(self.fetch.is_some()) + usize::from(self.building_apart());
        let above = self.over_foot() + cards as f32 * crate::fetch::CARD;
        let offer = n.offer.map(|(text, go)| {
            div()
                .id("notice-offer")
                .role(Role::Button)
                .aria_label(text.clone())
                .flex_shrink_0()
                .h(u(28.))
                .row()
                .gap(u(8.))
                .px(u(10.))
                .rounded(px(7.))
                .hover(move |s| s.bg(hover))
                .font_weight(FontWeight::SEMIBOLD)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.notice = None;
                    this.go(go.clone(), window, cx);
                }))
                .child(text)
                .child(key("U", p))
                .test_support()
        });
        let card = div()
            .id("notice")
            .role(Role::Status)
            .aria_label(format!("{}. {}", n.text, n.more))
            .occlude()
            .max_w(u(720.))
            .row()
            .gap(u(12.))
            .pl(u(16.))
            .pr(u(8.))
            .py(u(8.))
            .rounded(px(11.))
            .border_1()
            .border_color(p.line)
            .bg(p.raise)
            .shadow(p.shadow())
            .child(if n.trouble {
                icon("circle-alert", 18.).text_color(p.warn)
            } else {
                icon("check", 18.).text_color(p.ok)
            })
            .child(
                div()
                    .min_w_0()
                    .py(u(4.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(n.text))
                    .when(!n.more.is_empty(), |d| d.child(div().text(12.5).text_color(p.soft).child(n.more))),
            )
            .children(offer)
            .child(
                div()
                    .id("notice-close")
                    .role(Role::Button)
                    .hint("Close", None)
                    .flex_shrink_0()
                    .size(u(28.))
                    .middle()
                    .rounded(px(7.))
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.notice = None;
                        cx.notify();
                    }))
                    .child(icon("x", 15.).text_color(p.faint))
                    .test_support(),
            );
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(u(above))
                .px(u(20.))
                .flex()
                .justify_center()
                .child(card)
                .into_any_element(),
        )
    }

    pub fn ask_layer(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = self.ask_shown.tick(self.ask.is_some(), motion::DIALOG_IN, motion::DIALOG_OUT, window, cx)?;
        let round = chrome::corners(window);
        let smoke = div()
            .id("ask-smoke")
            .cover()
            .middle()
            .bg(p.smoke.opacity(p.smoke.a * v))
            .rounded_tl(round.top_left)
            .rounded_tr(round.top_right)
            .rounded_bl(round.bottom_left)
            .rounded_br(round.bottom_right);
        // While it lifts, clicks go to what is under it.
        let Some(a) = self.ask.clone() else { return Some(smoke.into_any_element()) };
        let go = a.go.clone();
        let no = |this: &mut Self, cx: &mut Context<Self>| {
            this.ask = None;
            cx.notify();
        };
        let card = div()
            .id("ask")
            .role(Role::AlertDialog)
            .aria_label(a.title.clone())
            .occlude()
            .w(u(460.))
            .max_w(gpui_kit::relative(0.92))
            .col()
            .gap(u(8.))
            .p(u(22.))
            .rounded(px(14.))
            .border_1()
            .border_color(p.line)
            .bg(p.raise)
            .shadow(p.shadow())
            .child(div().text(18.).line_height(u(24.)).font_weight(FontWeight::BOLD).child(a.title))
            .child(div().text_color(p.soft).child(a.more))
            .children(a.mind.map(|m| div().text_color(p.warn).font_weight(FontWeight::MEDIUM).child(m)))
            .child(
                div()
                    .row()
                    .justify_end()
                    .gap(u(8.))
                    .mt(u(10.))
                    .child(
                        button("ask-no", None, Some("Cancel".into()), false, p)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| no(this, cx)))
                            .child(key("N", p))
                            .test_support(),
                    )
                    .child(
                        button("ask-yes", Some(a.sign), Some(a.yes.into()), true, p)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.agreed(go.clone(), window, cx);
                            }))
                            .child(div().opacity(0.7).text(11.5).child("Y"))
                            .test_support(),
                    ),
            );
        Some(
            smoke
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| no(this, cx)))
                .child(
                    motion::rise_by(card, v, motion::RISE)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
                .into_any_element(),
        )
    }

    // ---- outside berth --------------------------------------------------------------------------

    fn chosen(&self) -> Option<&Container> {
        self.site().current().zip(self.row()).map(|(p, r)| &p.boxes[r])
    }

    pub fn shell(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Projects
            && let Some(id) = self.chosen().filter(|c| c.state == State::Running).map(|c| c.id.clone())
        {
            self.shell_in(self.at, &id, cx);
        }
    }

    pub fn shell_in(&mut self, i: usize, id: &str, cx: &mut Context<Self>) {
        let command = away::shell_in(&self.sites[i].key, id);
        self.outside(None, &command, cx);
    }

    fn outside(&mut self, folder: Option<&str>, command: &[String], cx: &mut Context<Self>) {
        if self.still {
            return self.say("The demo opens nothing outside Berth".into(), String::new(), false, None, cx);
        }
        if let Err(e) = away::in_terminal(&self.prefs.terminal, folder.map(std::path::Path::new), command) {
            self.say("The terminal did not open".into(), e.to_string(), true, None, cx);
        }
    }

    /// The folder of the project that is looked at, if it is on this computer.
    pub fn folder_of(&self, i: usize, project: &str) -> Option<&String> {
        self.seen.folders.get(&self.sites[i].key)?.get(project)
    }

    pub fn folder(&mut self, cx: &mut Context<Self>) {
        let name = self.site().project.clone().filter(|_| self.page == Page::Projects && self.site().here());
        if let Some(f) = name.and_then(|n| self.folder_of(self.at, &n).cloned()) {
            self.open_folder(&f, cx);
        }
    }

    pub fn open_folder(&mut self, folder: &str, cx: &mut Context<Self>) {
        if self.still {
            return self.say("The demo opens nothing outside Berth".into(), String::new(), false, None, cx);
        }
        if let Err(e) = away::open_folder(folder) {
            self.say("The folder did not open".into(), e.to_string(), true, None, cx);
        }
    }

    /// Compose makes what the project's folder says, in a terminal, where it can be watched.
    pub fn compose_up(&mut self, i: usize, project: &str, cx: &mut Context<Self>) {
        self.compose(i, project, None, cx);
    }

    /// `anew`: these services are made anew though nothing in their file has changed.
    pub fn compose(&mut self, i: usize, project: &str, anew: Option<Vec<String>>, cx: &mut Context<Self>) {
        let Some(folder) = self.folder_of(i, project).cloned() else { return };
        let s = &self.sites[i];
        let here = s.here();
        let of = s.projects.iter().find(|p| p.name == project);
        let files = of.and_then(|p| p.boxes.first()).map(|c| c.files.clone()).unwrap_or_default();
        let command = away::compose_up(&s.key, &folder, project, &files, anew.as_deref());
        if here && !self.still && !std::path::Path::new(&folder).is_dir() {
            return self.say(
                format!("{project} did not start"),
                format!("{folder} is not there any more"),
                true,
                None,
                cx,
            );
        }
        self.outside(here.then_some(folder.as_str()), &command, cx);
    }

    pub fn reveal_all(&mut self, cx: &mut Context<Self>) {
        if !self.drawer {
            return;
        }
        if !self.reveal.is_empty() {
            self.reveal.clear();
        } else if self.tab_on() == Tab::Unit {
            self.reveal.insert("the unit".into());
        } else if let Some(d) = self.chosen().and_then(|c| self.site().details.get(&c.id)) {
            self.reveal = d.env.iter().map(|(n, _)| n.clone()).collect();
        }
        cx.notify();
    }

    // ---- the disk -------------------------------------------------------------------------------

    /// Reads what lies on the disk of the computer that is looked at, while something shows it.
    /// `anew`: also if that is known already.
    pub fn read_stores(&mut self, anew: bool) {
        if !matches!(self.page, Page::Store(_)) && !self.drawer {
            return;
        }
        let s = &mut self.sites[self.at];
        if matches!(s.stores, Some(Ok(_))) && !anew {
            // It may be old: what is known stays on screen until the new comes.
        } else if self.still && s.stores.is_none() {
            s.stores = Some(Ok(crate::demo::stores(&s.key)));
        }
        if self.still {
            return;
        }
        let Some(socket) = s.machine.as_ref().and_then(Machine::socket) else { return };
        if s.stores_reading {
            s.stores_again |= anew;
            return;
        }
        s.stores_reading = true;
        let ids: Vec<String> = s.projects.iter().flat_map(|p| &p.boxes).map(|c| c.id.clone()).collect();
        let (wire, key) = (self.wire.clone(), s.key.clone());
        std::thread::spawn(move || {
            stores::read(&socket, &ids, |r| {
                let _ = wire.try_send(Wire::Stores(key.clone(), r.map_err(|e| e.to_string())));
            });
            let _ = wire.try_send(Wire::StoresRead(key));
        });
    }

    fn socket_here(&self) -> Option<std::path::PathBuf> {
        self.site().machine.as_ref().and_then(Machine::socket)
    }

    pub fn ask_picked(&mut self, cx: &mut Context<Self>) {
        let Page::Store(kind) = self.page else { return };
        let rows: Vec<_> = self.shelf(kind, cx).into_iter().filter(|r| self.picked.contains(&r.id)).collect();
        if rows.is_empty() || self.busy.is_some() {
            return;
        }
        let (n, size) = (rows.len(), rows.iter().filter_map(|r| r.size).sum::<u64>());
        let what = match (kind, n) {
            (Kind::Images, 1) => "this image".to_owned(),
            (Kind::Images, n) => format!("these {n} images"),
            (Kind::Volumes, 1) => format!("the volume {}", rows[0].name),
            (Kind::Volumes, n) => format!("these {n} volumes"),
        };
        let far = if self.site().here() { String::new() } else { format!(" on {}", self.site().name()) };
        let data = rows.iter().filter(|r| r.mind).count();
        let more = match kind {
            Kind::Images => "They can be fetched or built again, if their source is still there.".to_owned(),
            Kind::Volumes => format!("This deletes {} of data and can't be undone.", crate::words::memory(size)),
        };
        let mind = (kind == Kind::Volumes && data > 0).then(|| match (n, data) {
            (1, _) => "It may hold a database. Save a copy first if you are not sure.".to_owned(),
            (_, 1) => "One of them may hold a database. Save a copy first if you are not sure.".to_owned(),
            (_, d) => format!("{d} of them may hold a database. Save copies first if you are not sure."),
        });
        self.ask = Some(Ask {
            title: format!("Delete {what}{far}?"),
            more,
            mind,
            yes: format!("Delete {n}"),
            sign: "trash",
            go: Go::DeletePicked(kind),
        });
        cx.notify();
    }

    fn delete_picked(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let rows: Vec<_> = self.shelf(kind, cx).into_iter().filter(|r| self.picked.contains(&r.id)).collect();
        let names: Vec<String> = rows.iter().flat_map(|r| r.names.clone()).collect();
        let key = self.site().key.clone();
        self.busy = Some("Deleting".into());
        if self.still {
            self.demo_delete(kind, &names);
            return self.went(&key, kind, names, Vec::new(), cx);
        }
        let Some(socket) = self.socket_here() else {
            self.busy = None;
            return;
        };
        let wire = self.wire.clone();
        std::thread::spawn(move || {
            let (gone, left) = stores::delete(&socket, kind, &names);
            let _ = wire.try_send(Wire::Gone(key, kind, gone, left));
        });
    }

    pub fn went(
        &mut self,
        key: &str,
        kind: Kind,
        gone: Vec<String>,
        left: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        self.busy = None;
        self.picked.clear();
        let one = if kind == Kind::Images { "image" } else { "volume" };
        let many = |n: usize| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        match left.first() {
            None => self.say(format!("Deleted {}", many(gone.len())), String::new(), false, None, cx),
            Some((name, why)) => {
                let short = crate::words::short_id(name);
                let text = format!("{} could not be deleted", many(left.len()));
                self.say(text, format!("{short}: {}", act::plainly(why)), true, None, cx);
            }
        }
        if self.site().key == key {
            self.read_stores(true);
        }
    }

    pub fn copy_picked(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::Store(Kind::Volumes) || self.busy.is_some() || self.picked.is_empty() {
            return;
        }
        let rows = self.shelf(Kind::Volumes, cx).into_iter().filter(|r| self.picked.contains(&r.id));
        let names: Vec<String> = rows.map(|r| r.id).collect();
        let Some(folder) = stores::copies(&self.site().key) else { return };
        if self.still {
            return self.copied(names.len(), "~/berth-copies", None, cx);
        }
        let Some(socket) = self.socket_here() else { return };
        self.busy = Some(format!("Saving {}", if names.len() == 1 { "a copy" } else { "copies" }).into());
        let wire = self.wire.clone();
        std::thread::spawn(move || {
            let mut n = 0;
            let mut trouble = None;
            for name in &names {
                match stores::copy(&socket, name, &folder) {
                    Ok(_) => n += 1,
                    Err(e) => trouble = Some(format!("{}: {e}", crate::words::short_id(name))),
                }
            }
            let _ = wire.try_send(Wire::Copied(n, folder.to_string_lossy().into_owned(), trouble));
        });
        cx.notify();
    }

    pub fn copied(&mut self, n: usize, folder: &str, trouble: Option<String>, cx: &mut Context<Self>) {
        self.busy = None;
        let offer = (n > 0).then(|| ("Open the folder".into(), Go::Folder(folder.to_owned())));
        let copies = if n == 1 { "1 copy".to_owned() } else { format!("{n} copies") };
        match trouble {
            None => self.say(format!("Saved {copies}"), format!("In {folder}"), false, offer, cx),
            Some(why) => self.say(format!("Saved {copies}, but not all"), act::plainly(&why), true, offer, cx),
        }
    }
}
