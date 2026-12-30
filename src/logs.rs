//! What the containers write: under their list, beside it, or in the whole window. The scroll bar
//! is a small picture of all the lines, so that a warning far up is seen, and is one click away.

use std::{
    cell::Cell,
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, Bounds, ClickEvent, ClipboardItem, Context, FontWeight, InteractiveElement as _, IntoElement,
    ListHorizontalSizingBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    Pixels, Role, ScrollEvent, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    base::TestSupportExt as _, canvas, component::input::Input, div, fill, point, prelude::FluentBuilder as _, px,
    size, uniform_list,
};

use crate::{
    app::{Berth, Line, Link, Page, Pane, Tab},
    bar::{chip, chips},
    motion::Spot,
    theme::{self, Palette, Words as _, icon, u},
};

/// How high a line is.
const LINE: f32 = 20.;
/// How wide the scroll bar is, and the least height of its thumb.
const RAIL: f32 = 12.;
const THUMB: f32 = 18.;
/// A line of so many letters is as wide as the scroll bar.
const LETTERS: f32 = 160.;

/// A line as the scroll bar shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// Its length, 0..1; short ones are told apart better than long ones.
    long: f32,
    trouble: bool,
}

impl Mark {
    pub fn of(l: &Line) -> Mark {
        Mark { long: (l.text.len() as f32 / LETTERS).sqrt().clamp(0.15, 1.), trouble: l.trouble }
    }
}

/// What was being read when the logs were read again, for their lines come back one by one.
pub struct Hold {
    /// The time of the first line that was seen, and of the last one there was.
    first: i64,
    /// So much of the first one is above.
    above: f32,
    pub last: i64,
    until: Instant,
}

/// So long the old lines may take to come back.
const BACK: Duration = Duration::from_secs(2);

/// The marks in `rows` rows: how long the lines of each are, and how many of them are trouble, 0..1.
fn small(marks: &[Mark], rows: usize) -> Vec<(f32, f32)> {
    let n = marks.len();
    (0..rows)
        .map(|r| {
            let of = &marks[r * n / rows..((r + 1) * n / rows).max(r * n / rows + 1).min(n)];
            let part = |sum: f32| sum / of.len().max(1) as f32;
            (part(of.iter().map(|m| m.long).sum()), part(of.iter().filter(|m| m.trouble).count() as f32))
        })
        .collect()
}

/// Where the lines are in their scroll bar, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rail {
    /// How high the lines are, all together, and how much of that is seen.
    all: f32,
    seen: f32,
    /// How far down the first one is that is seen.
    at: f32,
}

impl Rail {
    /// None, if all can be seen at once.
    fn of(list: &ScrollHandle) -> Option<Rail> {
        let (seen, more) = (f32::from(list.bounds().size.height), f32::from(list.max_offset().y));
        (more > 0.5 && seen > 0.).then(|| Rail {
            all: seen + more,
            seen,
            at: (-f32::from(list.offset().y)).clamp(0., more),
        })
    }

    fn most(&self) -> f32 {
        self.all - self.seen
    }

    /// Top and height of the thumb.
    fn thumb(&self) -> (f32, f32) {
        let high = (self.seen * self.seen / self.all).max(f32::from(u(THUMB))).min(self.seen);
        (self.at / self.most() * (self.seen - high), high)
    }

    /// How far down the lines are when the thumb's top is there.
    fn held_at(&self, top: f32) -> f32 {
        let way = self.seen - self.thumb().1;
        if way <= 0. { 0. } else { (top / way).clamp(0., 1.) * self.most() }
    }

    /// The same when the line that is drawn there is in the middle.
    fn around(&self, y: f32) -> f32 {
        (y / self.seen * self.all - self.seen / 2.).clamp(0., self.most())
    }
}

impl Berth {
    // ---- where they are -------------------------------------------------------------------------

