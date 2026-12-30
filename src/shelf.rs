//! Images and volumes: what lies on the disk, whose it is, and what can go.
//!
//! What any container has, even one that is stopped, is kept: it cannot be chosen. There is no
//! button that chooses all volumes.

use std::{collections::HashMap, ops::Range};

use gpui_kit::{
    AnyElement, App, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, accesskit::Toggled, base::TestSupportExt as _,
    component::input::Input, div, prelude::FluentBuilder as _, px, uniform_list,
};

use crate::{
    app::{Berth, Link, Page},
    hint::Hint as _,
    podman::{Container, State},
    stores::{Kind, Stores},
    theme::{self, Palette, Words as _, button, icon, key, mix, u},
    words,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    InUse,
    /// Only stopped containers have it.
    Stopped,
    Nobodys,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub name: String,
    /// What Podman has to be asked to delete, for all of it to go.
    pub names: Vec<String>,
    pub whose: String,
    pub size: Option<u64>,
    /// How much its end would free, where that is not its size.
    pub frees: Option<u64>,
    pub made: i64,
    pub place: Place,
    /// It may hold a database.
    pub mind: bool,
}

struct User<'a> {
    project: &'a str,
    of: &'a Container,
    /// Those that its unit names.
    volumes: Vec<String>,
}

fn place(users: &[&User]) -> Place {
    match users {
        [] => Place::Nobodys,
        all if all.iter().any(|u| u.of.state != State::Stopped) => Place::InUse,
        _ => Place::Stopped,
    }
}

fn whose(users: &[&User]) -> String {
    let mut names: Vec<&str> = users.iter().map(|u| u.project).collect();
    names.sort_unstable();
    names.dedup();
    names.join(", ")
}

/// The rows of a page, the largest first.
fn rows(kind: Kind, s: &Stores, users: &[User]) -> Vec<Row> {
    let mut out: Vec<Row> = match kind {
        Kind::Images => {
            let mut of: HashMap<&str, Vec<&User>> = HashMap::new();
            for u in users {
                // One that systemd made away with is known only by its image's name, and needs it all the same.
                let named = || s.images.iter().find(|i| i.names.contains(&u.of.image)).map_or("", |i| i.id.as_str());
                of.entry(if u.of.image_id.is_empty() { named() } else { &u.of.image_id }).or_default().push(u);
            }
            s.images
                .iter()
                .map(|i| {
                    let by = of.get(i.id.as_str()).map(Vec::as_slice).unwrap_or_default();
                    // Podman counts containers that berth does not show, such as a build's.
                    let other = by.is_empty() && i.used > 0;
                    Row {
                        id: i.id.clone(),
                        name: match i.names.as_slice() {
                            [] => words::short_id(&i.id).to_owned(),
                            [one] => tidy(one).to_owned(),
                            [one, more @ ..] => format!("{} +{}", tidy(one), more.len()),
                        },
                        names: if i.names.is_empty() { vec![i.id.clone()] } else { i.names.clone() },
                        whose: if other { "another container".into() } else { whose(by) },
                        size: Some(i.size),
                        frees: s.disk.as_ref().and_then(|d| d.own.get(&i.id).copied()),
                        made: i.made,
                        place: if other { Place::Stopped } else { place(by) },
                        mind: false,
                    }
                })
                .collect()
        }
        Kind::Volumes => {
            let known: HashMap<&str, &User> = users.iter().map(|u| (u.of.id.as_str(), u)).collect();
            let mut of: HashMap<&str, Vec<&User>> = HashMap::new();
            for (volume, id) in &s.users {
                if let Some(u) = known.get(id.as_str()) {
                    of.entry(volume).or_default().push(u);
                }
            }
            for u in users {
                for v in &u.volumes {
                    let by = of.entry(v).or_default();
                    if !by.iter().any(|o| o.of.id == u.of.id) {
                        by.push(u);
                    }
                }
            }
            s.volumes
                .iter()
                .map(|v| {
                    let by = of.get(v.name.as_str()).map(Vec::as_slice).unwrap_or_default();
                    let whose = if by.is_empty() { v.project.clone().unwrap_or_default() } else { whose(by) };
                    Row {
                        id: v.name.clone(),
                        name: words::short_id(&v.name).to_owned(),
                        names: vec![v.name.clone()],
                        whose,
                        size: v.size,
                        frees: None,
                        made: v.made,
                        place: place(by),
                        mind: words::database(&v.name) || by.iter().any(|u| words::database(&u.of.image)),
                    }
                })
                .collect()
        }
    };
    out.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    out
}

