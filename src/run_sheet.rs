//! The sheet in which a new container is described, and what becomes of it.

use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, InteractiveElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    base::TestSupportExt as _,
    component::input::{InputEvent, InputState, TextareaState},
    div,
};

use crate::{
    act,
    app::{Berth, Page, Site, Wire},
    finder::Go,
    machine::Machine,
    motion,
    run_image::{self as run, Plan, Taken, Wants},
    sheet::{self, Field, MOST, Note, mind, note},
    shelf::tidy,
    stores::Kind,
    theme::{Palette, Words as _, button, key, keys, u},
    words,
};

/// What was written: name, ports, places, variables, command.
type Written = [String; 5];

pub struct RunSheet {
    nth: u64,
    /// Its computer.
    key: String,
    image: String,
    pub name: Entity<InputState>,
    pub ports: Entity<TextareaState>,
    pub places: Entity<TextareaState>,
    pub vars: Entity<TextareaState>,
    pub command: Entity<InputState>,
    /// What stood there before anybody wrote.
    begun: Written,
    /// What the image says of itself has come, and is not in the fields yet.
    wants: Option<Wants>,
    /// While there is no window to write in.
    kept: Option<Written>,
    /// Why it did not run.
    pub trouble: Option<String>,
    pub busy: bool,
    /// Esc was pressed once with something written.
    warned: bool,
    _subs: Vec<Subscription>,
}

impl RunSheet {
    fn written(&self, cx: &Context<Berth>) -> Written {
        let (line, lines) = (
            |t: &Entity<InputState>| t.read(cx).value().to_string(),
            |t: &Entity<TextareaState>| t.read(cx).value().to_string(),
        );
        [line(&self.name), lines(&self.ports), lines(&self.places), lines(&self.vars), line(&self.command)]
    }
}

/// A container that berth made, until it is in the list.
pub struct Awaited {
    key: String,
    id: String,
    name: String,
}

impl Site {
    /// What a new container may not have, or not at the same time.
    fn taken(&self) -> Taken {
        let boxes = || self.projects.iter().flat_map(|p| &p.boxes);
        let ports = boxes().filter(|c| c.up()).flat_map(|c| c.ports.iter().map(|p| (p.host, c.name.clone())));
        let volumes = match &self.stores {
            Some(Ok(s)) => s.volumes.iter().map(|v| v.name.clone()).collect(),
            _ => Vec::new(),
        };
        Taken { names: boxes().map(|c| c.name.clone()).collect(), ports: ports.collect(), volumes }
    }
}

/// What is wrong with the lines of a field, or all of them read.
fn read<T>(text: &str, one: impl Fn(&str) -> Result<T, String>) -> Result<Vec<T>, (usize, String)> {
    run::lines(text).map(|(i, l)| one(l).map_err(|why| (i + 1, why))).collect()
}

fn plan(image: &str, w: &Written, home: &str) -> Result<Plan, String> {
    let of = |what: &str| {
        let what = what.to_owned();
        move |(line, why): (usize, String)| format!("Line {line} of the {what}: {why}")
    };
    let name = w[0].trim();
    if !name.is_empty() && !run::named(name) {
        return Err("The name may have letters, digits, and _ . - after the first".into());
    }
    Ok(Plan {
        image: image.into(),
        name: name.into(),
        ports: read(&w[1], run::port).map_err(of("ports"))?,
        places: read(&w[2], |l| run::place(l, home)).map_err(of("folders and volumes"))?,
        vars: read(&w[3], run::var).map_err(of("variables"))?,
        command: run::words(&w[4])?,
    })
}

