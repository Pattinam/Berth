//! The chosen project: its containers, and what they write.

use std::collections::VecDeque;

use gpui_kit::{
    AnyElement, ClickEvent, ClipboardItem, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, PathBuilder, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    base::TestSupportExt as _, canvas, div, point, prelude::FluentBuilder as _, px,
};

use crate::{
    act::{Phase, What},
    app::{Berth, Link, Pane, TRACE},
    bar::glyph,
    doing::Of,
    hint::Hint as _,
    podman::{Container, State},
    prefs::Rows,
    theme::{Palette, Words as _, button, icon, u},
    words,
};

/// The processor over the last minute or so, against its own peak or a tenth of a processor,
/// whichever is more: what does nothing lies flat.
fn trace(of: &VecDeque<f32>, colour: Hsla) -> impl IntoElement {
    line_of(of.iter().copied().collect(), TRACE, 10., colour).w(u(92.)).h(u(22.))
}

/// The last `n` values as a line that ends at the right; `least`: the height of the whole, or
/// more if one is higher.
pub fn line_of(of: Vec<f32>, n: usize, least: f32, colour: Hsla) -> impl IntoElement + gpui_kit::Styled {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            if of.len() < 2 {
                return;
            }
            let peak = of.iter().copied().fold(least, f32::max) * 1.08;
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let at = |i: usize| {
                let x = w - (of.len() - 1 - i) as f32 * w / (n - 1) as f32;
                b.origin + point(px(x), px(h - 1. - of[i] / peak * (h - 2.)))
            };
            let mut line = PathBuilder::stroke(px(1.5));
            let mut under = PathBuilder::fill();
            line.move_to(at(0));
            under.move_to(point(at(0).x, b.bottom()));
            under.line_to(at(0));
            for i in 1..of.len() {
                line.line_to(at(i));
                under.line_to(at(i));
            }
            under.line_to(point(at(of.len() - 1).x, b.bottom()));
            under.close();
            if let Ok(under) = under.build() {
                window.paint_path(under, colour.opacity(0.16));
            }
            if let Ok(line) = line.build() {
                window.paint_path(line, colour);
            }
        },
    )
}

impl Berth {
    /// How a container is, in words, and whether that needs a look: what berth does to it goes
    /// before what Podman says.
    pub fn state_words(&self, c: &Container, now: i64) -> (String, bool) {
        let s = self.site();
        match s.doing.get(&c.id) {
            Some(Phase::Waits(on)) => (format!("waits for {}", s.short(on).unwrap_or_default()), false),
            Some(Phase::Starting) => ("starting".into(), false),
            Some(Phase::Stopping) => ("stopping".into(), false),
            Some(Phase::Deleting) => ("being deleted".into(), false),
            Some(Phase::Ready(took, at)) if at.elapsed().as_secs() < 8 && c.state == State::Running => {
                (format!("ready in {:.1} s", took.as_secs_f32()), false)
            }
            _ => words::state(c, now),
        }
    }

