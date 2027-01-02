//! The sheet in which an image is built, with what the build says, and the card that stays while it goes on.

use std::ops::Range;

use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, UniformListScrollHandle, Window,
    base::TestSupportExt as _,
    component::input::{InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};

use crate::{
    app::{Berth, Wire},
    build_image::{self as build, Far, Plan, Recipe, Stop},
    fetch,
    finder::Go,
    machine::Machine,
    motion,
    podman::{self, Image},
    sheet::{self, Field, mind, note},
    shelf::tidy,
    theme::{MONO, Palette, Words as _, button, key, keys, u},
    words,
};

/// More of what a build says is not kept.
const LINES: usize = 20_000;

pub struct Build {
    nth: u64,
    /// Its computer.
    key: String,
    recipe: Recipe,
    pub image: Entity<InputState>,
    pub folder: Entity<InputState>,
    /// While there is no window to write in.
    kept: Option<[String; 2]>,
    /// The sheet is on screen; the build goes on without it.
    pub open: bool,
    /// It was begun, with this.
    plan: Option<Plan>,
    pub going: bool,
    pub trouble: Option<String>,
    pub lines: Vec<SharedString>,
    far: Option<Far>,
    stop: Stop,
    list: UniformListScrollHandle,
    _subs: Vec<Subscription>,
}

/// How a build ended: the images that are there now, or why there is no new one.
pub type Done = Result<Option<Vec<Image>>, String>;

impl Berth {
    /// Looks for files to build from. What is known stays until it has looked.
    pub fn look_for_recipes(&mut self, i: usize) {
        let s = &mut self.sites[i];
        if self.still {
            s.recipes = Some(crate::demo::recipes(&s.key));
            return;
        }
        if std::mem::replace(&mut s.recipes_reading, true) {
            return;
        }
        let folders = self.seen.folders.get(&s.key).map(|f| f.values().cloned().collect()).unwrap_or_default();
        let folders: Vec<String> = folders;
        let (wire, key) = (self.wire.clone(), s.key.clone());
        std::thread::spawn(move || {
            let got = build::find(&key, &folders).ok();
            let _ = wire.try_send(Wire::Recipes(key, got));
        });
    }

    pub fn recipes_came(&mut self, key: &str, got: Option<Vec<Recipe>>, cx: &mut Context<Self>) {
        let Some(s) = self.sites.iter_mut().find(|s| s.key == key) else { return };
        s.recipes_reading = false;
        s.recipes = Some(got.or(s.recipes.take()).unwrap_or_default());
        self.images_came(cx);
        cx.notify();
    }

    /// The sheet to build from this file.
    pub fn open_build(&mut self, i: usize, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet() || self.finder.is_some() || self.ask.is_some() {
            return;
        }
        if self.build.as_ref().is_some_and(|b| b.going) {
            self.say("An image is being built already".into(), String::new(), false, None, cx);
            return self.show_build(window, cx);
        }
        let recipe = Recipe { path: path.to_owned() };
        self.notice = None;
        self.last_build += 1;
        let s = &self.sites[i];
        let now = [recipe.image(), s.tilde(recipe.folder())];
        self.build = Some(Self::build_of(self.last_build, s.key.clone(), recipe, now, window, cx));
        cx.notify();
    }

    fn build_of(
        nth: u64,
        key: String,
        recipe: Recipe,
        now: [String; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Build {
        let [image, folder] = now.map(|t| cx.new(|cx| InputState::new(window, cx).default_value(t)));
        let subs = [&image, &folder].map(|t| {
            cx.subscribe(t, |this, _, e: &InputEvent, cx| {
                if let Some(b) = this.build.as_mut().filter(|b| !b.going && matches!(e, InputEvent::Change)) {
                    b.trouble = None;
                    cx.notify();
                }
            })
        });
        image.update(cx, |t, cx| {
            let end = t.value().len();
            t.set_selected_range(end..end, cx);
            t.focus(window, cx);
        });
        Build {
            nth,
            key,
            recipe,
            image,
            folder,
            kept: None,
            open: true,
            plan: None,
            going: false,
            trouble: None,
            lines: Vec::new(),
            far: None,
            stop: Stop::default(),
            list: UniformListScrollHandle::new(),
            _subs: subs.into(),
        }
    }

    pub fn keep_build(&mut self, cx: &mut Context<Self>) {
        if let Some(b) = &mut self.build {
            b.kept = Some([&b.image, &b.folder].map(|t| t.read(cx).value().to_string()));
        }
    }

    pub fn build_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut b) = self.build.take() {
            let now = b.kept.take().unwrap_or_default();
            let new = Self::build_of(b.nth, b.key.clone(), b.recipe.clone(), now, window, cx);
            (b.image, b.folder, b._subs) = (new.image, new.folder, new._subs);
            if !b.open {
                self.rest(window, cx);
            }
            self.build = Some(b);
        }
    }