/// `mongo:9` of `docker.io/library/mongo:9`; other places keep their name.
pub fn tidy(name: &str) -> &str {
    let name = name.strip_prefix("docker.io/library/").unwrap_or(name);
    name.strip_prefix("docker.io/").or(name.strip_prefix("localhost/")).unwrap_or(name)
}

impl Berth {
    /// What the page lists, as the search has it.
    pub fn shelf(&self, kind: Kind, cx: &App) -> Vec<Row> {
        let site = self.site();
        let Some(Ok(stores)) = &site.stores else { return Vec::new() };
        let mut volumes = site.unit_volumes();
        let users: Vec<User> = site
            .projects
            .iter()
            .flat_map(|p| p.boxes.iter().map(|of| (&p.name, of)))
            .map(|(project, of)| User { project, of, volumes: volumes.remove(&of.id).unwrap_or_default() })
            .collect();
        let query = self.shelf_box.read(cx).value().trim().to_lowercase();
        let mut all = rows(kind, stores, &users);
        all.retain(|r| {
            let within = |t: &str| t.to_lowercase().contains(&query);
            within(&r.name) || within(&r.whose) || r.names.iter().any(|n| within(n))
        });
        all
    }

    pub fn pick(&mut self, r: &Row) {
        if r.place == Place::Nobodys && !self.picked.remove(&r.id) {
            self.picked.insert(r.id.clone());
        }
    }

    pub fn pick_this(&mut self, cx: &mut Context<Self>) {
        if let Page::Store(kind) = self.page
            && self.busy.is_none()
            && let Some(r) = self.shelf(kind, cx).get(self.shelf_at)
        {
            self.pick(r);
            cx.notify();
        }
    }

    /// All images that have no name and no container: what old builds left behind.
    pub fn pick_nameless(&mut self, cx: &mut Context<Self>) {
        let nameless = |r: &Row| r.place == Place::Nobodys && r.names == [r.id.clone()];
        let ids: Vec<String> = self.shelf(Kind::Images, cx).into_iter().filter(nameless).map(|r| r.id).collect();
        self.picked.extend(ids);
        cx.notify();
    }