    /// The chosen project in a panel so wide.
    pub fn project(&mut self, wide: f32, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let panel = div().flex_1().min_w_0().bg(p.panel).rounded(px(12.)).overflow_hidden().col();
        let site = self.site();
        let Some((at, q)) = site.at().map(|i| (i, &site.projects[i])) else {
            let (title, more) = match &site.link {
                Link::Up => {
                    ("No containers".to_owned(), "What you start with Podman shows up here by itself.".to_owned())
                }
                Link::Lost(why) => (format!("{} is not connected", site.name()), format!("{why}. Berth keeps trying.")),
                _ => (format!("Connecting to {}", site.name()), String::new()),
            };
            return panel
                .middle()
                .child(
                    div()
                        .col()
                        .items_center()
                        .gap(u(6.))
                        .max_w(u(460.))
                        .text_center()
                        .child(div().text(17.).font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(div().text_color(p.soft).child(more)),
                )
                .into_any_element();
        };
        let now = jiff::Timestamp::now().as_second();
        let number = self.seen.colours.get(&q.name).copied().unwrap_or(0);
        let (colour, line) = (p.project(number), p.trace(number));

        let up = q.up();
        let since = q.boxes.iter().filter(|c| c.up()).map(|c| c.started).max();
        // Beside an open container there is room for names and figures only.
        let narrow = self.drawer;
        let going = q.boxes.iter().filter(|c| {
            matches!(site.doing.get(&c.id), Some(Phase::Starting | Phase::Waits(_) | Phase::Stopping | Phase::Deleting))
        });
        let going = going.count();
        let starting = q.boxes.iter().any(|c| matches!(site.doing.get(&c.id), Some(Phase::Starting | Phase::Waits(_))));
        let about = match since {
            Some(t) if up == q.boxes.len() => format!("{}, running for {}", q.about, words::long(now - t)),
            Some(_) => format!("{}, {up} of {} running", q.about, q.boxes.len()),
            None => match q.boxes.iter().map(|c| c.ended).max() {
                Some(t) if t > 0 => format!("{}, stopped {} ago", q.about, words::long(now - t)),
                _ => format!("{}, never started", q.about),
            },
        };
        // The project's own page, if one of its containers has one.
        let address = q
            .boxes
            .iter()
            .zip(&site.shorts[at])
            .filter_map(|(c, s)| Some((s.as_ref() != q.name, self.link_of(c)?)))
            .min_by_key(|(other, _)| *other)
            .map(|(_, a)| a);
        let head = div()
            .flex_shrink_0()
            .row()
            .gap(u(8.))
            .px(u(22.))
            .pt(u(16.))
            .pb(u(12.))
            .child(
                div()
                    .rest()
                    .child(
                        div()
                            .truncate()
                            .text(26.)
                            .line_height(u(31.))
                            .font_weight(FontWeight::BOLD)
                            .child(q.name.clone()),
                    )
                    .child(div().truncate().text_color(p.soft).child(about)),
            )
            .when_some(address.filter(|_| wide > 700.), |d, a| {
                let open = a.clone();
                d.child(
                    button("open-project", Some("external-link"), Some(a.into()), false, p)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_address(&open, cx)))
                        .test_support(),
                )
            });
        let words = !narrow && wide > 560.;
        let name = q.name.clone();
        // Newer images were fetched, and wait for it to be made anew.
        let behind = site.behind(q).len();
        let head = head.when(behind > 0 && going == 0, |d| {
            d.child(
                button("project-anew", Some("arrow-down"), words.then(|| "Newer image".into()), false, p)
                    .hint(format!("{behind} run an older image. Make {name} anew"), (!words).then_some("N"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.newer(cx)))
                    .when(words, |d| d.child(crate::theme::key("N", p)))
                    .test_support(),
            )
        });
        let act = |what: What, long: String, cx: &mut Context<Self>| {
            let name = name.clone();
            button(
                SharedString::from(format!("project-{}", what.name())),
                Some(what.sign()),
                words.then(|| long.clone().into()),
                false,
                p,
            )
            // The keys mean the project only while the cursor is on it.
            .when(!words, |d| d.hint(long, what.key().filter(|_| !self.on_box())))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.want(this.at, what, Of::Project(name.clone()), cx);
            }))
            .test_support()
        };
        let head = if going > 0 {
            let ready = q.boxes.len() - going;
            let text = match (starting, words) {
                (_, false) => format!("{ready} of {}", q.boxes.len()),
                (true, _) => format!("Starting, {ready} of {} ready", q.boxes.len()),
                _ => "Stopping".into(),
            };
            head.child(
                div()
                    .h(u(34.))
                    .row()
                    .gap(u(9.))
                    .px(u(13.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.line)
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .child(glyph(State::Moving, colour, p))
                    .child(text),
            )
        } else {
            head.when(up > 0, |d| d.child(act(What::Restart, "Restart".into(), cx)))
                .when(q.live(), |d| d.child(act(What::Stop, "Stop project".into(), cx)))
                .when(!q.live(), |d| d.child(act(What::Start, "Start project".into(), cx)))
        }
        .child(
            button("project-more", Some("more"), None, false, p)
                .hint("Everything that can be done with it", (!self.on_box()).then_some("."))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.pane = Pane::Projects;
                    this.open_menu(window, cx);
                }))
                .test_support(),
        )
        .when(narrow, |d| d.child(self.boxes_folder(p, cx)));

        let (compact, high, least) = self.list_high(q.boxes.len());
        let (graph, state) = (wide > 780., wide > 660.);
        let columns = Columns {
            graph,
            state,
            compact,
            now,
            colour,
            line,
            address: !narrow && wide > 560.,
            acts: wide >= 920.,
            opens: !narrow,
        };
        let names = div()
            .flex_shrink_0()
            .h(u(28.))
            .row()
            .px(u(22.))
            .text(12.5)
            .text_color(p.faint)
            .child(div().w(u(26.)).flex_shrink_0())
            .child(div().rest().truncate().child("Container"))
            .child(div().w(u(if graph { 170. } else { 70. })).flex_shrink_0().child("Processor"))
            .child(div().w(u(90.)).flex_shrink_0().child("Memory"))
            .when(state, |d| d.child(div().w(u(146.)).flex_shrink_0().child(if up > 0 { "Up for" } else { "State" })))
            .when(columns.address, |d| d.child(div().w(u(ADDRESS)).flex_shrink_0().child("Address")))
            .when(columns.acts, |d| d.child(div().w(u(ACTS)).flex_shrink_0()))
            .when(columns.opens, |d| d.child(div().w(u(24.)).flex_shrink_0()));
        let rows: Vec<AnyElement> =
            q.boxes.iter().zip(&site.shorts[at]).map(|(c, name)| self.row_of(c, name, &columns, p, cx)).collect();
        if narrow {
            // The rows are its own children, so that the chosen one can be brought into view.
            let beside = div()
                .id("beside")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.rows_scroll)
                .children(rows)
                .children(self.belongings(p));
            return panel.child(head).child(names).child(beside).into_any_element();
        }
        let table = div()
            .id("containers")
            .min_h(u(least))
            // Where the height of the logs was chosen, the list has all the rest.
            .map(|d| if self.seen.logs.is_some() { d.flex_1() } else { d.flex_shrink(1.).h(u(high)) })
            .overflow_y_scroll()
            .track_scroll(&self.rows_scroll)
            .children(rows);
        let logs = self.logs(at, p, window, cx);
        panel.child(head).child(names).child(table).child(logs).into_any_element()
    }

    /// Whether the rows of so many containers are low ones, how high they are together, and how
    /// much of that is always seen.
    pub fn list_high(&self, n: usize) -> (bool, f32, f32) {
        let compact = match self.prefs.rows {
            Rows::Auto => n > 7,
            Rows::Roomy => false,
            Rows::Compact => true,
        };
        let (row, least) = if compact { (33., 99.) } else { (43., 86.) };
        let high = row * n as f32;
        (compact, high, high.min(least))
    }

    fn row_of(
        &self,
        c: &Container,
        name: &SharedString,
        of: &Columns,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let site = self.site();
        let on = site.row.as_deref() == Some(c.id.as_str());
        let keys = on && self.pane == Pane::Boxes;
        let used = site.uses.get(&c.id);
        let (state, look) = self.state_words(c, of.now);
        let quiet = c.state == State::Stopped && !site.doing.contains_key(&c.id);
        let (hover, id, twice) = (p.hover(), c.id.clone(), c.id.clone());
        let title = div()
            .truncate()
            .text(14.)
            .font_weight(FontWeight::SEMIBOLD)
            .when(quiet, |d| d.text_color(p.soft))
            .child(name.clone());
        let image = div()
            .truncate()
            .text(12.5)
            .line_height(u(15.))
            .text_color(p.faint)
            .child(words::image(&c.image).to_owned());
        let naming = if of.compact {
            div().rest().row().gap(u(9.)).child(title.flex_shrink_0()).child(image.min_w_0())
        } else {
            div().rest().child(title).child(image)
        };
        let cpu = used.and_then(|u| u.cpu).filter(|_| c.up());
        div()
            .id(SharedString::from(format!("box-{}", c.name)))
            .role(Role::Row)
            .aria_label(format!("{name}, {state}"))
            .aria_selected(on)
            .flex_shrink_0()
            .h(u(if of.compact { 33. } else { 43. }))
            .row()
            .px(u(22.))
            .border_t_1()
            .border_color(p.hair)
            .when(on, |d| d.bg(if keys { p.sel } else { p.hover() }))
            .when(!on, |d| d.hover(move |s| s.bg(hover)))
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                // A click says which one, and leaves everything where it is. It opens with the second.
                match (e.click_count(), this.drawer) {
                    (1, false) => this.show_logs_of(&id, cx),
                    (1, true) => this.choose_box(&id, cx),
                    (2, false) => {
                        this.choose_box(&id, cx);
                        this.open_box(cx);
                    }
                    _ => {}
                }
            }))
            .test_support()
            .child(div().w(u(26.)).flex_shrink_0().child(glyph(site.state(c), of.colour, p)))
            .child(naming.pr(u(14.)))
            .child(
                div()
                    .w(u(if of.graph { 170. } else { 70. }))
                    .flex_shrink_0()
                    .row()
                    .child(div().w(u(58.)).font_weight(FontWeight::MEDIUM).children(cpu.map(|v| format!("{v:.1}%"))))
                    .when(of.graph && c.up(), |d| d.children(used.map(|u| trace(&u.trace, of.line)))),
            )
            .child(
                div()
                    .w(u(90.))
                    .flex_shrink_0()
                    .font_weight(FontWeight::MEDIUM)
                    .children(used.filter(|u| c.up() && u.memory > 0).map(|u| words::memory(u.memory))),
            )
            .when(of.state, |d| {
                d.child(
                    div()
                        .w(u(146.))
                        .flex_shrink_0()
                        .pr(u(10.))
                        .truncate()
                        .text_color(if look { p.warn } else { p.soft })
                        .child(state),
                )
            })
            .when(of.address, |d| d.child(self.address_of(c, &twice, p, cx)))
            .when(of.acts, |d| d.child(self.acts_of(c, on, p, cx)))
            .when(of.opens, |d| d.child(self.opener(c, name, on, p, cx)))
            .into_any_element()
    }

    /// Opens a container beside the list. On every row, as nothing else on it says that it can be.
    fn opener(&self, c: &Container, name: &SharedString, on: bool, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let (id, hover) = (c.id.clone(), p.line);
        div()
            .id(SharedString::from(format!("open-{}", c.name)))
            .role(Role::Button)
            .hint(format!("Open {name}"), (on && self.on_box()).then_some("Enter"))
            .flex_shrink_0()
            .size(u(28.))
            .ml(u(4.))
            .mr(u(-8.))
            .middle()
            .rounded(px(7.))
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.choose_box(&id, cx);
                this.open_box(cx);
            }))
            .child(icon("chevron-right", 16.).text_color(if on { p.soft } else { p.faint }))
            .test_support()
            .into_any_element()
    }

    /// What can be done with a container at once, on its row while it is chosen or under the pointer.
    fn acts_of(&self, c: &Container, on: bool, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let cell = div().w(u(ACTS)).flex_shrink_0().row().justify_end().gap(u(2.));
        let doing = self.site().doing.get(&c.id).is_some_and(|p| !matches!(p, Phase::Ready(..)));
        if !on || doing || self.site().state(c) == State::Moving {
            return cell.into_any_element();
        }
        let hover = p.line;
        let one = |id: &'static str, sign: &'static str, words: &'static str, key: Option<&'static str>| {
            div()
                .id(id)
                .role(Role::Button)
                .hint(words, key)
                .size(u(28.))
                .middle()
                .rounded(px(7.))
                .hover(move |s| s.bg(hover))
                .child(icon(sign, 17.).text_color(p.soft))
        };
        let act = |id: &'static str, what: What, cx: &mut Context<Self>| {
            let of = c.id.clone();
            one(id, what.sign(), what.name(), self.key_of(c, what))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.want(this.at, what, Of::Box(of.clone()), cx);
                }))
                .test_support()
        };
        match c.state {
            State::Running => cell
                .child(
                    one("row-shell", "terminal", "Shell in the container", Some("T"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.shell(cx);
                        }))
                        .test_support(),
                )
                .child(act("row-restart", What::Restart, cx))
                .child(act("row-stop", What::Stop, cx)),
            State::Paused => cell.child(act("row-resume", What::Resume, cx)).child(act("row-stop", What::Stop, cx)),
            _ => cell.child(act("row-start", What::Start, cx)),
        }
        .into_any_element()
    }

    /// The key that does this with the container, if the cursor is on it.
    pub fn key_of(&self, c: &Container, what: What) -> Option<&'static str> {
        // A paused one goes on with S, and does not stop.
        let other = c.state == State::Paused && what == What::Stop;
        what.key().filter(|_| self.on_box() && !other)
    }

    fn address_of(&self, c: &Container, id: &str, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let cell = div().w(u(ADDRESS)).flex_shrink_0().row();
        let Some(first) = c.ports.first() else { return cell.into_any_element() };
        let site = self.site();
        let host = (!site.here()).then_some(site.key.as_str());
        let up = c.state == State::Running;
        let link = self.link_of(c);
        let far = !site.here() && !first.open;
        // A port of this laptop that the whole network can reach is worth knowing; on a computer
        // that is there to serve others it is the point.
        let watch = site.here() && first.open && up;
        let text = match (&link, watch) {
            (Some(a), false) => a.clone(),
            (_, true) => format!("{}, open to network", first.host),
            _ if far => format!("{}, only there", first.host),
            _ => words::address(first, host),
        };
        let more = c.ports.len() - 1;
        let sign = match (&link, watch) {
            (Some(_), false) => "external-link",
            (_, true) => "globe",
            _ => "copy",
        };
        let colour = match (watch, up) {
            (true, _) => p.warn,
            (_, true) => p.ink,
            _ => p.faint,
        };
        let copy = link.clone().unwrap_or_else(|| words::address(first, host));
        let hover = p.sel;
        cell.child(
            div()
                .id(SharedString::from(format!("address-{id}")))
                .role(Role::Link)
                .aria_label(text.clone())
                .max_w_full()
                .row()
                .gap(u(6.))
                .px(u(6.))
                .ml(u(-6.))
                .h(u(26.))
                .rounded(px(6.))
                .text_color(colour)
                .when(up, |d| d.hover(move |s| s.bg(hover)))
                .when(watch, |d| d.font_weight(FontWeight::MEDIUM))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    match &link {
                        Some(a) => this.open_address(a, cx),
                        None => cx.write_to_clipboard(ClipboardItem::new_string(copy.clone())),
                    }
                }))
                .when(up, |d| d.child(icon(sign, 15.).text_color(if watch { p.warn } else { p.faint })))
                .child(div().min_w_0().truncate().child(text))
                .when(more > 0, |d| d.child(div().flex_shrink_0().text_color(p.faint).child(format!("+{more}")))),
        )
        .into_any_element()
    }
}

const ADDRESS: f32 = 186.;
const ACTS: f32 = 92.;

struct Columns {
    graph: bool,
    state: bool,
    address: bool,
    acts: bool,
    /// There is a button to open it.
    opens: bool,
    compact: bool,
    now: i64,
    colour: Hsla,
    line: Hsla,
}