    /// The logs have the whole window now.
    pub fn fills(&self) -> bool {
        self.full && self.page == Page::Projects && self.site().current().is_some()
    }

    /// Logs are on screen, and not the settings of a container.
    pub fn on_logs(&self) -> bool {
        self.page == Page::Projects
            && self.settings.is_none()
            && (self.fills() || !self.drawer || self.tab_on() == Tab::Logs)
    }

    /// The logs in the whole window, or back in their place.
    pub fn fill(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::Projects || self.site().current().is_none() {
            return;
        }
        let end = self.log_list.is_scrolled_to_end().unwrap_or(true);
        self.full = !self.full;
        self.held = None;
        self.rail_lit = false;
        self.aim();
        if end {
            self.follow_logs();
        }
        cx.notify();
    }

    /// In full size the lists are not seen: what the keys mean is what the logs are of.
    pub fn aim(&mut self) {
        if !self.full {
            return;
        }
        let id = self.only.and_then(|o| Some(self.site().current()?.boxes.get(o)?.id.clone()));
        self.pane = if id.is_some() { Pane::Boxes } else { Pane::Projects };
        if id.is_some() {
            let at = self.at;
            self.sites[at].row = id;
        }
    }

    /// Whose logs are shown, by the row over them.
    fn show_whose(&mut self, who: Option<usize>, cx: &mut Context<Self>) {
        let was = self.only;
        if self.drawer && who.is_none() {
            // The open container is the one whose logs are shown; there is none now.
            self.close_box(cx);
        } else if was != who {
            if self.drawer {
                (self.only, self.span) = (who, None);
                self.reveal.clear();
                self.read_logs(cx);
            }
            self.show_only(who, cx);
        }
    }

    /// In full size: the logs of the next container; before the first are those of all.
    pub fn next_log(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.site().current().map_or(0, |p| p.boxes.len());
        let at = self.only.map_or(0, |o| o + 1).saturating_add_signed(by).min(n);
        self.show_whose(at.checked_sub(1), cx);
    }

    /// In full size: the logs of the next project.
    pub fn next_project(&mut self, cx: &mut Context<Self>) {
        let s = self.site();
        let next = s.at().and_then(|at| s.projects.get((at + 1) % s.projects.len()));
        if let Some(name) = next.map(|p| p.name.clone()) {
            self.choose_project(&name, cx);
        }
    }

    // ---- up and down ----------------------------------------------------------------------------

    fn log_scroll(&self) -> ScrollHandle {
        self.log_list.0.borrow().base_handle.clone()
    }

    /// Whether there are more lines above, and below.
    fn more_logs(&self) -> (bool, bool) {
        Rail::of(&self.log_scroll()).map_or((false, false), |r| (r.at > 0.5, r.at < r.most() - 0.5))
    }

    fn put_logs(&mut self, down: f32, cx: &mut Context<Self>) {
        self.hold = None;
        let list = self.log_scroll();
        list.set_offset(point(list.offset().x, px(-down)));
        cx.notify();
    }

    /// The newest line is seen, and those that come after it.
    pub fn follow_logs(&mut self) {
        self.unread = 0;
        self.hold = None;
        self.log_list.scroll_to_bottom();
    }

    /// Whoever went to the end by hand has seen what was new.
    pub fn see_logs(&mut self) {
        if self.unread > 0 && self.hold.is_none() && self.log_list.is_scrolled_to_end() == Some(true) {
            self.unread = 0;
        }
    }

    pub fn show_newest(&mut self, cx: &mut Context<Self>) {
        self.follow_logs();
        cx.notify();
    }

    pub fn show_oldest(&mut self, cx: &mut Context<Self>) {
        self.put_logs(0., cx);
    }

    pub fn scroll_logs(&mut self, lines: f32, cx: &mut Context<Self>) {
        if let Some(r) = Rail::of(&self.log_scroll()) {
            self.put_logs((r.at + lines * f32::from(u(LINE))).clamp(0., r.most()), cx);
        }
    }

