//! The title bar and the deck under it.

use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Role, ScrollEvent, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    Window, base::TestSupportExt as _, canvas, div, fill, point, prelude::FluentBuilder as _, px, size,
};

use crate::{
    app::{Berth, Link, Page, Pane},
    chrome,
    deck::{self, Look, Pile},
    hint::Hint as _,
    motion::{self, Spot},
    podman::State,
    stores::Kind,
    theme::{self, Palette, Words as _, hex, icon, key, u},
    words,
};

/// Where the deck is slid to, and what lies beyond its edges.
struct Slid {
    at: f32,
    most: f32,
    before: usize,
    after: usize,
    /// Where to slide to see what comes next.
    next: f32,
}

pub const DECK: f32 = 196.;
/// The quay stands so far under the deck's upper edge.
const QUAY: f32 = 161.;

/// The mark: four boxes on a quay, in the colors of projects.
fn mark(p: &Palette) -> impl IntoElement {
    let ink = p.ink;
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let s = f32::from(b.size.width) / 24.;
            let boxes =
                [(0., 0., 7., 0xc47a12), (8.5, 0., 7., 0x1f8069), (0., 6.5, 15.5, 0x2468b4), (17., 6.5, 7., 0x8b4c94)];
            let mut put = |x: f32, y: f32, w: f32, h: f32, c: Hsla| {
                let at = Bounds::new(b.origin + point(px(x * s), px(y * s)), size(px(w * s), px(h * s)));
                window.paint_quad(fill(at, c).corner_radii(px(s)));
            };
            for (x, y, w, c) in boxes {
                put(x, y, w, 5., hex(c));
            }
            put(0., 13.5, 24., 2., ink);
        },
    )
    .w(u(24.))
    .h(u(17.))
    .flex_shrink_0()
}