    pub fn show_build(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(b) = &mut self.build {
            b.open = true;
            b.list.scroll_to_bottom();
            b.image.clone().update(cx, |t, cx| t.focus(window, cx));
            cx.notify();
        }
    }

    /// Esc: the sheet goes, and what is being built goes on.
    pub fn leave_build(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(b) = &mut self.build {
            b.open = false;
            if !b.going {
                self.build = None;
            }
            self.rest(window, cx);
            cx.notify();
        }
    }

    pub fn do_build(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.build.as_mut().filter(|b| b.open && !b.going) else { return };
        let Some(i) = self.sites.iter().position(|s| s.key == b.key) else { return };
        cx.notify();
        let (image, folder) = (b.image.read(cx).value(), b.folder.read(cx).value());
        let Some(image) = build::full(&image) else {
            b.trouble = Some("An image is called like bakery or shop/web:2, in small letters".into());
            return;
        };
        let folder = self.sites[i].whole(folder.trim());
        if !crate::words::absolute(&folder) {
            b.trouble = Some(
                if cfg!(windows) { "The folder begins with C:/ or ~" } else { "The folder begins with / or ~" }.into(),
            );
            return;
        }
        let plan = Plan { file: b.recipe.path.clone(), folder, image };
        (b.going, b.trouble, b.far) = (true, None, None);
        b.stop = Stop::default();
        b.lines.clear();
        b.plan = Some(plan.clone());
        let (nth, stop) = (b.nth, b.stop.clone());
        if self.still {
            return self.demo_build(nth, cx);
        }
        let (wire, key) = (self.wire.clone(), self.sites[i].key.clone());
        let socket = self.sites[i].machine.as_ref().and_then(Machine::socket);
        std::thread::spawn(move || {
            let mut last = Vec::new();
            let said = std::cell::RefCell::new(&mut last);
            let good = build::build(&key, &build::podman(), &plan, &stop, &|lines| {
                let mut said = said.borrow_mut();
                said.extend(lines.iter().cloned());
                let more = said.len().saturating_sub(60);
                said.drain(..more);
                let _ = wire.send_blocking(Wire::Building(nth, lines));
            });
            let done = match good {
                Ok(true) => Ok(socket.and_then(|s| podman::fetch(&s, "/images/json", podman::images).ok())),
                Ok(false) => Err(build::why(&last)),
                Err(e) => Err(e.to_string()),
            };
            let _ = wire.send_blocking(Wire::Built(nth, done));
        });
    }

    pub fn stop_build(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.build.as_ref().filter(|b| b.going) else { return };
        b.stop.stop();
        if self.still {
            let nth = b.nth;
            self.built(nth, Err(String::new()), cx);
        }
    }

    /// What is built for the demo.
    pub fn building_now(&self, nth: u64) -> Option<(&str, &Plan)> {
        let b = self.build.as_ref().filter(|b| b.nth == nth && b.going && !b.stop.stopped())?;
        Some((&b.key, b.plan.as_ref()?))
    }