/// What stands beside each field.
fn notes(w: &Written, s: &Site, taken: &Taken) -> [Vec<Note>; 5] {
    let home = s.home();
    let on = if s.here() { "this laptop".to_owned() } else { s.key.clone() };
    let name = match w[0].trim() {
        "" => note("Podman finds one"),
        n if !run::named(n) => mind("letters, digits, and _ . -"),
        n if taken.names.iter().any(|t| t == n) => mind("another container has it"),
        _ => note(""),
    };
    let each = |text: &str, one: &dyn Fn(&str) -> Note| -> Vec<Note> {
        text.split('\n')
            .map(str::trim)
            .map(|l| if l.is_empty() || l.starts_with('#') { note("") } else { one(l) })
            .collect()
    };
    let port = |l: &str| match run::port(l) {
        Err(why) => mind(why),
        Ok(p) => match taken.ports.iter().find(|(n, _)| *n == p.host) {
            Some((n, who)) => mind(format!("{who} has {n} now")),
            None if p.open() => mind("open to the network"),
            None => note(format!("only on {on}")),
        },
    };
    let place = |l: &str| match run::place(l, home) {
        Err(why) => mind(why),
        Ok(p) => {
            let only = if p.how.iter().any(|h| h == "ro") { ", only to read" } else { "" };
            if p.folder() {
                note(format!("a folder of {on}{only}"))
            } else if taken.volumes.contains(&p.from) {
                note(format!("a volume that is there{only}"))
            } else {
                note(format!("a new volume{only}"))
            }
        }
    };
    let var = |l: &str| match run::var(l) {
        Err(why) => mind(why),
        Ok(_) => note(""),
    };
    let command = match run::words(&w[4]) {
        Err(_) => mind("a quote does not end"),
        Ok(all) if all.is_empty() => note("as the image says"),
        Ok(_) => note("instead of the image's own"),
    };
    let or = |mut all: Vec<Note>, none: &str| {
        if all.iter().all(|n| n.text.is_empty()) && all.len() == 1 {
            all[0] = note(none);
        }
        all
    };
    [
        vec![name],
        or(each(&w[1], &port), if w[1].trim().is_empty() { "8080:80, one in a line" } else { "" }),
        or(each(&w[2], &place), if w[2].trim().is_empty() { "data:/data or ~/src:/src:ro" } else { "" }),
        or(each(&w[3], &var), if w[3].trim().is_empty() { "NAME=value, or a whole .env" } else { "" }),
        vec![command],
    ]
}

impl Berth {
    /// R on the page of images: the one at the cursor.
    pub fn run_this(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Store(Kind::Images) || self.busy.is_some() {
            return;
        }
        if let Some(r) = self.shelf(Kind::Images, cx).get(self.shelf_at) {
            let image = r.names[0].clone();
            self.open_run(self.at, &image, window, cx);
        }
    }

    /// The sheet for a new container from this image.
    pub fn open_run(&mut self, i: usize, image: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet() || self.finder.is_some() || self.ask.is_some() {
            return;
        }
        let s = &self.sites[i];
        let socket = s.machine.as_ref().and_then(Machine::socket);
        if socket.is_none() && !self.still {
            return self.say(format!("{} is not connected", s.name()), String::new(), true, None, cx);
        }
        let (key, name) = (s.key.clone(), run::name_for(image, &s.taken()));
        self.notice = None;
        self.last_run += 1;
        let nth = self.last_run;
        let begun = [name, String::new(), String::new(), String::new(), String::new()];
        let sheet = Self::run_sheet(nth, key, image.to_owned(), begun.clone(), begun, window, cx);
        self.run = Some(sheet);
        match socket {
            Some(socket) if !self.still => {
                let (wire, image) = (self.wire.clone(), image.to_owned());
                std::thread::spawn(move || {
                    let got = run::wants(&socket, &image).map_err(|e| e.to_string());
                    let _ = wire.try_send(Wire::Wants(nth, got));
                });
            }
            _ => self.wanted(nth, Ok(crate::demo::wants(image)), cx),
        }
        cx.notify();
    }

