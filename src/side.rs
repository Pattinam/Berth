//! The list of projects, and the strips into which it and the list of containers fold.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, Bounds, ClickEvent, Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Role, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, base::TestSupportExt as _, canvas, div, point, prelude::FluentBuilder as _, px,
};

use crate::{
    app::{Berth, Link, Page, Pane},
    bar::glyph,
    hint::Hint as _,
    podman::State,
    theme::{Palette, Words as _, icon, u},
    words,
};

/// How wide the list of projects is, and a strip.
const SIDE: f32 = 276.;
pub const STRIP: f32 = 56.;

/// How high a tile is, about.
const TILE: f32 = 45.;

/// What is under the tiles of a strip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Foot {
    /// There are more tiles than there is room for.
    pub full: bool,
    /// So many are further down.
    pub below: usize,
}

impl Foot {
    /// For the `n` tiles of a list that has `room`, with its foot if there is one.
    fn of(list: &ScrollHandle, n: usize, room: Bounds<Pixels>) -> Foot {
        let tile = |i| list.bounds_for_item(i);
        let Some((first, last)) = n.checked_sub(1).and_then(|l| Some((tile(0)?, tile(l)?))) else {
            return Foot::default();
        };
        let (end, down) = (list.bounds().bottom() + px(1.), list.offset().y);
        let full = last.bottom() - first.top() > room.size.height + px(1.);
        let under = (0..n).filter_map(tile).filter(|b| b.bottom() + down > end);
        Foot { full, below: if full { under.count() } else { 0 } }
    }
}

/// The button that folds a list, or unfolds it.
fn folder(id: &'static str, folded: bool, what: &str, key: &'static str, p: &Palette) -> Stateful<Div> {
    let hover = p.sel;
    let (word, sign) = if folded { ("Unfold", "unfold") } else { ("Fold", "fold") };
    div()
        .id(id)
        .role(Role::Button)
        .hint(format!("{word} the {what}"), Some(key))
        .flex_shrink_0()
        .size(u(30.))
        .middle()
        .rounded(px(7.))
        .hover(move |s| s.bg(hover))
        .child(icon(sign, 16.).text_color(p.soft))
}

/// Three letters for each name: its first ones, or where others begin alike its first and its last two.
fn letters<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let names: Vec<Vec<char>> = names.map(|n| n.chars().collect()).collect();
    let start = |n: &[char]| n.iter().take(3).collect::<String>();
    let alike = |n: &Vec<char>| names.iter().any(|o| o != n && start(o) == start(n));
    let short = |n: &Vec<char>| match n.len() {
        4.. if alike(n) => n[..1].iter().chain(&n[n.len() - 2..]).collect(),
        _ => start(n),
    };
    names.iter().map(short).collect()
}