    /// So many of the oldest lines are gone: those that are being read stay where they are.
    pub fn stay(&mut self, gone: usize) {
        let list = self.log_scroll();
        let at = list.offset();
        list.set_offset(point(at.x, (at.y + u(LINE) * gone as f32).min(px(0.))));
    }

    /// What is being read now; none, if that is the end.
    pub fn held_logs(&self) -> Option<Hold> {
        let r = Rail::of(&self.log_scroll()).filter(|r| r.at < r.most() - 0.5)?;
        let (line, until) = (f32::from(u(LINE)), Instant::now() + BACK);
        let first = self.shown.get((r.at / line) as usize)?;
        Some(Hold { first: self.lines.get(*first)?.at, above: r.at % line, last: self.lines.back()?.at, until })
    }

    /// Shows again what was being read, as far as it is there by now. False, if nothing is held.
    pub fn hold_logs(&mut self) -> bool {
        self.hold = self.hold.take().filter(|h| Instant::now() < h.until);
        let Some(h) = &self.hold else { return false };
        let at = self.shown.partition_point(|i| self.lines[*i].at < h.first);
        let list = self.log_scroll();
        list.set_offset(point(list.offset().x, u(LINE) * -(at as f32) - px(h.above)));
        true
    }

    fn rail_pressed(&mut self, y: f32, cx: &mut Context<Self>) {
        let Some(mut r) = Rail::of(&self.log_scroll()) else { return };
        let (top, high) = r.thumb();
        if !(top..=top + high).contains(&y) {
            r.at = r.around(y);
        }
        self.held = Some(y - r.thumb().0);
        self.put_logs(r.at, cx);
    }

    fn rail_dragged(&mut self, y: f32, cx: &mut Context<Self>) {
        if let Some((held, r)) = self.held.zip(Rail::of(&self.log_scroll())) {
            self.put_logs(r.held_at(y - held), cx);
        }
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        self.held = None;
        cx.notify();
    }

    // ---- on screen ------------------------------------------------------------------------------

