//! Newer images: looking for them, fetching them with a card that says how far it is, and making
//! a project's containers anew from them.
//!
//! Fetching disturbs nobody, so it asks nothing. Making anew does, so it asks.

use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    Stateful, StatefulInteractiveElement as _, Styled as _, Window, base::TestSupportExt as _, div, px,
};

use crate::{
    act::What,
    app::{Berth, Page, Site, Wire},
    doing::Ask,
    doing::Of,
    finder::Go,
    hint::Hint as _,
    machine::Machine,
    motion,
    podman::{Container, Image},
    projects::Project,
    pull::{self, Far, Word},
    shelf::tidy,
    stores::Kind,
    theme::{Palette, Words as _, icon, u},
    words,
};

/// What is being fetched, or asked for.
pub struct Fetch {
    nth: u64,
    key: String,
    /// Only asking whether there are newer ones.
    looking: bool,
    names: Vec<String>,
    at: usize,
    far: Far,
    stop: pull::Stop,
    /// The project it is for.
    project: Option<String>,
}

/// How a project's containers are made anew.
#[derive(Debug, PartialEq)]
enum Way {
    /// Compose makes all of these services.
    Compose(Vec<String>),
    /// systemd does it when these start.
    Units(Vec<String>),
    /// Someone typed a command that berth does not know.
    ByHand,
}

fn way(p: &Project, behind: &[&Container]) -> Way {
    if p.boxes.iter().any(|c| c.project.is_some()) {
        let mut all: Vec<String> = p.boxes.iter().filter_map(|c| c.service.clone()).collect();
        all.sort();
        all.dedup();
        return Way::Compose(all);
    }
    let units: Vec<String> = behind.iter().filter_map(|c| c.unit.clone()).collect();
    if units.is_empty() { Way::ByHand } else { Way::Units(units) }
}

fn images(n: usize) -> String {
    format!("{n} image{}", if n == 1 { "" } else { "s" })
}

/// `web`, `web and db`, `web, db and 3 more`.
pub fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, more @ ..] => format!("{a}, {b} and {} more", more.len()),
    }
}

/// So much room a card takes at the lower edge.
pub const CARD: f32 = 66.;

/// A card that tells how far something is: `part` from 0 to 1.
pub fn card(id: &'static str, sign: &'static str, text: String, more: String, part: f32, p: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Status)
        .aria_label(format!("{text}, {more}"))
        .occlude()
        .w(u(400.))
        .max_w_full()
        .row()
        .gap(u(12.))
        .pl(u(16.))
        .pr(u(8.))
        .py(u(10.))
        .rounded(px(11.))
        .border_1()
        .border_color(p.line)
        .bg(p.raise)
        .shadow(p.shadow())
        .child(icon(sign, 18.).text_color(p.soft))
        .child(
            div()
                .rest()
                .col()
                .gap(u(6.))
                .child(
                    div()
                        .row()
                        .gap(u(10.))
                        .child(div().rest().truncate().font_weight(FontWeight::SEMIBOLD).child(text))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text(12.5)
                                .text_color(p.soft)
                                .font_features(crate::theme::tnum())
                                .child(more),
                        ),
                )
                .child(
                    div()
                        .h(px(3.))
                        .rounded(px(2.))
                        .bg(p.line)
                        .child(div().h_full().rounded(px(2.)).bg(p.ink).w(gpui_kit::relative(part.clamp(0., 1.)))),
                ),
        )
}

/// The small x that ends it.
pub fn stop_sign(id: &'static str, p: &Palette) -> Stateful<Div> {
    let hover = p.sel;
    div()
        .id(id)
        .role(Role::Button)
        .hint("Stop", None)
        .flex_shrink_0()
        .size(u(28.))
        .middle()
        .rounded(px(7.))
        .hover(move |s| s.bg(hover))
        .child(icon("x", 15.).text_color(p.faint))
}