/// One of a strip: the first letters of its name, and its state under them.
fn tile(
    id: String,
    letters: String,
    says: String,
    on: bool,
    keys: bool,
    state: AnyElement,
    p: &Palette,
) -> Stateful<Div> {
    let hover = p.hover();
    div()
        .id(SharedString::from(id))
        .role(Role::ListItem)
        .hint(says, None)
        .aria_selected(on)
        .flex_shrink_0()
        .w_full()
        .col()
        .items_center()
        .gap(u(4.))
        .py(u(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(if on && keys { p.ghost } else { gpui_kit::transparent_black() })
        .when(on, |d| d.bg(p.sel))
        .when(!on, |d| d.hover(move |s| s.bg(hover)))
        .child(div().text(12.5).line_height(u(16.)).font_weight(FontWeight::SEMIBOLD).child(letters))
        .child(state)
}

/// So many of all are up: solid as far as they are, and an outline for the rest.
fn part_up(up: usize, all: usize, moving: bool, colour: Hsla, p: &Palette) -> AnyElement {
    let bar = div().w(u(28.)).h(u(9.)).rounded(px(2.)).border_1().overflow_hidden();
    if moving {
        return bar.border_color(colour).bg(gpui_kit::pattern_slash(colour, 2., 2.)).into_any_element();
    }
    let part = up as f32 / all.max(1) as f32;
    bar.border_color(if up > 0 { colour } else { p.ghost })
        .child(div().h_full().w(gpui_kit::relative(part)).bg(colour))
        .into_any_element()
}

fn strip(folder: AnyElement, p: &Palette) -> Div {
    div()
        .w(u(STRIP))
        .flex_shrink_0()
        .col()
        .items_center()
        .gap(u(4.))
        .pt(u(8.))
        .bg(p.panel)
        .rounded(px(12.))
        .overflow_hidden()
        .child(folder)
}

impl Berth {
    /// The projects and containers are on screen, as lists or strips.
    pub fn on_lists(&self) -> bool {
        self.page == Page::Projects && !self.fills()
    }

    pub fn side_wide(&self) -> f32 {
        if self.seen.fold_projects { STRIP } else { SIDE }
    }

    pub fn fold_projects(&mut self, cx: &mut Context<Self>) {
        if self.on_lists() {
            self.seen.fold_projects ^= true;
            if let Some(i) = self.site().at() {
                self.side_scroll.scroll_to_item(i);
            }
            self.keep_seen();
            cx.notify();
        }
    }

    pub fn fold_boxes(&mut self, cx: &mut Context<Self>) {
        if self.on_lists() && self.beside {
            self.seen.fold_boxes ^= true;
            self.show_row();
            self.keep_seen();
            cx.notify();
        }
    }

    pub fn boxes_folder(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        folder("fold-boxes", self.seen.fold_boxes, "containers", "Ctrl Shift B", p)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.fold_boxes(cx)))
            .test_support()
            .into_any_element()
    }

    fn projects_folder(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        folder("fold-projects", self.seen.fold_projects, "projects", "Ctrl B", p)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.fold_projects(cx)))
            .test_support()
            .into_any_element()
    }

    /// The projects as a strip. What the list tells beyond its rows is told here too.
    fn side_strip(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let site = self.site();
        let short = letters(site.projects.iter().map(|q| q.name.as_str()));
        let tiles = site.projects.iter().zip(short).map(|(q, short)| {
            let colour = p.project(self.seen.colours.get(&q.name).copied().unwrap_or(0));
            let (up, all, name) = (q.up(), q.boxes.len(), q.name.clone());
            let moving = q.boxes.iter().any(|c| site.state(c) == State::Moving);
            let says = format!("{name}, {up} of {all} running");
            let on = site.project.as_deref() == Some(name.as_str());
            let state = part_up(up, all, moving, colour, p);
            tile(format!("project-{name}"), short, says, on, self.pane == Pane::Projects, state, p)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.pane = Pane::Projects;
                    this.choose_project(&name, cx);
                }))
                .test_support()
                .into_any_element()
        });
        let tiles: Vec<AnyElement> = tiles.collect();
        let lost = match &site.link {
            Link::Lost(why) => Some(
                div()
                    .id("projects-lost")
                    .hint(format!("Not connected. {why}. Berth keeps trying."), None)
                    .flex_shrink_0()
                    .size(u(30.))
                    .middle()
                    .child(icon("circle-alert", 17.).text_color(p.warn))
                    .test_support(),
            ),
            _ => None,
        };
        let chosen = site.at();
        strip(self.projects_folder(p, cx), p)
            .children(lost)
            .child(self.column("projects", tiles, chosen, &self.side_scroll, &self.side_foot, p, cx))
            .into_any_element()
    }

    /// The tiles of a strip. Where not all have room, its foot says how many are below, and goes there.
    #[allow(clippy::too_many_arguments)]
    fn column(
        &self,
        id: &'static str,
        tiles: Vec<AnyElement>,
        chosen: Option<usize>,
        list: &ScrollHandle,
        foot: &Rc<Cell<Foot>>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (n, drawn, hover) = (tiles.len(), foot.get(), p.sel);
        let (seen, keep) = (list.clone(), foot.clone());
        let look = canvas(
            move |b, window, _| {
                let now = Foot::of(&seen, n, b);
                if now != drawn {
                    keep.set(now);
                    // The foot takes some of the room: the chosen one must not go under it.
                    if let Some(i) = chosen.filter(|_| now.full && !drawn.full) {
                        seen.scroll_to_item(i);
                    }
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        let below = drawn.below;
        let more = drawn.full.then(|| {
            let list = list.clone();
            div()
                .id(SharedString::from(format!("{id}-more")))
                .role(Role::Button)
                .hint(if below > 0 { format!("Show {below} more") } else { "Back to the first".into() }, None)
                .flex_shrink_0()
                .h(u(26.))
                .mx(u(5.))
                .my(u(4.))
                .middle()
                .rounded(px(7.))
                .hover(move |s| s.bg(hover))
                .text(12.5)
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.soft)
                .map(|d| match below {
                    0 => d.child(icon("arrow-up", 14.).text_color(p.soft)),
                    _ => d.child(format!("+{below}")),
                })
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    let (at, page) = (list.offset(), list.bounds().size.height - u(TILE));
                    let y = if below > 0 { (at.y - page).max(-list.max_offset().y) } else { px(0.) };
                    list.set_offset(point(at.x, y));
                    cx.notify();
                }))
                .test_support()
        });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .col()
            .child(
                div()
                    .id(id)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .col()
                    .gap(u(2.))
                    .px(u(5.))
                    .overflow_y_scroll()
                    .track_scroll(list)
                    .children(tiles),
            )
            .children(more)
            .child(look)
            .into_any_element()
    }

    /// The containers beside an open one, as a strip.
    pub fn box_strip(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let site = self.site();
        let Some(at) = site.at() else { return div().into_any_element() };
        let (q, now) = (&site.projects[at], jiff::Timestamp::now().as_second());
        let colour = p.project(self.seen.colours.get(&q.name).copied().unwrap_or(0));
        let names = &site.shorts[at];
        let short = letters(names.iter().map(|n| n.as_ref()));
        let tiles = q.boxes.iter().zip(names).zip(short).map(|((c, name), short)| {
            let on = site.row.as_deref() == Some(c.id.as_str());
            let says = format!("{name}, {}", self.state_words(c, now).0);
            let (id, state) = (c.id.clone(), glyph(site.state(c), colour, p).into_any_element());
            tile(format!("box-{}", c.name), short, says, on, self.pane == Pane::Boxes, state, p)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.choose_box(&id, cx)))
                .test_support()
                .into_any_element()
        });
        let tiles: Vec<AnyElement> = tiles.collect();
        strip(self.boxes_folder(p, cx), p)
            .child(self.column("box-tiles", tiles, self.row(), &self.rows_scroll, &self.rows_foot, p, cx))
            .into_any_element()
    }

    pub fn side(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.seen.fold_projects {
            return self.side_strip(p, cx);
        }
        let site = self.site();
        let now_here = self.pane == Pane::Projects;
        let mut rows: Vec<AnyElement> = Vec::new();
        for q in &site.projects {
            let on = site.project.as_deref() == Some(q.name.as_str());
            let colour = p.project(self.seen.colours.get(&q.name).copied().unwrap_or(0));
            let used = site.used(q);
            let (hover, name) = (p.hover(), q.name.clone());
            rows.push(
                div()
                    .id(SharedString::from(format!("project-{name}")))
                    .role(Role::ListItem)
                    .aria_label(format!("{name}, {} of {} running", q.up(), q.boxes.len()))
                    .aria_selected(on)
                    .flex_shrink_0()
                    .col()
                    .px(u(12.))
                    .py(u(10.))
                    .rounded(px(8.))
                    .when(on, |d| d.bg(p.sel))
                    .when(!on, |d| d.hover(move |s| s.bg(hover)))
                    // Which list the keys move in.
                    .border_1()
                    .border_color(if on && now_here { p.ghost } else { gpui_kit::transparent_black() })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.pane = Pane::Projects;
                        this.choose_project(&name, cx);
                    }))
                    .child(
                        div()
                            .row()
                            .gap(u(8.))
                            .child(
                                div()
                                    .rest()
                                    .truncate()
                                    .text(15.)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(q.name.clone()),
                            )
                            .child(div().flex_shrink_0().text_color(p.soft).child(match (q.live(), used) {
                                (false, _) => "stopped".into(),
                                (true, 0) => String::new(),
                                (true, m) => words::memory(m),
                            })),
                    )
                    .child(div().truncate().text(12.5).text_color(p.faint).child(q.about.clone()))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(u(3.))
                            .mt(u(7.))
                            .children(q.boxes.iter().map(|c| glyph(site.state(c), colour, p))),
                    )
                    .into_any_element(),
            );
        }
        if self.prefs.empty && !site.empty.is_empty() {
            rows.push(
                div()
                    .px(u(13.))
                    .pt(u(14.))
                    .pb(u(4.))
                    .text(12.5)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.soft)
                    .child("Nothing created yet")
                    .into_any_element(),
            );
            for e in &site.empty {
                // Known only if berth has seen it with containers.
                let known = self.folder_of(self.at, e).is_some();
                let (name, hover, i) = (e.clone(), p.sel, self.at);
                rows.push(
                    div()
                        .px(u(13.))
                        .py(u(2.))
                        .min_h(u(27.))
                        .row()
                        .gap(u(8.))
                        .text_color(p.soft)
                        .child(div().rest().truncate().child(e.clone()))
                        .when(known, |d| {
                            d.child(
                                div()
                                    .id(SharedString::from(format!("compose-{e}")))
                                    .role(Role::Button)
                                    .aria_label(format!("Start {e}"))
                                    .flex_shrink_0()
                                    .px(u(8.))
                                    .py(u(2.))
                                    .rounded(px(6.))
                                    .hover(move |s| s.bg(hover))
                                    .font_weight(FontWeight::MEDIUM)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.compose_up(i, &name, cx);
                                    }))
                                    .child("Start"),
                            )
                        })
                        .into_any_element(),
                );
            }
        }
        let lost = match &site.link {
            Link::Lost(why) => Some(why.clone()),
            _ => None,
        };
        div()
            .w(u(SIDE))
            .flex_shrink_0()
            .col()
            .bg(p.panel)
            .rounded(px(12.))
            .overflow_hidden()
            .child(
                div()
                    .flex_shrink_0()
                    .row()
                    .pl(u(21.))
                    .pr(u(8.))
                    .pt(u(8.))
                    .child(div().rest().text(12.5).text_color(p.faint).child("Projects"))
                    .child(self.projects_folder(p, cx)),
            )
            .when_some(lost, |d, why| {
                d.child(
                    div()
                        .m(u(8.))
                        .mb_0()
                        .p(u(12.))
                        .rounded(px(8.))
                        .bg(p.sel)
                        .col()
                        .gap(u(3.))
                        .child(div().text_color(p.warn).font_weight(FontWeight::SEMIBOLD).child("Not connected"))
                        .child(div().text_color(p.soft).child(format!("{why}. Berth keeps trying."))),
                )
            })
            .child(
                div()
                    .id("projects")
                    .flex_1()
                    .min_h_0()
                    .col()
                    .px(u(8.))
                    .pt(u(4.))
                    .pb(u(8.))
                    .overflow_y_scroll()
                    .track_scroll(&self.side_scroll)
                    .children(rows),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::letters;

    #[test]
    fn names_that_begin_alike_are_told_apart() {
        let of = |names: &[&str]| letters(names.iter().copied());
        assert_eq!(of(&["web", "keycloak", "db"]), ["web", "key", "db"]);
        assert_eq!(of(&["shop01", "shop02", "web"]), ["s01", "s02", "web"]);
        assert_eq!(of(&["web", "web-2"]), ["web", "w-2"]);
        assert_eq!(of(&["docs", "docs"]), ["doc", "doc"], "nothing tells these apart");
        assert_eq!(of(&["bäcker", "", "日本語版"]), ["bäc", "", "日本語"]);
    }
}