    /// All, or one of the containers.
    fn whose(&self, at: usize, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let site = self.site();
        let spot = Spot::default();
        // Another project has a row of its own: nothing glides over from the last one.
        let mut row = chips(&format!("logs-{}", site.projects[at].name), 4., &spot, p, window, cx);
        let all = std::iter::once((None, "All".into()))
            .chain(site.shorts[at].iter().cloned().enumerate().map(|(i, n)| (Some(i), n)));
        for (who, name) in all {
            let id = who.map_or("logs-all".into(), |i| format!("logs-{i}"));
            row = row.child(
                chip(id, name, self.only == who, Some(&spot), p, window, cx)
                    .px(u(9.))
                    .py(u(3.))
                    .text(12.5)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.show_whose(who, cx)))
                    .test_support(),
            );
        }
        div().id("log-chips").rest().row().overflow_x_scroll().child(row)
    }

    fn log_search(&self, p: &Palette) -> impl IntoElement + use<> {
        div()
            .flex_shrink_0()
            .w(u(190.))
            .h(u(30.))
            .row()
            .pl(u(8.))
            .rounded(px(7.))
            .bg(p.hover())
            .child(icon("search", 16.).text_color(p.faint))
            .child(Input::new(&self.log_box).appearance(false).px(u(6.)).cleanable(true))
    }

    /// The stretch of the graph that the lines are of; a click ends it.
    pub fn span_chip(&self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (a, b) = self.span?;
        let words = format!("{} to {}", self.clock_of(a), self.clock_of(b));
        Some(
            chip("span-end", words, true, None, p, window, cx)
                .row()
                .gap(u(6.))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_span(None, cx)))
                .child(icon("x", 12.).text_color(p.soft))
                .test_support()
                .into_any_element(),
        )
    }

    /// Gives the logs the whole window, or puts them back.
    pub fn size_button(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let hover = p.sel;
        div()
            .id("log-size")
            .role(Role::Button)
            .aria_label(if self.full { "Logs back in their place" } else { "Logs in full size" })
            .flex_shrink_0()
            .size(u(30.))
            .middle()
            .rounded(px(7.))
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.fill(cx)))
            .child(if self.full { icon("minimize", 16.) } else { icon("maximize", 16.) }.text_color(p.soft))
            .test_support()
            .into_any_element()
    }

    /// Under the list of the containers.
    pub fn logs(&self, at: usize, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .min_h(u(132.))
            .col()
            .border_t_1()
            .border_color(p.line)
            .child(
                div()
                    .flex_shrink_0()
                    .h(u(44.))
                    .row()
                    .gap(u(12.))
                    .pl(u(22.))
                    .pr(u(14.))
                    .child(div().flex_shrink_0().text(14.).font_weight(FontWeight::SEMIBOLD).child("Logs"))
                    .child(self.whose(at, p, window, cx))
                    .child(self.log_search(p))
                    .child(self.size_button(p, cx)),
            )
            .child(self.log_lines(true, p, cx))
            .into_any_element()
    }

    /// In the whole window.
    pub fn full_logs(&self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let site = self.site();
        let Some(at) = site.at() else { return div().into_any_element() };
        let name = site.projects[at].name.clone();
        let hover = p.sel;
        let project = div()
            .id("log-project")
            .role(Role::Button)
            .aria_label(format!("Logs of {name}. Another project"))
            .flex_shrink_0()
            .max_w(u(260.))
            .h(u(32.))
            .row()
            .gap(u(6.))
            .px(u(8.))
            .ml(u(-8.))
            .rounded(px(7.))
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.offer_projects(window, cx)))
            .child(div().min_w_0().truncate().text(17.).font_weight(FontWeight::BOLD).child(name))
            .child(icon("chevron-down", 15.).text_color(p.soft))
            .test_support();
        div()
            .flex_1()
            .min_h_0()
            .col()
            .px(u(20.))
            .pt(u(4.))
            .pb(u(20.))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .col()
                    .bg(p.panel)
                    .rounded(px(12.))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_shrink_0()
                            .h(u(50.))
                            .row()
                            .gap(u(12.))
                            .pl(u(22.))
                            .pr(u(14.))
                            .child(project)
                            .child(self.whose(at, p, window, cx))
                            .children(self.span_chip(p, window, cx))
                            .child(self.log_search(p))
                            .child(self.size_button(p, cx)),
                    )
                    .child(self.log_lines(self.only.is_none(), p, cx)),
            )
            .into_any_element()
    }

    /// The lines that are chosen; `who`: with the names of those who wrote them.
    pub fn log_lines(&self, who: bool, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let site = self.site();
        let none = match (self.lines.is_empty(), self.shown.is_empty(), &site.link) {
            (true, _, Link::Up) if self.span.is_some() => Some("Nothing written then"),
            (true, _, Link::Up) => Some("Nothing written yet"),
            (false, true, _) => Some("No line has that"),
            _ => None,
        };
        let names: Vec<SharedString> = site.at().map(|at| site.shorts[at].clone()).unwrap_or_default();
        let longest = names.iter().map(|n| n.chars().count()).max().unwrap_or(0).min(18) as f32;
        let pal = *p;
        let list = uniform_list(
            "lines",
            self.shown.len(),
            cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
                range
                    .filter_map(|i| Some((i, this.lines.get(*this.shown.get(i)?)?)))
                    .map(|(i, l)| {
                        let (text, hover) = (l.text.to_string(), pal.hover());
                        div()
                            .id(SharedString::from(format!("line-{i}")))
                            .hover(move |s| s.bg(hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                                this.say("Copied the line".into(), String::new(), false, None, cx);
                            }))
                            .h(u(LINE))
                            .min_w_full()
                            .flex()
                            .px(u(22.))
                            .whitespace_nowrap()
                            .child(div().w(u(100.)).flex_shrink_0().text_color(pal.faint).child(l.when.clone()))
                            .when(who, |d| {
                                d.child(
                                    div()
                                        .w(u(longest * 7.3 + 18.))
                                        .flex_shrink_0()
                                        .truncate()
                                        .text_color(pal.soft)
                                        .children(names.get(l.who).cloned()),
                                )
                            })
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(if l.trouble { pal.warn } else { pal.ink })
                                    .child(l.text.clone()),
                            )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        // Long lines are read by moving sideways.
        .with_width_from_item(self.longest)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&self.log_list)
        .size_full()
        .font_family(theme::MONO)
        .text(12.)
        .line_height(u(LINE));
        div()
            .flex_1()
            .min_h_0()
            .pb(u(10.))
            .flex()
            .child(
                div().rest().h_full().relative().child(list).children(self.ends(p, cx)).when_some(none, |d, words| {
                    d.child(div().absolute().top(u(2.)).left(u(22.)).text_color(p.faint).child(words))
                }),
            )
            .child(self.rail(p, cx))
            .into_any_element()
    }

    /// The buttons to the oldest and to the newest line, where there is a way to go.
    fn ends(&self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (above, below) = self.more_logs();
        let hover = p.sel;
        let one = |id: &'static str, sign: &'static str, name: String| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(name)
                .occlude()
                .h(u(26.))
                .min_w(u(26.))
                .middle()
                .gap(u(5.))
                .rounded(px(7.))
                .border_1()
                .border_color(p.line)
                .bg(p.raise)
                .hover(move |s| s.bg(hover))
                .text(12.)
                .font_weight(FontWeight::MEDIUM)
                .child(icon(sign, 14.).text_color(p.soft))
        };
        let new = (self.unread > 0).then(|| format!("{} new", self.unread));
        (above || below).then(|| {
            div()
                .absolute()
                .bottom(u(4.))
                .right(u(8.))
                .flex()
                .gap(u(6.))
                .when(above, |d| {
                    d.child(
                        one("log-oldest", "arrow-up", "To the oldest line".into())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_oldest(cx)))
                            .test_support(),
                    )
                })
                .when(below, |d| {
                    let name = new.as_ref().map_or("To the newest line".into(), |n| format!("To the newest line, {n}"));
                    d.child(
                        one("log-newest", "arrow-down", name)
                            .when(new.is_some(), |d| d.px(u(8.)))
                            .children(new)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_newest(cx)))
                            .test_support(),
                    )
                })
                .into_any_element()
        })
    }

    /// The scroll bar: every line in small, and over them what is seen of them.
    fn rail(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (marks, list, drawn) = (self.marks.clone(), self.log_scroll(), self.more_logs());
        let (berth, held, lit) = (cx.entity().downgrade(), self.held.is_some(), self.rail_lit);
        let pal = *p;
        let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let (put, pressed) = (place.clone(), place.clone());
        let now = list.clone();
        let picture = canvas(
            move |b, window, _| {
                put.set(b);
                // Only now it is known how many lines there is room for: the buttons may be wrong.
                let more = Rail::of(&now).map_or((false, false), |r| (r.at > 0.5, r.at < r.most() - 0.5));
                if more != drawn {
                    window.request_animation_frame();
                }
            },
            move |b, _, window, _| {
                let Some(r) = Rail::of(&list) else { return };
                let (w, high) = (f32::from(b.size.width), f32::from(b.size.height));
                let quad =
                    |x: f32, y: f32, w: f32, h: f32| Bounds::new(b.origin + point(px(x), px(y)), size(px(w), px(h)));
                // One row is 2 of 3 pixels; a line has one of its own as long as there is room.
                let rows = marks.len().min((high / 3.) as usize);
                for (i, (long, trouble)) in small(&marks, rows).into_iter().enumerate() {
                    let y = (i as f32 * high / rows as f32).round();
                    window.paint_quad(fill(quad(1., y, (w - 2.) * long, 2.), pal.faint.opacity(0.5)));
                    if trouble > 0. {
                        // One among many is seen too.
                        window.paint_quad(fill(quad(1., y, (w - 2.) * (0.4 + 0.6 * trouble), 2.), pal.warn));
                    }
                }
                let (top, tall) = r.thumb();
                let ground = pal.ink.opacity(if held {
                    0.3
                } else if lit {
                    0.24
                } else {
                    0.16
                });
                window.paint_quad(fill(quad(0., top, w, tall), ground).corner_radii(px(3.)));
                // It is held also where the pointer has left it. They always listen: a quick hand moves
                // before the next picture is drawn.
                let of = berth.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if !phase.capture() || of.upgrade().is_none_or(|b| b.read(cx).held.is_none()) {
                        return;
                    }
                    let _ = of.update(cx, |this, cx| {
                        if e.pressed_button == Some(MouseButton::Left) {
                            this.rail_dragged(f32::from(e.position.y - b.top()), cx);
                        } else {
                            this.let_go(cx);
                        }
                    });
                    cx.stop_propagation();
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && berth.upgrade().is_some_and(|b| b.read(cx).held.is_some()) {
                        let _ = berth.update(cx, |this, cx| this.let_go(cx));
                    }
                });
            },
        )
        .size_full();
        div()
            .id("log-rail")
            .role(Role::ScrollBar)
            .aria_label("All lines in small")
            .flex_shrink_0()
            .w(u(RAIL))
            .h_full()
            .mr(u(6.))
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                this.rail_lit = *on;
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    this.rail_pressed(f32::from(e.position.y - pressed.get().top()), cx);
                }),
            )
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                this.scroll_logs(-f32::from(e.delta.pixel_delta(u(LINE)).y) / f32::from(u(LINE)), cx);
            }))
            .child(picture)
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_goes_from_end_to_end_and_covers_what_is_seen() {
        for lines in [40., 400., 6000.] {
            let mut r = Rail { all: lines * 20., seen: 600., at: 0. };
            assert_eq!(r.thumb().0, 0.);
            r.at = r.most();
            let (top, high) = r.thumb();
            assert!((top + high - 600.).abs() < 0.01 && high >= 18.);
            for part in [0.1, 0.5, 0.93] {
                r.at = r.most() * part;
                let (top, high) = r.thumb();
                let (from, to) = (r.at / r.all * r.seen, (r.at + r.seen) / r.all * r.seen);
                assert!(top <= from + 0.01 && top + high >= to - 0.01, "{lines} {part}");
                assert!((r.held_at(top) - r.at).abs() < 0.5, "held, it does not jump");
            }
        }
    }

    #[test]
    fn a_click_on_a_mark_shows_its_line() {
        let r = Rail { all: 120_000., seen: 600., at: 0. };
        // Line 3000 of 6000 is drawn in the middle.
        let at = r.around(300.);
        assert!((at..at + r.seen).contains(&(3000. * 20.)));
        assert_eq!((r.around(0.), r.around(600.)), (0., r.most()));
    }

    #[test]
    fn one_warning_among_many_lines_is_seen() {
        let mut marks = vec![Mark { long: 0.5, trouble: false }; 6000];
        marks[4321].trouble = true;
        let rows = small(&marks, 200);
        assert_eq!(rows.iter().position(|r| r.1 > 0.), Some(4321 * 200 / 6000));
        assert_eq!(rows.iter().filter(|r| r.1 > 0.).count(), 1);
        // Fewer lines than rows never come here, but nothing breaks.
        assert_eq!(small(&marks[..3], 3).len(), 3);
        assert!(small(&[], 0).is_empty());
    }
}