pub fn at_foot(card: Stateful<Div>, bottom: f32, v: f32) -> AnyElement {
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(u(bottom))
        .px(u(20.))
        .flex()
        .justify_center()
        .child(motion::rise_by(card, v, motion::RISE).test_support())
        .into_any_element()
}

impl Site {
    /// What the names of images lead to now.
    pub fn know(&mut self, images: &[Image]) {
        self.newest = pull::names(images);
        self.newer.retain(|n| images.iter().any(|i| i.names.contains(n)));
    }

    /// The containers of a project that run an older image than the one that has its name now.
    pub fn behind<'a>(&'a self, p: &'a Project) -> Vec<&'a Container> {
        // One that is not there runs no image, neither old nor new.
        let there = p.boxes.iter().filter(|c| !c.image_id.is_empty());
        there.filter(|c| self.newest.get(&c.image).is_some_and(|id| *id != c.image_id)).collect()
    }
}

impl Berth {
    /// The next step to the newest: for the chosen project, or on the page of images for all.
    pub fn newer(&mut self, cx: &mut Context<Self>) {
        match self.page {
            Page::Projects => {
                if let Some(name) = self.site().project.clone() {
                    self.update(self.at, &name, cx);
                }
            }
            Page::Store(Kind::Images) => {
                let mut names: Vec<String> = self.site().newer.iter().cloned().collect();
                names.sort();
                if names.is_empty() { self.look_for_newer(cx) } else { self.fetch(self.at, names, None, cx) }
            }
            Page::Store(Kind::Volumes) => {}
        }
    }

    /// Fetches what is newer for a project; if that was done, asks whether to make it anew.
    pub fn update(&mut self, i: usize, project: &str, cx: &mut Context<Self>) {
        let s = &self.sites[i];
        let Some(p) = s.projects.iter().find(|p| p.name == project) else { return };
        if !s.behind(p).is_empty() {
            return self.ask_anew(i, project, cx);
        }
        let mut names: Vec<String> = p.boxes.iter().map(|c| c.image.clone()).filter(|n| pull::fetchable(n)).collect();
        names.sort();
        names.dedup();
        if names.is_empty() {
            let more = "Its images were built here, or are held to one version.".to_owned();
            return self.say(format!("There is nothing to fetch for {project}"), more, false, None, cx);
        }
        self.fetch(i, names, Some(project.to_owned()), cx);
    }

    fn look_for_newer(&mut self, cx: &mut Context<Self>) {
        let Some(Ok(stores)) = &self.site().stores else { return };
        let mut all: Vec<(String, Vec<String>)> = stores
            .images
            .iter()
            .flat_map(|i| i.names.iter().map(|n| (n.clone(), i.digests.clone())))
            .filter(|(n, _)| pull::fetchable(n))
            .collect();
        all.sort();
        if all.is_empty() {
            return self.say("No image here is from a registry".into(), String::new(), false, None, cx);
        }
        let names = all.iter().map(|(n, _)| n.clone()).collect();
        self.begin_fetch(self.at, names, None, true, cx, move |socket, stop, tell| {
            pull::look(socket, &all, stop, tell)
        });
    }

    pub fn fetch(&mut self, i: usize, names: Vec<String>, project: Option<String>, cx: &mut Context<Self>) {
        let all = names.clone();
        self.begin_fetch(i, names, project, false, cx, move |socket, stop, tell| pull::fetch(socket, &all, stop, tell));
    }