    pub fn building(&mut self, nth: u64, lines: Vec<String>, cx: &mut Context<Self>) {
        let Some(b) = self.build.as_mut().filter(|b| b.nth == nth) else { return };
        let end = b.list.is_scrolled_to_end().unwrap_or(true);
        if let Some(far) = lines.iter().rev().find_map(|l| build::far(l)) {
            b.far = Some(far);
        }
        b.lines.extend(lines.into_iter().map(SharedString::from));
        let more = b.lines.len().saturating_sub(LINES);
        b.lines.drain(..more);
        if end {
            b.list.scroll_to_bottom();
        }
        cx.notify();
    }

    pub fn built(&mut self, nth: u64, done: Done, cx: &mut Context<Self>) {
        let Some(b) = self.build.as_mut().filter(|b| b.nth == nth && b.going) else { return };
        b.going = false;
        cx.notify();
        let Some(i) = self.sites.iter().position(|s| s.key == b.key) else {
            self.build = None;
            return;
        };
        let image = b.plan.as_ref().map(|p| p.image.clone()).unwrap_or_default();
        let name = tidy(&image).to_owned();
        let (open, stopped) = (b.open, b.stop.stopped());
        match done {
            Err(_) if stopped => {
                if open {
                    b.trouble = Some("It was stopped".into());
                } else {
                    self.build = None;
                    self.say(format!("{name} is not built: it was stopped"), String::new(), false, None, cx);
                }
            }
            Err(why) => {
                b.trouble = Some(why.clone());
                b.list.scroll_to_bottom();
                if !open {
                    let offer = Some(("Show what it said".into(), Go::ShowBuild));
                    self.say(format!("{name} could not be built"), why, true, offer, cx);
                }
            }
            Ok(images) => {
                self.build = None;
                self.unwritten |= open;
                if let Some(images) = images {
                    self.sites[i].know(&images);
                }
                if i == self.at {
                    self.read_stores(true);
                }
                let s = &self.sites[i];
                let older = |p: &&crate::projects::Project| s.behind(p).iter().any(|c| c.image == image);
                let behind: Vec<String> = s.projects.iter().filter(older).map(|p| p.name.clone()).collect();
                let (more, offer) = match behind.as_slice() {
                    [] => (String::new(), ("Run it".into(), Go::Run(i, image))),
                    [one, ..] => (
                        format!(
                            "{} still {} the older",
                            fetch::list(&behind),
                            if behind.len() == 1 { "runs" } else { "run" }
                        ),
                        (format!("Make {one} anew").into(), Go::Anew(i, one.clone())),
                    ),
                };
                self.say(format!("Built {name}"), more, false, Some(offer), cx);
            }
        }
    }