    pub fn store(&mut self, kind: Kind, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let site = self.site();
        let panel = div().flex_1().min_h_0().mx(u(20.)).mb(u(20.)).bg(p.panel).rounded(px(12.)).overflow_hidden().col();
        let word = if kind == Kind::Images { "images" } else { "volumes" };
        let stores = match (&site.stores, &site.link) {
            (Some(Ok(s)), _) => s,
            (Some(Err(why)), _) | (None, Link::Lost(why)) => {
                let why = why.clone();
                return panel
                    .middle()
                    .child(
                        div()
                            .text(17.)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("The {word} could not be read")),
                    )
                    .child(div().text_color(p.soft).child(why))
                    .into_any_element();
            }
            _ => {
                return panel
                    .middle()
                    .child(div().text_color(p.soft).child(format!("Reading the {word}")))
                    .into_any_element();
            }
        };
        let rows = self.shelf(kind, cx);
        let searching = !self.shelf_box.read(cx).value().is_empty();
        let sum = || rows.iter().filter_map(|r| r.size).sum::<u64>();
        // What images share is on the disk once.
        let shared = stores.disk.as_ref().map(|d| d.images).filter(|_| kind == Kind::Images && !searching);
        let sized = stores.disk.is_some();
        let n = rows.len();
        let word = if n == 1 { &word[..word.len() - 1] } else { word };
        let title = if sized {
            format!("{} in {n} {word}", words::memory(shared.unwrap_or_else(sum)))
        } else {
            format!("{n} {word}")
        };
        let about = match kind {
            Kind::Images => "What containers are made from. Shared layers count once.",
            Kind::Volumes => "Volumes keep a project's data, databases included, after its containers are gone.",
        };
        let wide = f32::from(self.width(window)) / theme::scale() - 40.;
        let all = if wide > 1060. { "Choose all without a name" } else { "All without a name" };
        let newer = site.newer.len();
        let fetch = (kind == Kind::Images).then(|| {
            // Its key is on each of them; its words only where there is room.
            let bare = wide <= 1060.;
            let say = |t: String| (!bare).then(|| t.into());
            let look = if newer == 0 { "Look for newer ones".to_owned() } else { format!("Fetch {newer} newer") };
            div()
                .flex_shrink_0()
                .row()
                .gap(u(8.))
                .child(
                    button("get-image", Some("arrow-down"), say("Get an image".into()), false, p)
                        .aria_label("Get an image")
                        .when(bare, |d| d.hint("Get an image", None))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_get(window, cx)))
                        .child(key("A", p))
                        .test_support(),
                )
                .child(
                    button("build-image", Some("hammer"), say("Build".into()), false, p)
                        .aria_label("Build an image")
                        .when(bare, |d| d.hint("Build an image", None))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_recipes(window, cx)))
                        .child(key("B", p))
                        .test_support(),
                )
                .child(
                    button("newer-images", Some("refresh-cw"), say(look.clone()), newer > 0, p)
                        .aria_label(look.clone())
                        .when(bare, |d| d.hint(look, None))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.newer(cx)))
                        .child(if newer > 0 { div().opacity(0.7).text(11.5).child("N") } else { key("N", p) })
                        .test_support(),
                )
        });
        let nameless = kind == Kind::Images
            && rows.iter().any(|r| r.place == Place::Nobodys && r.names[0] == r.id && !self.picked.contains(&r.id));
        let head = div()
            .flex_shrink_0()
            .row()
            .gap(u(10.))
            .px(u(22.))
            .pt(u(16.))
            .pb(u(14.))
            .child(
                div()
                    .rest()
                    .child(div().truncate().text(26.).line_height(u(31.)).font_weight(FontWeight::BOLD).child(title))
                    .child(div().truncate().text_color(p.soft).child(about)),
            )
            .when(nameless, |d| {
                d.child(
                    button("pick-nameless", None, Some(all.into()), false, p)
                        .aria_label("Choose all without a name")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_nameless(cx)))
                        .test_support(),
                )
            })
            .children(fetch)
            .child(
                div()
                    .flex_shrink_0()
                    .w(u(210.))
                    .h(u(34.))
                    .row()
                    .pl(u(9.))
                    .rounded(px(8.))
                    .bg(p.hover())
                    .child(icon("search", 16.).text_color(p.faint))
                    .child(Input::new(&self.shelf_box).appearance(false).px(u(6.)).cleanable(true)),
            );

        // Of images only what is their own; what several of them share is a part of its own. So the
        // parts together are what is on the disk.
        let part = |at: Place| -> u64 {
            let of = |r: &Row| if kind == Kind::Images { r.frees } else { r.size };
            rows.iter().filter(|r| r.place == at).filter_map(of).sum()
        };
        let mut parts: Vec<(&'static str, u64, gpui_kit::Hsla)> = [
            (Place::InUse, "In use", p.ink),
            (Place::Stopped, "Stopped projects", mix(p.ink, p.panel, 0.62)),
            (Place::Nobodys, "Not used", mix(p.ink, p.panel, 0.34)),
        ]
        .into_iter()
        .filter(|(k, ..)| rows.iter().any(|r| r.place == *k))
        .map(|(k, name, colour)| (name, part(k), colour))
        .collect();
        let own: u64 = parts.iter().map(|x| x.1).sum();
        if let Some(rest) = shared.map(|s| s.saturating_sub(own)).filter(|r| *r > 0) {
            parts.push(("Shared by several", rest, mix(p.ink, p.panel, 0.16)));
        }
        let all = parts.iter().map(|x| x.1).sum::<u64>().max(1) as f32;
        let each = 1. / parts.len().max(1) as f32;
        let bar = div().flex_shrink_0().flex().gap(px(2.)).px(u(22.)).pb(u(14.)).children(parts.into_iter().map(
            |(name, part, colour)| {
                div()
                    .min_w(u(118.))
                    .flex_basis(gpui_kit::relative(if sized { part as f32 / all } else { each }))
                    .flex_shrink(1.)
                    .flex_grow(0.)
                    .child(div().h(u(26.)).rounded(px(4.)).bg(colour))
                    .child(div().mt(u(6.)).font_weight(FontWeight::SEMIBOLD).child(if sized {
                        words::memory(part)
                    } else {
                        "…".into()
                    }))
                    .child(div().text(12.5).text_color(p.soft).child(name))
            },
        ));

        let cols = Cols { wide: wide > 1060., now: jiff::Timestamp::now().as_second(), kind };
        let names = div()
            .flex_shrink_0()
            .h(u(28.))
            .row()
            .px(u(22.))
            .text(12.5)
            .text_color(p.faint)
            .child(div().w(u(34.)).flex_shrink_0())
            .child(div().rest().child(if kind == Kind::Images { "Image" } else { "Volume" }))
            .child(div().w(u(200.)).flex_shrink_0().child("Project"))
            .child(div().w(u(100.)).flex_shrink_0().child("Size"))
            .when(kind == Kind::Images, |d| d.child(div().w(u(100.)).flex_shrink_0().child("Frees")))
            .child(div().w(u(130.)).flex_shrink_0().child("Made"))
            .when(cols.wide, |d| d.child(div().w(u(210.)).flex_shrink_0()))
            .when(kind == Kind::Images, |d| d.child(div().w(u(RUN)).flex_shrink_0()));
        let chosen: Vec<&Row> = rows.iter().filter(|r| self.picked.contains(&r.id)).collect();
        let foot = (!chosen.is_empty() || self.busy.is_some()).then(|| {
            let n = chosen.len();
            let size: u64 = chosen.iter().filter_map(|r| if kind == Kind::Images { r.frees } else { r.size }).sum();
            let one = if kind == Kind::Images { "image" } else { "volume" };
            let data = chosen.iter().filter(|r| r.mind).count();
            let more = match (kind, data) {
                // Two that share a layer free it only together.
                (Kind::Images, _) => format!("Frees at least {}", words::memory(size)),
                (_, 0) if n == 1 => "It does not look like a database. This can't be undone.".into(),
                (_, 1) if n == 1 => "It may hold a database. This can't be undone.".into(),
                (_, 0) => "None of them looks like a database. This can't be undone.".into(),
                (_, 1) => "One of them may hold a database. This can't be undone.".into(),
                (_, d) => format!("{d} of them may hold a database. This can't be undone."),
            };
            let title = match kind {
                Kind::Images => format!("{n} {one}{} chosen", if n == 1 { "" } else { "s" }),
                Kind::Volumes => {
                    format!("{n} {one}{} chosen, {}", if n == 1 { "" } else { "s" }, words::memory(size))
                }
            };
            let foot = div()
                .flex_shrink_0()
                .row()
                .gap(u(8.))
                .px(u(22.))
                .py(u(12.))
                .border_t_1()
                .border_color(p.line)
                .rounded_b(px(12.))
                .bg(p.raise);
            if let Some(busy) = &self.busy {
                return foot.h(u(64.)).child(div().font_weight(FontWeight::SEMIBOLD).child(busy.clone()));
            }
            foot.child(
                div()
                    .rest()
                    .child(div().text(15.).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().truncate().text_color(if data > 0 { p.warn } else { p.soft }).child(more)),
            )
            .when(kind == Kind::Volumes, |d| {
                d.child(
                    button("copy-picked", Some("save"), Some("Save a copy first".into()), false, p)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_picked(cx)))
                        .child(key("C", p))
                        .test_support(),
                )
            })
            .child(
                button("delete-picked", Some("trash"), Some(format!("Delete {n}").into()), true, p)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask_picked(cx)))
                    .test_support(),
            )
        });
        let none = rows.is_empty().then(|| {
            div().absolute().top(u(10.)).left(u(56.)).text_color(p.faint).child(if searching {
                "Nothing has that name"
            } else {
                "There is nothing"
            })
        });
        let pal = *p;
        let count = rows.len();
        let rows = std::rc::Rc::new(rows);
        let list = uniform_list(
            "shelf",
            count,
            cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
                range.map(|i| this.shelf_row(i, &rows[i], &cols, &pal, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.shelf_list)
        .size_full();
        panel
            .child(head)
            .child(bar)
            .child(names)
            .child(div().flex_1().min_h_0().relative().child(list).children(none))
            .children(foot)
            .into_any_element()
    }

    fn shelf_row(&self, i: usize, r: &Row, of: &Cols, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let free = r.place == Place::Nobodys;
        let (at, on) = (self.shelf_at == i, self.picked.contains(&r.id));
        let nameless =
            of.kind == Kind::Images && r.names[0] == r.id || r.name.len() < r.id.len() && of.kind == Kind::Volumes;
        let newer = of.kind == Kind::Images && r.names.iter().any(|n| self.site().newer.contains(n));
        let (note, warn) = match (r.place, r.mind) {
            _ if newer => ("a newer one is there".to_owned(), false),
            (Place::InUse, _) => ("in use now".to_owned(), false),
            (Place::Stopped, _) => ("kept for its containers".into(), false),
            (_, true) => ("may hold a database".into(), true),
            _ => (String::new(), false),
        };
        let hover = p.hover();
        let row = r.clone();
        let sign = if free {
            div()
                .size(u(17.))
                .rounded(px(5.))
                .border_1()
                .border_color(if on { p.btn } else { p.ghost })
                .when(on, |d| d.bg(p.btn).middle().child(icon("check", 13.).text_color(p.btnt)))
        } else {
            div().w(u(17.)).child(icon("lock", 15.).text_color(p.faint))
        };
        let size = |b: Option<u64>| b.map_or("…".to_owned(), words::memory);
        div()
            .id(SharedString::from(format!("shelf-{i}")))
            .group("shelf-row")
            .role(Role::CheckBox)
            .aria_label(format!("{}, {}, {note}", r.name, size(r.size)))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .w_full()
            .h(u(37.))
            .row()
            .px(u(22.))
            .border_t_1()
            .border_color(p.hair)
            .when(on, |d| d.bg(p.sel))
            .when(!on && at, |d| d.bg(hover))
            .when(!on && !at, |d| d.hover(move |s| s.bg(hover)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.shelf_at = i;
                if this.busy.is_none() {
                    this.pick(&row);
                }
                cx.notify();
            }))
            .child(div().w(u(34.)).flex_shrink_0().child(sign))
            .child(
                div()
                    .rest()
                    .pr(u(14.))
                    .row()
                    .gap(u(9.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(if nameless { FontWeight::NORMAL } else { FontWeight::SEMIBOLD })
                            .when(nameless, |d| d.text_color(p.soft))
                            .child(r.name.clone()),
                    )
                    .when(nameless, |d| d.child(div().flex_shrink_0().text(12.5).text_color(p.faint).child("no name"))),
            )
            .child(
                div()
                    .w(u(200.))
                    .pr(u(12.))
                    .flex_shrink_0()
                    .truncate()
                    .text_color(p.soft)
                    .child(if r.whose.is_empty() { "none".into() } else { r.whose.clone() }),
            )
            .child(div().w(u(100.)).flex_shrink_0().font_weight(FontWeight::MEDIUM).child(size(r.size)))
            .when(of.kind == Kind::Images, |d| {
                d.child(div().w(u(100.)).flex_shrink_0().text_color(p.soft).child(size(r.frees)))
            })
            .child(div().w(u(130.)).flex_shrink_0().text_color(p.soft).child(if r.made > 0 {
                words::ago(of.now - r.made)
            } else {
                String::new()
            }))
            .when(of.wide, |d| {
                d.child(
                    div()
                        .w(u(210.))
                        .flex_shrink_0()
                        .truncate()
                        .text_color(if warn {
                            p.warn
                        } else if newer {
                            p.ink
                        } else {
                            p.faint
                        })
                        .when(newer, |d| d.font_weight(FontWeight::MEDIUM))
                        .child(note),
                )
            })
            .when(of.kind == Kind::Images, |d| {
                let (image, sel) = (r.names[0].clone(), p.sel);
                // Seen where the cursor or the pointer is: twenty of them would be a wall.
                d.child(
                    div()
                        .id(SharedString::from(format!("run-image-{i}")))
                        .role(Role::Button)
                        .hint(format!("Run {}", r.name), at.then_some("R"))
                        .w(u(RUN))
                        .h(u(28.))
                        .flex_shrink_0()
                        .middle()
                        .rounded(px(7.))
                        .hover(move |s| s.bg(sel))
                        .when(!at, |d| d.invisible().group_hover("shelf-row", |s| s.visible()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.shelf_at = i;
                            this.open_run(this.at, &image, window, cx);
                        }))
                        .child(icon("play", 16.).text_color(p.soft))
                        .test_support(),
                )
            })
            .into_any_element()
    }
}