    fn begin_fetch(
        &mut self,
        i: usize,
        names: Vec<String>,
        project: Option<String>,
        looking: bool,
        cx: &mut Context<Self>,
        work: impl FnOnce(&std::path::Path, &pull::Stop, &(dyn Fn(Word) + Sync)) + Send + 'static,
    ) {
        if self.fetch.is_some() {
            return self.say("Images are being fetched already".into(), String::new(), false, None, cx);
        }
        let s = &self.sites[i];
        let socket = s.machine.as_ref().and_then(Machine::socket);
        if socket.is_none() && !self.still {
            return self.say(format!("{} is not connected", s.name()), String::new(), true, None, cx);
        }
        self.last_fetch += 1;
        let (nth, stop) = (self.last_fetch, pull::Stop::default());
        self.notice = None;
        self.fetch = Some(Fetch {
            nth,
            key: s.key.clone(),
            looking,
            names,
            at: 0,
            far: Far::default(),
            stop: stop.clone(),
            project,
        });
        match socket {
            Some(socket) if !self.still => {
                let wire = self.wire.clone();
                std::thread::spawn(move || {
                    work(&socket, &stop, &|w| {
                        let _ = wire.try_send(Wire::Fetch(nth, w));
                    });
                });
            }
            _ => self.demo_fetch(nth, cx),
        }
        cx.notify();
    }

    pub fn stop_fetching(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = &self.fetch {
            f.stop.stop();
            if self.still {
                let over = if f.looking {
                    Word::Looked(pull::Looked { stopped: true, ..Default::default() })
                } else {
                    Word::Fetched(pull::Fetched { stopped: true, ..Default::default() })
                };
                self.fetched(f.nth, over, cx);
            }
        }
    }

    /// What is fetched for the demo: the computer, the names, and whether it only asks.
    pub fn fetching(&self, nth: u64) -> Option<(&str, &[String], bool)> {
        self.fetch.as_ref().filter(|f| f.nth == nth).map(|f| (f.key.as_str(), f.names.as_slice(), f.looking))
    }

    pub fn fetched(&mut self, nth: u64, w: Word, cx: &mut Context<Self>) {
        let Some(f) = self.fetch.as_mut().filter(|f| f.nth == nth) else { return };
        let i = self.sites.iter().position(|s| s.key == f.key);
        match w {
            Word::At(at, far) => (f.at, f.far) = (at, far),
            Word::Looked(l) => {
                self.fetch = None;
                if let Some(i) = i {
                    self.looked(i, l, cx);
                }
            }
            Word::Fetched(got) => {
                let project = f.project.take();
                self.fetch = None;
                if let Some(i) = i {
                    self.got(i, got, project, cx);
                }
            }
        }
        cx.notify();
    }

    fn looked(&mut self, i: usize, l: pull::Looked, cx: &mut Context<Self>) {
        let n = l.newer.len();
        self.sites[i].newer = l.newer.into_iter().collect();
        if l.stopped {
            return;
        }
        let more = match l.unknown.as_slice() {
            [] => String::new(),
            [(name, why)] => format!("{} is not known: {}", tidy(name), pull::plainly(why)),
            [(name, why), more @ ..] => {
                format!("{} and {} more are not known: {}", tidy(name), more.len(), pull::plainly(why))
            }
        };
        let text = match (n, l.same) {
            (0, 0) => "None could be compared".to_owned(),
            (0, 1) => "The image is the newest".into(),
            (0, s) => format!("All {s} images are the newest"),
            (1, _) => "1 image has a newer one".into(),
            (n, _) => format!("{n} images have a newer one"),
        };
        let offer = (n > 0 && i == self.at).then(|| (format!("Fetch {n}").into(), Go::FetchNewer(i)));
        self.say(text, more, n == 0 && l.same == 0, offer, cx);
    }