    pub fn build_card(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let on = self.building_apart();
        let v = self.build_card_shown.tick(on, motion::POP_IN, motion::POP_OUT, window, cx)?;
        let b = self.build.as_ref().filter(|_| on)?;
        let name = b.plan.as_ref().map(|p| tidy(&p.image).to_owned()).unwrap_or_default();
        let far = if self.site().key == b.key {
            String::new()
        } else if b.key.is_empty() {
            " on This laptop".into()
        } else {
            format!(" on {}", b.key)
        };
        let more = format!("{}{far}", b.far.map(step).unwrap_or_default());
        let part = b.far.map_or(0., |f| f.part());
        let card = fetch::card("build", "hammer", format!("Building {name}"), more, part, p)
            .cursor_pointer()
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.show_build(window, cx)))
            .child(
                fetch::stop_sign("build-stop", p)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.stop_build(cx);
                    }))
                    .test_support(),
            );
        let bottom = self.over_foot() + if self.fetch.is_some() { fetch::CARD } else { 0. };
        Some(fetch::at_foot(card, bottom, v))
    }

    /// Something is being built, and its sheet is not open.
    pub fn building_apart(&self) -> bool {
        self.build.as_ref().is_some_and(|b| b.going && !b.open)
    }

    pub fn build_layer(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.build.as_ref().is_some_and(|b| b.open);
        let v = self.build_shown.tick(open, motion::DIALOG_IN, motion::DIALOG_OUT, window, cx)?;
        let Some(b) = self.build.as_ref().filter(|b| b.open) else {
            return Some(sheet::layer("build-smoke", None, v, p, window));
        };
        let s = self.sites.iter().find(|s| s.key == b.key)?;
        let far = if s.here() { String::new() } else { format!(" on {}", s.name()) };
        let written = b.image.read(cx).value();
        let image = match build::full(&written) {
            None => mind("such as bakery or shop/web:2"),
            Some(full) => match s.newest.contains_key(&full) {
                true => note("the one that is there loses this name"),
                false => note(if full.starts_with("localhost/") { "" } else { "named after its registry" }),
            },
        };
        let begun = b.plan.is_some();
        let (what, mindful) = match (&b.trouble, b.going) {
            (Some(t), _) => (t.clone(), true),
            (_, true) => (b.far.map_or("Podman reads the file".to_owned(), step), false),
            _ => (String::new(), false),
        };
        let (faint, ink, soft) = (p.faint, p.ink, p.soft);
        let lines = uniform_list(
            "build-lines",
            b.lines.len(),
            cx.processor(move |this: &mut Self, range: Range<usize>, _, _| {
                let Some(b) = &this.build else { return Vec::new() };
                let row = |l: &SharedString| {
                    let step = build::far(l).is_some();
                    let error = l.starts_with("Error: ") || words::trouble(l);
                    div()
                        .h(u(20.))
                        .px(u(22.))
                        .whitespace_nowrap()
                        .when(step, |d| d.font_weight(FontWeight::BOLD))
                        .text_color(if step || error {
                            ink
                        } else if l.starts_with("--> ") {
                            faint
                        } else {
                            soft
                        })
                        .child(l.clone())
                };
                b.lines.get(range).unwrap_or_default().iter().map(row).collect::<Vec<_>>()
            }),
        )
        .with_width_from_item((0..b.lines.len()).max_by_key(|i| b.lines[*i].len()))
        .with_horizontal_sizing_behavior(gpui_kit::ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&b.list)
        .size_full()
        .font_family(MONO)
        .text(12.)
        .line_height(u(20.));
        let part = b.far.map_or(0., |f| f.part());
        let card = sheet::card("build-sheet", format!("Build an image{far}"), s.tilde(&b.recipe.path), p)
            .child(
                div()
                    .flex_shrink_0()
                    .px(u(22.))
                    .pt(u(8.))
                    .pb(u(14.))
                    .col()
                    .gap(u(12.))
                    .child(sheet::field("Image", Field::Line(&b.image), vec![image], b.going, p, cx))
                    .child(sheet::field(
                        "Folder",
                        Field::Line(&b.folder),
                        vec![note("what COPY and ADD take from")],
                        b.going,
                        p,
                        cx,
                    )),
            )
            .when(begun, |d| {
                d.child(div().flex_shrink_0().h(px(2.)).bg(p.line).child(
                    div().h_full().bg(p.ink).w(gpui_kit::relative(if b.going { part.clamp(0., 1.) } else { 0. })),
                ))
                .child(div().h(u(320.)).flex_shrink(1.).min_h_0().py(u(10.)).bg(p.panel).child(lines))
                .child(div().flex_shrink_0().h(px(1.)).bg(p.line))
            })
            .child(
                sheet::foot("build-word", what.into(), mindful, p)
                    .child(
                        button("build-no", None, Some("Close".into()), false, p)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.leave_build(window, cx)))
                            .child(key("Esc", p))
                            .test_support(),
                    )
                    .child(if b.going {
                        button("build-end", Some("stop"), Some("Stop".into()), false, p)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_build(cx)))
                            .test_support()
                            .into_any_element()
                    } else {
                        let word = if begun { "Build again" } else { "Build" };
                        button("build-yes", Some("hammer"), Some(word.into()), true, p)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.do_build(cx)))
                            .child(div().opacity(0.7).text(11.5).child(keys("Ctrl Enter")))
                            .test_support()
                            .into_any_element()
                    }),
            );
        Some(sheet::layer("build-smoke", Some(card), v, p, window))
    }
}

fn step(f: Far) -> String {
    let step = format!("step {} of {}", f.step, f.steps);
    if f.stages > 1 { format!("{step}, stage {} of {}", f.stage, f.stages) } else { step }
}