/// One of several side by side: a machine, or a choice in the settings. The ground under the chosen
/// one is the row's `motion::glider`, which finds it by its `spot`.
#[allow(clippy::too_many_arguments)]
pub fn segment(
    id: SharedString,
    sign: Option<&'static str>,
    text: impl Into<SharedString>,
    on: bool,
    spot: &Spot,
    ink: Hsla,
    p: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<gpui_kit::Div> {
    let v = motion::fade(window, cx, id.clone(), on, motion::TOGGLE);
    let c = theme::mix(ink, p.soft, v);
    let lit = p.ink;
    let text = text.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(text.clone())
        .aria_selected(on)
        .flex_shrink_0()
        .h(u(26.))
        .row()
        .gap(u(7.))
        .px(u(11.))
        .rounded(px(7.))
        .when(on, |d| d.relative().child(spot.mark()))
        .text_color(c)
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .when(!on, |d| d.hover(move |s| s.text_color(lit)))
        .when_some(sign, |d, s| d.child(icon(s, 17.).text_color(c)))
        .child(text)
}

/// One of several words side by side: a graph, a tab, whose logs. The ground under the chosen one is the
/// row's `motion::glider`, as with `segment`. Without a `spot` it is alone, and has a ground of its own.
pub fn chip(
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
    on: bool,
    spot: Option<&Spot>,
    p: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<gpui_kit::Div> {
    let (id, text) = (id.into(), text.into());
    let v = motion::fade(window, cx, id.clone(), on, motion::TOGGLE);
    let lit = p.ink;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(text.clone())
        .aria_selected(on)
        .flex_shrink_0()
        .px(u(10.))
        .py(u(4.))
        .rounded(px(6.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::mix(p.ink, p.soft, v))
        .whitespace_nowrap()
        .when(on, |d| match spot {
            Some(s) => d.relative().child(s.mark()),
            None => d.bg(p.sel),
        })
        .when(!on, |d| d.hover(move |s| s.text_color(lit)))
        .child(text)
}

/// The row of such chips, with the ground that glides under them.
pub fn chips(id: &str, gap: f32, spot: &Spot, p: &Palette, window: &mut Window, cx: &mut App) -> gpui_kit::Div {
    let ground = motion::glider(id, spot, p.sel, px(6.), window, cx);
    div().relative().flex_shrink_0().row().gap(u(gap)).child(ground)
}

impl Berth {
    pub fn bar(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let at = self.at;
        let sites: Vec<_> = self
            .sites
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.name(), if s.here() { "laptop" } else { "tower" }, s.link.clone()))
            .collect();
        let spot = Spot::default();
        let ground = motion::glider("site", &spot, p.btn, px(7.), window, cx);
        let machines = div().relative().row().gap(u(2.)).p(u(3.)).rounded(px(9.)).bg(p.line).child(ground).children(
            sites.into_iter().map(|(i, name, sign, link)| {
                let id = SharedString::from(format!("site-{i}"));
                segment(id, Some(sign), name, i == at, &spot, p.btnt, p, window, cx)
                    .when(matches!(link, Link::Lost(_)), |d| d.child(div().size(u(7.)).rounded_full().bg(p.warn)))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to(i, cx)))
            }),
        );
        let spot = Spot::default();
        let under = motion::glider("page", &spot, p.panel, px(7.), window, cx);
        let pages = [
            (Page::Projects, "Projects"),
            (Page::Store(Kind::Images), "Images"),
            (Page::Store(Kind::Volumes), "Volumes"),
        ]
        .map(|(page, name)| {
            let on = self.page == page;
            segment(format!("page-{name}").into(), None, name, on, &spot, p.ink, p, window, cx)
                .h(u(32.))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.turn_to(page, cx)))
                .test_support()
        });
        let hover = p.raise;
        // In a narrow window only the glass is left of it, which says enough.
        let tight = f32::from(self.width(window)) / theme::scale() < 900.;
        let find = div()
            .id("find")
            .role(Role::Button)
            .aria_label("Find anything, or run a command")
            .h(u(32.))
            .map(|d| if tight { d.flex_shrink_0() } else { d.w(u(330.)).min_w(u(150.)).flex_shrink(1.) })
            .row()
            .gap(u(9.))
            .px(u(10.))
            .rounded(px(8.))
            .bg(p.panel)
            .hover(move |s| s.bg(hover))
            .text_color(p.faint)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_finder(window, cx)))
            .child(icon("search", 17.).text_color(p.faint))
            .when(tight, |d| d.hint("Find anything, or run a command", Some("Ctrl P")))
            .when(!tight, |d| {
                d.child(div().rest().truncate().child("Find anything, or run a command")).child(key("Ctrl P", p))
            });
        let sel = p.sel;
        let settings = div()
            .id("settings")
            .role(Role::Button)
            .hint("Settings", Some("Ctrl ,"))
            .size(u(32.))
            .middle()
            .rounded(px(8.))
            .hover(move |s| s.bg(sel))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.open_settings(this.settings_last, window, cx);
            }))
            .child(icon("settings", 19.).text_color(p.soft));
        let bar = div()
            .id("bar")
            .h(u(52.))
            .flex_shrink_0()
            .row()
            .gap(u(22.))
            .pl(chrome::start(window))
            .pr(u(12.))
            .relative()
            .children(chrome::ground())
            .children(chrome::buttons(false, p, window, cx))
            .child(
                div()
                    .row()
                    .gap(u(9.))
                    .flex_shrink_0()
                    .child(mark(p))
                    .child(div().font_family(theme::WIDE).font_weight(FontWeight::BOLD).text(18.).child("Berth")),
            )
            .child(chrome::stands(machines))
            .child(chrome::stands(div().relative().row().gap(u(2.)).child(under).children(pages)))
            .child(div().flex_1())
            .child(chrome::stands(find))
            .child(
                chrome::stands(div().row().gap(u(8.))).child(settings).children(chrome::buttons(true, p, window, cx)),
            );
        chrome::drag(bar, window, cx).into_any_element()
    }

    /// How far the deck is slid, in points at the usual text size. The chosen project comes into
    /// view when it is chosen; after that the deck stays where it was put.
    fn slid(
        &mut self,
        names: &[(&str, (f32, f32))],
        room: f32,
        folded: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Slid {
        let places: Vec<(f32, f32)> = names.iter().map(|n| n.1).collect();
        let most = deck::end(&places, room);
        let chosen = names.iter().position(|n| self.site().project.as_deref() == Some(n.0));
        let now = chosen.map(|i| (self.at, names[i].0.to_owned(), i, folded));
        if now != self.slid_for {
            if let Some(i) = chosen {
                self.slide = deck::reveal(self.slide, room, places[i]);
            }
            self.slid_for = now;
            self.glide = false;
        }
        self.slide = self.slide.clamp(0., most);
        let took = if self.glide { motion::TOGGLE } else { std::time::Duration::ZERO };
        let at = motion::tween(window, cx, "deck-slide", self.slide, took);
        let at = if self.glide { at.min(most) } else { self.slide };
        let (before, after, next) = deck::hidden(&places, self.slide, room);
        Slid { at, most, before, after, next: next.min(most) }
    }

    /// The button that slides the deck on to what is beyond its edge, and at the end back.
    fn slide_on(&self, s: &Slid, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (to, text) = match (s.before, s.after) {
            (0, 0) => return None,
            (_, 0) => (0., "Back to the first".to_owned()),
            (_, n) => (s.next, format!("Show {n} more")),
        };
        let (on, hover) = (s.after > 0, p.sel);
        let sign = |s| icon(s, 14.).text_color(p.soft);
        Some(
            div()
                .id("deck-more")
                .role(Role::Button)
                .aria_label(text.clone())
                .flex_shrink_0()
                .h(u(26.))
                .row()
                .gap(u(4.))
                .px(u(9.))
                .mr(u(-9.))
                .rounded(px(7.))
                .bg(p.panel)
                .hover(move |s| s.bg(hover))
                .text_color(p.ink)
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.slide = to;
                    this.glide = true;
                    cx.notify();
                }))
                .when(!on, |d| d.child(sign("chevron-left")))
                .child(text)
                .when(on, |d| d.child(sign("chevron-right")))
                .test_support()
                .into_any_element(),
        )
    }

    /// The part of the deck that slides, by the button and by two fingers.
    fn slider(&self, id: &'static str, s: &Slid, room: f32, cx: &mut Context<Self>) -> Stateful<gpui_kit::Div> {
        let most = s.most;
        div().id(id).absolute().left_0().top_0().w(u(room)).h_full().overflow_hidden().when(most > 0., |d| {
            d.on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                let by = e.delta.pixel_delta(px(40.));
                // A plain wheel knows only up and down.
                let by = if by.x.abs() > by.y.abs() { by.x } else { by.y };
                let to = (this.slide - f32::from(by) / theme::scale()).clamp(0., most);
                if to != this.slide {
                    this.slide = to;
                    this.glide = false;
                    cx.notify();
                }
                cx.stop_propagation();
            }))
        })
    }

    pub fn deck(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let site = self.site();
        let s = theme::scale();
        // The figures at the right end, and the air before them.
        let room = f32::from(self.width(window)) / s - 40. - 190.;
        // About as wide as these letters are; the longest words that may come to stand there.
        let words_of = |q: &crate::projects::Project| {
            let over = q.name.chars().count() as f32 * 8.2 + 8. + 52.;
            over.max(if q.live() { 100. } else { 76. })
        };
        let piles: Vec<Pile> = site
            .projects
            .iter()
            .map(|q| Pile {
                live: q.live(),
                bytes: q.boxes.iter().map(|c| site.uses.get(&c.id).map_or(0, |u| u.boxed)).collect(),
                words: words_of(q),
            })
            .collect();
        let plan = deck::plan(&piles, room, self.prefs.unit);
        let names: Vec<String> = plan.stacks.iter().map(|s| site.projects[s.of].name.clone()).collect();
        let places: Vec<_> = names.iter().zip(&plan.stacks).map(|(n, s)| (n.as_str(), (s.x, s.room))).collect();
        let slid = self.slid(&places, room, false, window, cx);
        let more = self.slide_on(&slid, p, cx);
        let site = self.site();
        let mut parts: Vec<AnyElement> = Vec::new();
        for st in plan.stacks {
            let q = &site.projects[st.of];
            let colour = p.project(self.seen.colours.get(&q.name).copied().unwrap_or(0));
            let chosen = site.project.as_deref() == Some(q.name.as_str());
            let lit = chosen.then_some(site.row.as_deref()).flatten().filter(|_| self.pane == Pane::Boxes);
            let looks: Vec<Look> = q
                .boxes
                .iter()
                .zip(&site.shorts[st.of])
                .map(|(c, name)| Look {
                    name: name.clone(),
                    state: c.state,
                    measured: site.known(&c.id),
                    lit: lit == Some(c.id.as_str()),
                    down: site.uses.get(&c.id).map(|u| u.down.clone()).unwrap_or_default(),
                })
                .collect();
            let (used, up, n) = (site.used(q), q.up(), q.boxes.len());
            let above = match (q.live(), used) {
                (false, _) => "stopped".into(),
                (true, 0) => String::new(),
                (true, m) => words::memory(m),
            };
            let under = match q.live() {
                false => format!("all {n} down"),
                true if up == n => format!("all {n} running"),
                true => format!("{up} of {n} running"),
            };
            let (name, ids) = (q.name.clone(), q.boxes.iter().map(|c| c.id.clone()).collect::<Vec<_>>());
            let (x, wide, its) = (st.x - slid.at, plan.wide, st.room);
            let at = std::rc::Rc::new(std::cell::Cell::new(None::<Bounds<gpui_kit::Pixels>>));
            let seen = at.clone();
            let pal = *p;
            let st = std::rc::Rc::new(st);
            let drawn = st.clone();
            let stack = canvas(
                move |b, _, _| at.set(Some(b)),
                move |b, _, window, cx| {
                    if deck::paint(&drawn, &looks, colour, &pal, wide, b, window, cx) {
                        window.request_animation_frame();
                    }
                },
            )
            .absolute()
            .left_0()
            .top(u(QUAY - deck::HIGH * deck::ROWS as f32))
            .w_full()
            .h(u(deck::HIGH * deck::ROWS as f32));
            parts.push(
                div()
                    .id(SharedString::from(format!("stack-{name}")))
                    .absolute()
                    .left(u(x))
                    .top_0()
                    .w(u(its))
                    .h_full()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                        let s = theme::scale();
                        let hit = seen.get().and_then(|b| {
                            let (dx, up) = (e.position().x - b.left(), b.bottom() - e.position().y);
                            st.hit(f32::from(dx) / s, f32::from(up) / s, wide)
                        });
                        match hit {
                            Some(i) => this.choose_box(&ids[i], cx),
                            None => this.choose_project(&name, cx),
                        }
                    }))
                    .child(
                        div()
                            .absolute()
                            .top(u(4.))
                            .row()
                            .gap(u(8.))
                            .whitespace_nowrap()
                            .child(div().text(14.).font_weight(FontWeight::SEMIBOLD).child(q.name.clone()))
                            .child(div().text_color(p.soft).child(above)),
                    )
                    .child(stack)
                    .child(
                        div()
                            .absolute()
                            .top(u(QUAY + 11.))
                            .text(12.5)
                            .text_color(if q.live() && up < n { p.soft } else { p.faint })
                            .whitespace_nowrap()
                            .child(under),
                    )
                    .into_any_element(),
            );
        }
        let figures = div()
            .absolute()
            .right_0()
            .top(u(30.))
            .col()
            .items_end()
            .gap(u(2.))
            .text_color(p.soft)
            .when(site.projects.iter().any(|q| q.live()), |d| {
                let used = words::memory(site.used_in_all());
                let (n, unit) = used.rsplit_once(' ').unwrap_or((&used, ""));
                d.child(
                    div()
                        .flex()
                        .items_end()
                        .gap(u(5.))
                        .mb(u(7.))
                        .text_color(p.ink)
                        .child(
                            div()
                                .font_family(theme::CLOSE)
                                .font_weight(FontWeight::BOLD)
                                .text(34.)
                                .line_height(u(34.))
                                .child(n.to_owned()),
                        )
                        .child(
                            div()
                                .text(15.)
                                .pb(u(1.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.soft)
                                .child(format!("{unit} used")),
                        ),
                )
            })
            .when_some(site.room, |d, r| {
                let gb = |b: u64| b as f64 / 1073741824.;
                d.child(format!("{:.1} GB free of {:.0}", gb(r.free), gb(r.memory)))
            })
            .when(!site.projects.is_empty(), |d| {
                d.child(match plan.unit {
                    1024.. => format!("one box is {} GB", plan.unit / 1024),
                    n => format!("one box is {n} MB"),
                })
            })
            .children(more.map(|m| div().mt(u(6.)).child(m)));
        div()
            .id("deck")
            .relative()
            .h(u(DECK))
            .mx(u(20.))
            .flex_shrink_0()
            .child(self.slider("deck-slider", &slid, room, cx).children(parts))
            .child(figures)
            .into_any_element()
    }

    /// The deck in one line, while a container is open.
    pub fn quay(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let site = self.site();
        let all: Vec<&crate::projects::Project> = site.projects.iter().filter(|q| !q.boxes.is_empty()).collect();
        let bytes = |c: &crate::podman::Container| site.uses.get(&c.id).map_or(0, |u| u.boxed).max(16 << 20);
        let sum: u64 = all.iter().flat_map(|q| &q.boxes).map(bytes).sum::<u64>().max(1);
        let room = f32::from(self.width(window)) / theme::scale() - 40. - 130.;
        // So wide that all of it fits, but a little is not made to look like much.
        let scale = ((room - all.len() as f32 * 26.) / (sum >> 20) as f32).min(0.24);
        let wide = |c: &crate::podman::Container| ((bytes(c) >> 20) as f32 * scale).max(4.);
        let mut x = 0.;
        let mut places: Vec<(String, (f32, f32))> = Vec::new();
        for q in &all {
            let words = q.name.chars().count() as f32 * 8.2 + 62.;
            let whole = q.boxes.iter().map(|c| wide(c) + 2.).sum::<f32>().max(words);
            places.push((q.name.clone(), (x, whole)));
            x += whole + 26.;
        }
        // The button needs some of the room.
        let room = if deck::end(&[(0., x - 26.)], room) > 0. { room - 130. } else { room };
        let names: Vec<_> = places.iter().map(|(n, at)| (n.as_str(), *at)).collect();
        let widths: Vec<Vec<f32>> = all.iter().map(|q| q.boxes.iter().map(&wide).collect()).collect();
        let slid = self.slid(&names, room, true, window, cx);
        let more = self.slide_on(&slid, p, cx);
        let site = self.site();
        let mut parts: Vec<AnyElement> = Vec::new();
        for ((_, (x, whole)), widths) in places.iter().zip(widths) {
            let Some(q) = site.projects.iter().filter(|q| !q.boxes.is_empty()).nth(parts.len()) else { break };
            let colour = p.project(self.seen.colours.get(&q.name).copied().unwrap_or(0));
            let name = q.name.clone();
            let used = site.used(q);
            parts.push(
                div()
                    .id(SharedString::from(format!("quay-{name}")))
                    .absolute()
                    .left(u(x - slid.at))
                    .top_0()
                    .w(u(*whole))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.choose_project(&name, cx)))
                    .child(
                        div()
                            .row()
                            .gap(u(8.))
                            .whitespace_nowrap()
                            .child(div().text(14.).font_weight(FontWeight::SEMIBOLD).child(q.name.clone()))
                            .child(div().text_color(p.soft).child(match (q.live(), used) {
                                (false, _) => "stopped".into(),
                                (true, 0) => String::new(),
                                (true, m) => words::memory(m),
                            })),
                    )
                    .child(div().flex().gap(u(2.)).mt(u(6.)).children(q.boxes.iter().zip(widths).map(|(c, w)| {
                        let d = div().w(u(w)).h(u(11.)).rounded(px(2.)).flex_shrink_0();
                        match site.state(c) {
                            State::Running => d.bg(colour),
                            State::Paused => d.bg(colour.opacity(0.5)),
                            State::Moving => {
                                d.border_1().border_color(colour).bg(gpui_kit::pattern_slash(colour, 2., 2.))
                            }
                            State::Stopped => d.border_1().border_color(p.ghost),
                        }
                    })))
                    .into_any_element(),
            );
        }
        let free = site.room.map(|r| format!("{:.1} GB free", r.free as f64 / 1073741824.));
        div()
            .id("quay")
            .h(u(62.))
            .mx(u(20.))
            .pt(u(4.))
            .flex_shrink_0()
            .flex()
            .gap(u(22.))
            .child(
                div().relative().w(u(room)).h_full().child(self.slider("quay-slider", &slid, room, cx).children(parts)),
            )
            .child(div().flex_1())
            .children(more.map(|m| div().mr(u(4.)).child(m)))
            .child(
                div()
                    .flex_shrink_0()
                    .col()
                    .items_end()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{} used", words::memory(site.used_in_all()))),
                    )
                    .child(div().text_color(p.soft).children(free)),
            )
            .into_any_element()
    }

    /// The width our views fill: the window without its shadow.
    /// Too low for everything at once, as with large text: the deck is folded, and an open
    /// container scrolls.
    pub fn low(&self, window: &Window) -> bool {
        let e = gpui_kit::component::window_paddings(window);
        f32::from(window.viewport_size().height - e.top - e.bottom) / theme::scale() < 560.
    }

    pub fn width(&self, window: &Window) -> gpui_kit::Pixels {
        let e = gpui_kit::component::window_paddings(window);
        window.viewport_size().width - e.left - e.right
    }
}

/// A container's little box in the lists: solid, striped or an outline.
pub fn glyph(state: State, colour: Hsla, p: &Palette) -> impl IntoElement {
    let d = div().w(u(15.)).h(u(9.)).rounded(px(2.)).flex_shrink_0();
    match state {
        State::Running => d.bg(colour),
        State::Paused => d.bg(colour.opacity(0.5)),
        State::Moving => d.border_1().border_color(colour).bg(gpui_kit::pattern_slash(colour, 2., 2.)),
        State::Stopped => d.border_1().border_color(p.ghost),
    }
}