    fn got(&mut self, i: usize, got: pull::Fetched, project: Option<String>, cx: &mut Context<Self>) {
        let s = &mut self.sites[i];
        if let Some(images) = &got.images {
            s.know(images);
        }
        s.newer.retain(|n| !got.new.contains(n) && !got.same.contains(n));
        // One that was fetched by its name says nothing of the other images.
        let one = match (&project, got.new.as_slice(), got.same.as_slice()) {
            (None, [one], []) | (None, [], [one]) => Some(one),
            _ => None,
        };
        // Whose containers still run the older ones, of all or of the one it was for.
        let older = |p: &&Project| s.behind(p).iter().any(|c| one.is_none_or(|n| c.image == *n));
        let behind: Vec<String> = s
            .projects
            .iter()
            .filter(|p| project.as_ref().is_none_or(|x| p.name == *x))
            .filter(older)
            .map(|p| p.name.clone())
            .collect();
        if i == self.at {
            self.read_stores(true);
        }
        let new = got.new.len();
        if got.stopped {
            let more = if new > 0 { format!("{} came before that", images(new)) } else { String::new() };
            return self.say("Stopped fetching".into(), more, false, None, cx);
        }
        if let Some((name, why)) = got.failed.first() {
            let more = match got.failed.len() {
                1 => pull::plainly(why),
                n => format!("{}. {} more had trouble", pull::plainly(why), n - 1),
            };
            return self.say(format!("{} could not be fetched", tidy(name)), more, true, None, cx);
        }
        let text = match (&project, new) {
            (Some(_), 0) if !behind.is_empty() => "The newest images are here already".to_owned(),
            (Some(p), 0) => format!("{p} has the newest images"),
            (None, 0) => "It was the newest already".into(),
            (_, 1) => format!("Fetched {}", tidy(&got.new[0])),
            (_, n) => format!("Fetched {}", images(n)),
        };
        let (more, offer) = match behind.as_slice() {
            // Most likely it was fetched to be run.
            [] => (String::new(), one.map(|n| ("Run it".into(), Go::Run(i, n.clone())))),
            [one] => (
                format!("{one} still runs the older"),
                Some((format!("Make {one} anew").into(), Go::Anew(i, one.clone()))),
            ),
            all => (format!("{} still run the older. N in each makes it anew", list(all)), None),
        };
        self.say(text, more, false, offer, cx);
    }

    // ---- made anew ------------------------------------------------------------------------------

    pub fn ask_anew(&mut self, i: usize, project: &str, cx: &mut Context<Self>) {
        let s = &self.sites[i];
        let Some((at, p)) = s.projects.iter().enumerate().find(|(_, p)| p.name == project) else { return };
        let behind = s.behind(p);
        let short = |c: &&Container| {
            let b = p.boxes.iter().position(|x| x.id == c.id).unwrap_or(0);
            s.shorts[at][b].to_string()
        };
        let names: Vec<String> = behind.iter().map(short).collect();
        if names.is_empty() {
            return;
        }
        let lost = "Volumes stay. What was written inside the containers and not in a volume is lost, and so are the \
                    logs.";
        let runs = if names.len() == 1 { "runs an older image" } else { "run older images" };
        let who = list(&names);
        let more = match way(p, &behind) {
            Way::Compose(all) if self.folder_of(i, project).is_some() => format!(
                "{who} {runs}. Compose makes {} anew, in a terminal. {lost}",
                if all.len() == 1 { "it".to_owned() } else { format!("all {}", all.len()) }
            ),
            Way::Units(_) => format!("{who} {runs}. systemd starts them again with the newer. {lost}"),
            _ => {
                let more = "Berth does not know the command they were made with. Delete them and run it again.";
                return self.say(format!("{who} {runs}"), more.into(), false, None, cx);
            }
        };
        let mut mind = Vec::new();
        let data: Vec<String> = behind.iter().filter(|c| words::database(&c.image)).map(short).collect();
        if !data.is_empty() {
            let (hold, of) =
                if data.len() == 1 { ("holds a database", "its volume") } else { ("hold databases", "their volumes") };
            mind.push(format!("{} {hold}. Save a copy of {of} first if you are not sure.", list(&data)));
        }
        if !p.live() {
            mind.push("It is stopped now, and runs afterwards.".into());
        }
        let far = if s.here() { String::new() } else { format!(" on {}", s.name()) };
        self.ask = Some(Ask {
            title: format!("Make {project}{far} anew?"),
            more,
            mind: (!mind.is_empty()).then(|| mind.join(" ")),
            yes: "Make anew".into(),
            sign: "refresh-cw",
            go: Go::Anew(i, project.to_owned()),
        });
        cx.notify();
    }