/// So wide is the place of the button that runs an image.
const RUN: f32 = 34.;

struct Cols {
    wide: bool,
    now: i64,
    kind: Kind,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        podman::{Image, Volume},
        projects::tests::boxed,
    };

    /// systemd makes away with a container that it stops. Nothing of it may look free for that.
    #[test]
    fn what_a_stopped_unit_needs_is_kept() {
        let mut gone = boxed("db", None, &[], false);
        (gone.id, gone.image_id, gone.image) = ("unit:db.service".into(), String::new(), "localhost/db:1".into());
        let users = [User { project: "db", of: &gone, volumes: vec!["db-data".into()] }];
        let (names, digests) = (vec!["localhost/db:1".to_owned()], Vec::new());
        let volume = |name: &str| Volume { name: name.into(), nameless: false, project: None, made: 0, size: None };
        let s = Stores {
            images: vec![Image { id: "i1".into(), names, size: 1, made: 0, used: 0, digests }],
            volumes: vec![volume("db-data"), volume("other")],
            disk: None,
            users: Vec::new(),
        };
        let got = |kind| rows(kind, &s, &users).into_iter().map(|r| (r.name, r.place)).collect::<Vec<_>>();
        assert_eq!(got(Kind::Images), [("db:1".into(), Place::Stopped)]);
        assert_eq!(got(Kind::Volumes), [("db-data".into(), Place::Stopped), ("other".into(), Place::Nobodys)]);
    }

    #[test]
    fn what_any_container_has_is_kept() {
        let (mut up, mut down) = (boxed("web", Some("p"), &[], true), boxed("db", Some("q"), &[], false));
        (up.image_id, down.image_id) = ("i1".into(), "i2".into());
        let users = [
            User { project: "p", of: &up, volumes: Vec::new() },
            User { project: "q", of: &down, volumes: Vec::new() },
        ];
        let image = |id: &str, names: &[&str], used| Image {
            id: id.into(),
            names: names.iter().map(|n| (*n).into()).collect(),
            size: 1,
            made: 0,
            used,
            digests: Vec::new(),
        };
        let volume = |name: &str| Volume { name: name.into(), nameless: false, project: None, made: 0, size: None };
        let s = Stores {
            images: vec![
                image("i1", &["docker.io/library/a:1"], 1),
                image("i2", &["localhost/b:1", "b:2"], 1),
                image("i3", &[], 0),
                image("i4", &["d:1"], 1),
            ],
            volumes: vec![volume("data"), volume("old"), volume("spare_pgdata")],
            disk: None,
            users: vec![("data".into(), up.id.clone()), ("old".into(), down.id.clone())],
        };
        let got = |kind| rows(kind, &s, &users).into_iter().map(|r| (r.name, r.place, r.mind)).collect::<Vec<_>>();
        assert_eq!(
            got(Kind::Images),
            [
                ("a:1".into(), Place::InUse, false),
                ("b:1 +1".into(), Place::Stopped, false),
                ("d:1".into(), Place::Stopped, false),
                ("i3".into(), Place::Nobodys, false),
            ]
        );
        // The containers of the example are made from mongo's image.
        assert_eq!(
            got(Kind::Volumes),
            [
                ("data".into(), Place::InUse, true),
                ("old".into(), Place::Stopped, true),
                ("spare_pgdata".into(), Place::Nobodys, true),
            ]
        );
    }
}