    fn run_sheet(
        nth: u64,
        key: String,
        image: String,
        begun: Written,
        now: Written,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> RunSheet {
        let [name, ports, places, vars, command] = now;
        let line = |t: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).default_value(t))
        };
        let lines = |t: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, MOST).soft_wrap(false).default_value(t))
        };
        let (name, command) = (line(name, window, cx), line(command, window, cx));
        let (ports, places, vars) = (lines(ports, window, cx), lines(places, window, cx), lines(vars, window, cx));
        let mut subs = Vec::new();
        for t in [&name, &command] {
            subs.push(cx.subscribe(t, |this, _, e: &InputEvent, cx| this.run_written(e, cx)));
        }
        for t in [&ports, &places, &vars] {
            subs.push(cx.subscribe(t, |this, _, e: &InputEvent, cx| this.run_written(e, cx)));
        }
        name.update(cx, |t, cx| {
            let end = t.value().len();
            t.set_selected_range(end..end, cx);
            t.focus(window, cx);
        });
        RunSheet {
            nth,
            key,
            image,
            name,
            ports,
            places,
            vars,
            command,
            begun,
            wants: None,
            kept: None,
            trouble: None,
            busy: false,
            warned: false,
            _subs: subs,
        }
    }

    fn run_written(&mut self, e: &InputEvent, cx: &mut Context<Self>) {
        if let Some(r) = self.run.as_mut().filter(|_| matches!(e, InputEvent::Change)) {
            // What was wrong may be right now.
            (r.trouble, r.warned) = (None, false);
            cx.notify();
        }
    }

    /// What the image says of itself came.
    pub fn wanted(&mut self, nth: u64, got: Result<Wants, String>, cx: &mut Context<Self>) {
        let Some(r) = self.run.as_mut().filter(|r| r.nth == nth) else { return };
        match got {
            Ok(w) => r.wants = Some(w),
            Err(why) => r.trouble = Some(act::plainly(&why)),
        }
        cx.notify();
    }

    /// It is put where nothing was written yet.
    fn fill_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = &mut self.run else { return };
        let Some(wants) = r.wants.take() else { return };
        let Some(s) = self.sites.iter().find(|s| s.key == r.key) else { return };
        let (ports, places) = run::begin_with(&wants, &r.begun[0], &s.taken());
        for (t, new, k) in [(&r.ports, ports, 1), (&r.places, places, 2)] {
            if t.read(cx).value().is_empty() {
                t.update(cx, |t, cx| t.set_value(new.clone(), window, cx));
                r.begun[k] = new;
            }
        }
    }

    /// Before the window goes: what was written is not lost with it.
    pub fn keep_run(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = &self.run {
            let kept = r.written(cx);
            if let Some(r) = &mut self.run {
                r.kept = Some(kept);
            }
        }
    }

    pub fn run_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(r) = self.run.take() {
            let now = r.kept.unwrap_or_else(|| r.begun.clone());
            let mut new = Self::run_sheet(r.nth, r.key, r.image, r.begun, now, window, cx);
            (new.wants, new.trouble, new.busy) = (r.wants, r.trouble, r.busy);
            self.run = Some(new);
        }
    }

    /// Esc: what is written goes only when it is pressed twice.
    pub fn leave_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.run.as_ref().filter(|r| !r.busy) else { return };
        let changed = r.written(cx) != r.begun;
        let Some(r) = &mut self.run else { return };
        if changed && !std::mem::replace(&mut r.warned, true) {
            r.trouble = Some("Nothing runs yet. Esc once more throws away what you wrote".into());
        } else {
            self.run = None;
            self.rest(window, cx);
        }
        cx.notify();
    }

    /// Ctrl Enter: makes the container and starts it.
    pub fn do_run(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.run.as_ref().filter(|r| !r.busy) else { return };
        let Some(i) = self.sites.iter().position(|s| s.key == r.key) else { return };
        let (nth, plan) = (r.nth, plan(&r.image, &r.written(cx), self.sites[i].home()));
        let Some(r) = &mut self.run else { return };
        cx.notify();
        let plan = match plan {
            Ok(p) => p,
            Err(why) => {
                r.trouble = Some(why);
                return;
            }
        };
        (r.busy, r.trouble, r.warned) = (true, None, false);
        if self.still {
            let done = self.demo_container(i, &plan, cx);
            return self.ran(nth, done, cx);
        }
        let Some(socket) = self.sites[i].machine.as_ref().and_then(Machine::socket) else {
            return self.ran(nth, Err(format!("{} is not connected", self.sites[i].name())), cx);
        };
        let (wire, key) = (self.wire.clone(), self.sites[i].key.clone());
        std::thread::spawn(move || {
            let done = run::run(&socket, &plan).map_err(|e| act::plainly(&e.to_string()));
            let id = done.as_ref().ok().cloned();
            let _ = wire.try_send(Wire::Ran(nth, done));
            if let Some(id) = id
                && let Some(code) = run::ended(&socket, &id)
            {
                let _ = wire.try_send(Wire::EndedAtOnce(key, id, code));
            }
        });
    }

    pub fn ran(&mut self, nth: u64, done: Result<String, String>, cx: &mut Context<Self>) {
        let Some(r) = self.run.as_mut().filter(|r| r.nth == nth) else { return };
        r.busy = false;
        cx.notify();
        match done {
            Err(why) => r.trouble = Some(why),
            Ok(id) => {
                let name = r.written(cx)[0].trim().to_owned();
                self.awaited = Some(Awaited { key: r.key.clone(), id, name });
                self.run = None;
                self.unwritten = true;
                self.meet(cx);
            }
        }
    }

    /// The container that was made is in the list: it is chosen, and open with its logs.
    pub fn meet(&mut self, cx: &mut Context<Self>) {
        let Some(a) = &self.awaited else { return };
        let Some(i) = self.sites.iter().position(|s| s.key == a.key) else { return };
        let Some((q, b)) = self.sites[i].find(&a.id) else { return };
        let c = self.sites[i].projects[q].boxes[b].clone();
        self.awaited = None;
        self.go_to(i, cx);
        self.choose_box(&c.id, cx);
        self.tab = crate::app::Tab::Logs;
        self.open_box(cx);
        let offer = self.link_of(&c).map(|a| (format!("Open {a}").into(), Go::Open(a)));
        self.say(format!("{} runs", c.name), String::new(), false, offer, cx);
    }

    /// Its program ended as soon as it had begun.
    pub fn ended_at_once(&mut self, key: &str, id: &str, code: i32, cx: &mut Context<Self>) {
        let Some(i) = self.sites.iter().position(|s| s.key == key) else { return };
        let waited = self.awaited.as_ref().filter(|a| a.id == id).map(|a| a.name.clone());
        let name = self.sites[i].short(id).map(|n| n.to_string()).or(waited).unwrap_or_default();
        let offer = Some(("See its logs".into(), Go::Box(i, id.to_owned())));
        if code == 0 {
            self.say(format!("{name} did its work and has ended"), String::new(), false, offer, cx);
        } else {
            let more = format!("It ended with error {code}. Its logs may say why");
            self.say(format!("{name} does not run"), more, true, offer, cx);
        }
    }

    /// Ctrl Enter, whichever sheet is open.
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if self.run.is_some() { self.do_run(cx) } else { self.do_build(cx) }
    }

    /// Whether something is being written in a sheet: it has the window for itself.
    pub fn sheet(&self) -> bool {
        self.edit.is_some() || self.run.is_some() || self.build.as_ref().is_some_and(|b| b.open)
    }

    pub fn run_layer(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.fill_run(window, cx);
        let v = self.run_shown.tick(self.run.is_some(), motion::DIALOG_IN, motion::DIALOG_OUT, window, cx)?;
        let Some(r) = &self.run else { return Some(sheet::layer("run-smoke", None, v, p, window)) };
        let s = self.sites.iter().find(|s| s.key == r.key)?;
        let far = if s.here() { String::new() } else { format!(" on {}", s.name()) };
        let written = r.written(cx);
        let [name, ports, places, vars, command] = notes(&written, s, &s.taken());
        let shown = words::short_id(tidy(&r.image));
        let field = |name, of, notes| sheet::field(name, of, notes, r.busy, p, cx);
        let word = match (&r.trouble, r.busy) {
            (Some(t), _) => t.clone(),
            (_, true) => "Podman makes it and starts it".into(),
            _ => String::new(),
        };
        let card = sheet::card("run-sheet", format!("Run {shown}{far}"), "A new container from this image.".into(), p)
            .child(
                div()
                    .id("run-fields")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(u(22.))
                    .pt(u(8.))
                    .pb(u(14.))
                    .col()
                    .gap(u(12.))
                    .child(field("Name", Field::Line(&r.name), name))
                    .child(field("Ports", Field::Lines(&r.ports), ports))
                    .child(field("Folders, volumes", Field::Lines(&r.places), places))
                    .child(field("Variables", Field::Lines(&r.vars), vars))
                    .child(field("Command", Field::Line(&r.command), command)),
            )
            .child(
                sheet::foot("run-word", word.into(), r.trouble.is_some(), p)
                    .child(
                        button("run-no", None, Some("Close".into()), false, p)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.leave_run(window, cx)))
                            .child(key("Esc", p))
                            .test_support(),
                    )
                    .child(
                        button("run-yes", Some("play"), Some("Run".into()), true, p)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.do_run(cx)))
                            .child(div().opacity(0.7).text(11.5).child(keys("Ctrl Enter")))
                            .test_support(),
                    ),
            );
        Some(sheet::layer("run-smoke", Some(card), v, p, window))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_wrong_is_told_by_its_line() {
        let w = |ports: &str, vars: &str, command: &str| {
            ["web".to_owned(), ports.into(), "~/x:/x".into(), vars.into(), command.into()]
        };
        let p = plan("i", &w("# of the shop\n8080:80\n", "A=1", "serve --all"), "/home/you").unwrap();
        assert_eq!((p.ports.len(), p.places[0].from.as_str(), p.command.len()), (1, "/home/you/x", 2));
        assert_eq!(plan("i", &w("8080:80\n\n80", "", ""), "").unwrap_err(), "Line 3 of the ports: write it as 8080:80");
        assert_eq!(plan("i", &w("", "A", ""), "/h").unwrap_err(), "Line 1 of the variables: write it as NAME=value");
        assert!(plan("i", &w("", "", "a 'b"), "/h").unwrap_err().contains("quote"));
    }
}