    /// The question was answered with yes.
    pub fn anew(&mut self, i: usize, project: &str, cx: &mut Context<Self>) {
        if self.still {
            return self.demo_anew(i, project, cx);
        }
        let s = &self.sites[i];
        let Some(p) = s.projects.iter().find(|p| p.name == project) else { return };
        match way(p, &s.behind(p)) {
            Way::Compose(services) => self.compose(i, project, Some(services), cx),
            Way::Units(units) => {
                let boxes = p.boxes.iter().filter(|c| c.unit.as_ref().is_some_and(|u| units.contains(u)));
                let ids = boxes.map(|c| c.id.clone()).collect();
                self.begin(i, What::Restart, Of::These(ids, project.to_owned()), cx);
            }
            Way::ByHand => {}
        }
    }

    // ---- the card -------------------------------------------------------------------------------

    pub fn fetch_layer(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = self.fetch_shown.tick(self.fetch.is_some(), motion::POP_IN, motion::POP_OUT, window, cx)?;
        let f = self.fetch.as_ref()?;
        let n = f.names.len();
        let far = if self.site().key == f.key {
            String::new()
        } else if f.key.is_empty() {
            " on This laptop".into()
        } else {
            format!(" on {}", f.key)
        };
        let (text, more, part) = if f.looking {
            ("Asking for newer images".to_owned(), format!("{} of {n}{far}", f.at), f.at as f32 / n.max(1) as f32)
        } else {
            let part = if f.far.of == 0 { 0. } else { f.far.done as f32 / f.far.of as f32 };
            let mut more = Vec::new();
            if f.far.bytes {
                more.push(format!("{} of {}", words::memory(f.far.done), words::memory(f.far.of)));
            }
            if n > 1 {
                more.push(format!("image {} of {n}", f.at + 1));
            }
            let name = f.names.get(f.at).map_or("", |n| tidy(n));
            (format!("Fetching {name}"), format!("{}{far}", more.join(", ")), part)
        };
        let card = card("fetch", "arrow-down", text, more, part, p).child(
            stop_sign("fetch-stop", p)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_fetching(cx)))
                .test_support(),
        );
        Some(at_foot(card, self.over_foot(), v))
    }

    /// How far above the lower edge a card has to be: the page may have its own buttons there.
    pub fn over_foot(&self) -> f32 {
        let foot = matches!(self.page, Page::Store(_)) && (!self.picked.is_empty() || self.busy.is_some());
        if foot { 100. } else { 32. }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::tests::boxed;

    #[test]
    fn compose_goes_before_systemd_and_a_command_is_not_guessed() {
        let of = |boxes: Vec<Container>| Project { name: "p".into(), about: String::new(), boxes };
        let mut made = boxed("web", Some("p"), &[], true);
        made.service = Some("web".into());
        made.unit = Some("podman-compose@p.service".into());
        let p = of(vec![made]);
        assert_eq!(way(&p, &[&p.boxes[0]]), Way::Compose(vec!["web".into()]));
        let mut unit = boxed("db", None, &[], true);
        unit.unit = Some("db.service".into());
        let p = of(vec![unit, boxed("hand", None, &[], true)]);
        assert_eq!(way(&p, &[&p.boxes[0], &p.boxes[1]]), Way::Units(vec!["db.service".into()]));
        assert_eq!(way(&p, &[&p.boxes[1]]), Way::ByHand);
    }

    #[test]
    fn long_lists_are_cut_short() {
        let of = |n: usize| list(&["a", "b", "c", "d", "e"][..n].iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!([of(1), of(2), of(3), of(5)], ["a", "a and b", "a, b and c", "a, b and 3 more"]);
    }
}
