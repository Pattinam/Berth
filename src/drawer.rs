//! One container, open beside the list: its figures, its past as a graph, its logs and settings.

use std::{cell::Cell, collections::VecDeque, rc::Rc};

use gpui_kit::{
    AnyElement, Bounds, ClickEvent, ClipboardItem, Context, Div, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement as _, PathBuilder, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, base::TestSupportExt as _, canvas, component::input::Input,
    div, fill, point, prelude::FluentBuilder as _, px, size,
};

use crate::{
    act::What,
    app::{Berth, Graph, Point, Tab},
    doing::Of,
    motion,
    podman::{self, Details, State},
    theme::{Palette, Words as _, button, icon, key, u},
    words,
};

const GRAPH: f32 = 118.;

/// The past in as many steps as there is room for, each its highest: a short peak is not lost.
/// None where berth did not look.
pub fn steps(past: &VecDeque<Point>, from: i64, to: i64, n: usize, of: impl Fn(&Point) -> f32) -> Vec<Option<f32>> {
    let mut out = vec![None::<f32>; n];
    let long = (to - from).max(1);
    let mut last: Option<(usize, i64)> = None;
    for p in past.iter().filter(|p| p.at >= from && p.at <= to) {
        let i = (((p.at - from) as i128 * n as i128 / long as i128) as usize).min(n - 1);
        let v = of(p);
        // Between two looks close together the line goes on.
        if let Some((j, at)) = last
            && p.at - at < 25_000
        {
            for k in out.iter_mut().take(i).skip(j + 1) {
                *k = Some(v);
            }
        }
        out[i] = Some(out[i].map_or(v, |w| w.max(v)));
        last = Some((i, p.at));
    }
    out
}

impl Berth {
    pub fn drawer(&mut self, wide: f32, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let v = self.drawer_shown.tick(true, motion::POP_IN, motion::POP_OUT, window, cx).unwrap_or(1.);
        let site = self.site();
        let Some((q, row)) = site.at().zip(self.row()) else { return div().into_any_element() };
        let c = site.projects[q].boxes[row].clone();
        let name = site.shorts[q][row].clone();
        let number = self.seen.colours.get(&site.projects[q].name).copied().unwrap_or(0);
        let now = jiff::Timestamp::now().as_second();
        let (state, look) = self.state_words(&c, now);
        let (up, live) = (c.state == State::Running, c.state != State::Stopped);
        let state = if c.up() && !look && !self.site().doing.contains_key(&c.id) {
            format!("running for {state}")
        } else {
            state
        };
        let link = self.link_of(&c);
        let id = c.id.clone();
        let act = |what: What, words: &'static str, cx: &mut Context<Self>| {
            let id = id.clone();
            button(SharedString::from(format!("open-{}", what.name())), Some(what.sign()), None, false, p)
                .aria_label(words)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.want(this.at, what, Of::Box(id.clone()), cx);
                }))
                .test_support()
        };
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
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_color(if look { p.warn } else { p.soft })
                            .child(format!("{}, {state}", words::image(&c.image))),
                    ),
            )
            .when_some(link, |d, a| {
                let open = a.clone();
                d.child(
                    button("open-address", Some("external-link"), (wide > 460.).then(|| a.clone().into()), false, p)
                        .aria_label(format!("Open {a}"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_address(&open, cx)))
                        .test_support(),
                )
            })
            .when(up, |d| {
                d.child(
                    button("open-shell", Some("terminal"), None, false, p)
                        .aria_label("Shell in the container")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.shell(cx)))
                        .test_support(),
                )
            })
            .when(live, |d| d.child(act(What::Restart, "Restart", cx)))
            .child(match c.state {
                State::Paused => act(What::Resume, "Resume", cx),
                State::Stopped => act(What::Start, "Start", cx),
                _ => act(What::Stop, "Stop", cx),
            })
            .child({
                let hover = p.sel;
                div()
                    .id("open-close")
                    .role(Role::Button)
                    .aria_label("Close")
                    .size(u(34.))
                    .middle()
                    .rounded(px(8.))
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_box(cx)))
                    .child(icon("x", 17.).text_color(p.soft))
                    .test_support()
            });

        let used = site.uses.get(&c.id);
        let last = used.and_then(|u| u.past.back()).filter(|_| c.up());
        let figure = |name: &'static str, value: Option<String>| {
            let value = value.unwrap_or_else(|| "–".into());
            let (n, unit) =
                value.rsplit_once(' ').map_or((value.clone(), String::new()), |(a, b)| (a.into(), b.into()));
            div().child(div().text(12.5).text_color(p.faint).child(name)).child(
                div()
                    .flex()
                    .items_end()
                    .gap(u(4.))
                    .child(
                        div()
                            .font_family(crate::theme::CLOSE)
                            .font_weight(FontWeight::BOLD)
                            .text(27.)
                            .line_height(u(31.))
                            .child(n),
                    )
                    .child(div().pb(u(2.)).text_color(p.soft).font_weight(FontWeight::MEDIUM).child(unit)),
            )
        };
        let figures = div()
            .flex_shrink_0()
            .flex()
            .gap(u(if wide > 520. { 34. } else { 20. }))
            .px(u(22.))
            .pb(u(12.))
            .child(figure("Processor", last.map(|l| format!("{:.1} %", l.cpu))))
            .child(figure("Memory", used.filter(|x| c.up() && x.memory > 0).map(|x| words::memory(x.memory))))
            .child(figure("Received", last.map(|l| words::rate(l.came))))
            .child(figure("Sent", last.map(|l| words::rate(l.went))));

        let chip = |id: SharedString, text: SharedString, on: bool| {
            let ink = p.ink;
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
                .text_color(if on { p.ink } else { p.soft })
                .when(on, |d| d.bg(p.sel))
                .when(!on, |d| d.hover(move |s| s.text_color(ink)))
                .child(text)
        };
        let mut picks = div().flex_shrink_0().row().gap(u(2.)).pl(u(12.)).pr(u(16.));
        for (g, name) in [(Graph::Processor, "Processor"), (Graph::Memory, "Memory"), (Graph::Network, "Network")] {
            picks = picks.child(
                chip(format!("graph-{name}").into(), name.into(), self.graph == g)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.graph = g;
                        cx.notify();
                    }))
                    .test_support(),
            );
        }
        picks = picks.child(div().flex_1());
        let times = if wide > 460. { ["5 min", "15 min", "1 hour"] } else { ["5 m", "15 m", "1 h"] };
        for (m, name) in [5, 15, 60].into_iter().zip(times) {
            picks = picks.child(
                chip(format!("range-{m}").into(), name.into(), self.range == m)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.range = m;
                        cx.notify();
                    }))
                    .test_support(),
            );
        }
        let graph = self.graph_of(&c.id, number, p, cx);

        let tab = self.tab_on();
        let mut tabs = vec![(Tab::Logs, "Logs"), (Tab::Settings, "Settings")];
        if site.unit_of(&c).is_some() {
            tabs.push((Tab::Unit, "Unit"));
        }
        let tabs = div()
            .flex_shrink_0()
            .h(u(44.))
            .row()
            .gap(u(4.))
            .pl(u(12.))
            .pr(u(22.))
            .border_t_1()
            .border_color(p.line)
            .children(tabs.into_iter().map(|(t, name)| {
                chip(format!("tab-{name}").into(), name.into(), tab == t)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.tab = t;
                        this.open_scroll.scroll_to_bottom();
                        cx.notify();
                    }))
                    .test_support()
            }))
            .when_some(self.span.filter(|_| tab == Tab::Logs), |d, (a, b)| {
                let time = |ms| self.clock_of(ms);
                d.child(
                    chip("span-end".into(), format!("{} to {}", time(a), time(b)).into(), true)
                        .row()
                        .gap(u(6.))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_span(None, cx)))
                        .child(icon("x", 12.).text_color(p.soft))
                        .test_support(),
                )
            })
            .child(div().flex_1())
            .when(tab != Tab::Logs, |d| {
                d.child(
                    chip(
                        "reveal".into(),
                        match (self.reveal.is_empty(), wide > 460.) {
                            (_, false) => "Secrets",
                            (true, _) => "Show secrets",
                            (false, _) => "Hide secrets",
                        }
                        .into(),
                        false,
                    )
                    .row()
                    .gap(u(7.))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.reveal_all(cx)))
                    .child(key("V", p))
                    .test_support(),
                )
            })
            .when(tab == Tab::Unit, |d| {
                d.child(
                    chip("unit-edit".into(), "Edit".into(), false)
                        .row()
                        .gap(u(7.))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.edit_unit(window, cx)))
                        .child(key("E", p))
                        .test_support(),
                )
            })
            .when(tab != Tab::Unit, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .w(u(if wide > 460. { 170. } else { 132. }))
                        .h(u(30.))
                        .row()
                        .pl(u(8.))
                        .rounded(px(7.))
                        .bg(p.hover())
                        .child(icon("search", 16.).text_color(p.faint))
                        .child(
                            Input::new(if tab == Tab::Logs { &self.log_box } else { &self.detail_box })
                                .appearance(false)
                                .px(u(6.))
                                .cleanable(true),
                        ),
                )
            });
        let body = match tab {
            Tab::Logs => self.log_lines(false, p, cx),
            Tab::Settings => self.settings_of(&c.id, p, cx),
            Tab::Unit => self.unit_of_box(p, cx),
        };
        let panel = div().w(u(wide)).flex_shrink_0().bg(p.panel).rounded(px(12.)).overflow_hidden().col();
        let panel = if self.low(window) {
            let body = div().flex_shrink_0().h(u(180.)).col().child(body);
            let all = div().id("open-all").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.open_scroll);
            panel.child(head).child(all.child(figures).child(picks).child(graph).child(tabs).child(body))
        } else {
            panel.child(head).child(figures).child(picks).child(graph).child(tabs).child(body)
        };
        // It comes from where the row is, and only its words fade: the panel itself is there at once.
        panel.opacity(motion::lead(v)).ml(px(-10. * (1. - v))).mr(px(10. * (1. - v))).into_any_element()
    }

    fn clock_of(&self, ms: i64) -> String {
        let z = jiff::tz::TimeZone::system();
        jiff::Timestamp::from_millisecond(ms).map_or(String::new(), |t| {
            t.to_zoned(z).strftime(if self.range <= 5 { "%H:%M:%S" } else { "%H:%M" }).to_string()
        })
    }

    /// The graph, on which a stretch of time can be drawn.
    fn graph_of(&self, id: &str, number: u8, p: &Palette, cx: &mut Context<Self>) -> Div {
        // It moves on by whole steps, or it would shiver.
        let step = self.range * 60_000 / 150;
        let to = jiff::Timestamp::now().as_millisecond().div_euclid(step) * step + step;
        let from = to - self.range * 60_000;
        let empty = VecDeque::new();
        let past = self.site().uses.get(id).map_or(&empty, |u| &u.past);
        let read = |of: fn(&Point) -> f32| steps(past, from, to, 150, of);
        let (lines, least): (Vec<Vec<Option<f32>>>, f32) = match self.graph {
            Graph::Processor => (vec![read(|p| p.cpu)], 10.),
            Graph::Memory => (vec![read(|p| p.memory as f32)], 32e6),
            Graph::Network => (vec![read(|p| p.came), read(|p| p.went)], 10_240.),
        };
        let peak = lines.iter().flatten().flatten().copied().fold(least, f32::max) * 1.12;
        let say = |v: f32| match self.graph {
            Graph::Processor if v < 9.95 => format!("{v:.1}%"),
            Graph::Processor => format!("{v:.0}%"),
            Graph::Memory => words::memory(v as u64),
            Graph::Network => words::rate(v),
        };
        let none = lines.iter().flatten().all(Option::is_none);
        let highest = self.span.map(|(a, b)| {
            let of = |p: &Point| match self.graph {
                Graph::Processor => p.cpu,
                Graph::Memory => p.memory as f32,
                Graph::Network => p.came.max(p.went),
            };
            let top = past.iter().filter(|p| (a..=b).contains(&p.at)).map(of).fold(0f32, f32::max);
            format!("{} to {}, peak {}", self.clock_of(a), self.clock_of(b), say(top))
        });
        let (colour, second, grid, veil) = (p.trace(number), p.faint, p.hair, p.ink);
        let span = self.span;
        let seen = Rc::new(Cell::new(None::<Bounds<Pixels>>));
        let put = seen.clone();
        let part = move |ms: i64| ((ms - from) as f32 / (to - from) as f32).clamp(0., 1.);
        let drawn = canvas(
            move |b, _, _| put.set(Some(b)),
            move |b, _, window, _| {
                let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                for i in 0..4 {
                    let y = (h - 1.) * i as f32 / 3.;
                    window.paint_quad(fill(
                        Bounds::new(b.origin + point(px(0.), px(y)), size(b.size.width, px(1.))),
                        grid,
                    ));
                }
                for (k, line) in lines.iter().enumerate() {
                    let colour = if k == 0 { colour } else { second };
                    let at = |i: usize, v: f32| {
                        b.origin + point(px(i as f32 * w / (line.len() - 1) as f32), px(h - 1. - v / peak * (h - 3.)))
                    };
                    let mut i = 0;
                    while i < line.len() {
                        let run: Vec<(usize, f32)> = (i..line.len()).map_while(|j| Some((j, line[j]?))).collect();
                        i += run.len() + 1;
                        let [first, .., last] = run.as_slice() else { continue };
                        let mut stroke = PathBuilder::stroke(px(1.6));
                        let mut under = PathBuilder::fill();
                        stroke.move_to(at(first.0, first.1));
                        under.move_to(point(at(first.0, 0.).x, b.bottom()));
                        under.line_to(at(first.0, first.1));
                        for (j, v) in &run[1..] {
                            stroke.line_to(at(*j, *v));
                            under.line_to(at(*j, *v));
                        }
                        under.line_to(point(at(last.0, 0.).x, b.bottom()));
                        under.close();
                        if k == 0
                            && let Ok(under) = under.build()
                        {
                            window.paint_path(under, colour.opacity(0.17));
                        }
                        if let Ok(stroke) = stroke.build() {
                            window.paint_path(stroke, colour);
                        }
                    }
                }
                if let Some((a, z)) = span {
                    let (x, end) = (part(a) * w, part(z) * w);
                    let tall =
                        |x: f32, wide: f32| Bounds::new(b.origin + point(px(x), px(0.)), size(px(wide), b.size.height));
                    window.paint_quad(fill(tall(x, end - x), veil.opacity(0.10)));
                    window.paint_quad(fill(tall(x, 1.), veil));
                    window.paint_quad(fill(tall((end - 1.).max(0.), 1.), veil));
                }
            },
        )
        .size_full();
        let when = move |x: Pixels, seen: &Cell<Option<Bounds<Pixels>>>| {
            let b = seen.get()?;
            let part = (f32::from(x - b.left()) / f32::from(b.size.width).max(1.)).clamp(0., 1.);
            Some(from + (part * (to - from) as f32) as i64)
        };
        let (down, moved, up) = (seen.clone(), seen.clone(), seen);
        let area = div()
            .id("graph")
            .relative()
            .h(u(GRAPH))
            .cursor_crosshair()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, _| {
                    this.drawn_from = when(e.position.x, &down);
                }),
            )
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    this.drawn_from = None;
                } else if let Some((a, b)) = this.drawn_from.zip(when(e.position.x, &moved)) {
                    // Only drawn: the logs are read when the button is let go.
                    this.span = Some((a.min(b), a.max(b)));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseUpEvent, _, cx| {
                    let Some((a, b)) = this.drawn_from.take().zip(when(e.position.x, &up)) else { return };
                    // A mere press takes the stretch away.
                    let long = (b - a).abs() > (to - from) / 100;
                    this.set_span(long.then_some((a.min(b), a.max(b))), cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if this.drawn_from.take().is_some() {
                        this.set_span(this.span, cx);
                    }
                }),
            )
            .child(drawn)
            .child(div().absolute().top(u(2.)).right(u(2.)).text(11.5).text_color(p.faint).child(say(peak / 1.12)))
            .when(none, |d| {
                d.child(
                    div()
                        .cover()
                        .middle()
                        .text_color(p.faint)
                        .child("The graph begins when berth looks at a running container"),
                )
            })
            .when_some(highest, |d, words| {
                d.child(
                    div().absolute().top(u(-6.)).left_0().right_0().flex().justify_center().child(
                        div()
                            .px(u(12.))
                            .py(u(3.))
                            .rounded(px(7.))
                            .bg(p.btn)
                            .text_color(p.btnt)
                            .text(12.5)
                            .font_weight(FontWeight::MEDIUM)
                            .child(words),
                    ),
                )
            });
        let times =
            div().row().justify_between().mt(u(4.)).text(12.).text_color(p.faint).children((0..4).map(|i| {
                div().child(if i == 3 { "now".to_owned() } else { self.clock_of(from + (to - from) * i / 3) })
            }));
        div().flex_shrink_0().px(u(22.)).pt(u(10.)).pb(u(12.)).child(area).child(times)
    }

    fn settings_of(&self, id: &str, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(d) = self.site().details.get(id) else {
            let words = if crate::quadlet::unit_in(id).is_some() {
                "It has no container while it does not run. Its unit says how one is made"
            } else {
                "Reading its settings"
            };
            return div().flex_1().px(u(22.)).text_color(p.faint).child(words).into_any_element();
        };
        let typed = self.detail_box.read(cx).value().trim().to_lowercase();
        let secret = |title: &str, name: &String, value: &str| {
            title == "Environment" && podman::secret(name, value) && !self.reveal.contains(name)
        };
        let mut parts = parts(d);
        for (title, rows) in &mut parts {
            // A value that is hidden is not searched: that would tell what is in it.
            rows.retain(|(name, value)| {
                let within = |t: &str| t.to_lowercase().contains(&typed);
                within(name) || within(title) || !secret(title, name, value) && within(value)
            });
        }
        parts.retain(|(_, rows)| !rows.is_empty());
        if parts.is_empty() {
            return div().flex_1().px(u(22.)).text_color(p.faint).child("Nothing has that").into_any_element();
        }
        let mut all: Vec<AnyElement> = Vec::new();
        for (title, rows) in parts {
            all.push(
                div()
                    .mt(u(if all.is_empty() { 2. } else { 16. }))
                    .mb(u(4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title)
                    .into_any_element(),
            );
            for (k, (name, value)) in rows.into_iter().enumerate() {
                let hidden = secret(title, &name, &value);
                let (hover, copy) = (p.hover(), value.clone());
                all.push(
                    div()
                        .id(SharedString::from(format!("set-{title}-{k}")))
                        .flex()
                        .gap(u(12.))
                        .px(u(8.))
                        .mx(u(-8.))
                        .py(u(4.))
                        .rounded(px(6.))
                        .hover(move |s| s.bg(hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                            this.say("Copied".into(), String::new(), false, None, cx);
                        }))
                        .child(div().w(u(190.)).flex_shrink_0().text_color(p.soft).child(name.clone()))
                        .child(div().rest().font_family(crate::theme::MONO).text(12.).child(if hidden {
                            "••••••••".to_owned()
                        } else {
                            value
                        }))
                        .when(hidden, |d| {
                            let hover = p.sel;
                            d.child(
                                div()
                                    .id(SharedString::from(format!("see-{name}")))
                                    .role(Role::Button)
                                    .aria_label(format!("Show {name}"))
                                    .flex_shrink_0()
                                    .px(u(4.))
                                    .rounded(px(5.))
                                    .hover(move |s| s.bg(hover))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.reveal.insert(name.clone());
                                        cx.notify();
                                    }))
                                    .child(icon("eye", 16.).text_color(p.soft)),
                            )
                        })
                        .into_any_element(),
                );
            }
        }
        div()
            .id("settings-of")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.drawer_scroll)
            .px(u(22.))
            .pb(u(18.))
            .children(all)
            .into_any_element()
    }

    /// What the project keeps and where it talks, under its short list.
    pub fn belongings(&self, p: &Palette) -> Option<Div> {
        let site = self.site();
        let all: Vec<&Details> = site.current()?.boxes.iter().filter_map(|c| site.details.get(&c.id)).collect();
        let mut volumes: Vec<&String> = all.iter().flat_map(|d| &d.mounts).filter_map(|m| m.volume.as_ref()).collect();
        volumes.sort();
        volumes.dedup();
        let mut nets: Vec<(&String, usize)> = Vec::new();
        for (n, _) in all.iter().flat_map(|d| &d.networks) {
            match nets.iter_mut().find(|(m, _)| *m == n) {
                Some((_, k)) => *k += 1,
                None => nets.push((n, 1)),
            }
        }
        let sizes = match &site.stores {
            Some(Ok(s)) => s.disk.as_ref().map(|d| &d.volumes),
            _ => None,
        };
        let title = |t: &'static str| div().mt(u(14.)).mb(u(2.)).font_weight(FontWeight::SEMIBOLD).child(t);
        let row = |a: String, b: String| {
            div()
                .row()
                .gap(u(10.))
                .py(u(4.))
                .child(div().rest().truncate().text_color(p.soft).child(a))
                .child(div().flex_shrink_0().text_color(p.faint).child(b))
        };
        (!volumes.is_empty() || !nets.is_empty()).then(|| {
            div()
                .px(u(22.))
                .pb(u(14.))
                .border_t_1()
                .border_color(p.line)
                .when(!volumes.is_empty(), |d| {
                    d.child(title("Volumes")).children(volumes.into_iter().map(|v| {
                        let size = sizes.and_then(|s| s.get(v)).map_or(String::new(), |b| words::memory(*b));
                        row(words::short_id(v).to_owned(), size)
                    }))
                })
                .when(!nets.is_empty(), |d| {
                    d.child(title("Networks"))
                        .children(nets.into_iter().map(|(n, k)| row(n.clone(), crate::projects::containers(k))))
                })
        })
    }
}

type Part = (&'static str, Vec<(String, String)>);

fn parts(d: &Details) -> Vec<Part> {
    let mut first = vec![("Image".to_owned(), d.image.clone()), ("Command".into(), d.command.join(" "))];
    for (name, value) in [("Folder", &d.folder), ("User", &d.user)] {
        if !value.is_empty() {
            first.push((name.into(), value.clone()));
        }
    }
    first.push((
        "Starts again".into(),
        match d.restart.as_str() {
            "" | "no" => "never by itself",
            "always" => "always",
            "unless-stopped" => "unless it was stopped",
            "on-failure" => "after an error",
            other => other,
        }
        .into(),
    ));
    let mounts = d.mounts.iter().map(|m| {
        let from = m.volume.as_deref().map_or(m.from.as_str(), words::short_id);
        (m.to.clone(), format!("{from}{}", if m.writes { "" } else { ", read only" }))
    });
    let nets = d.networks.iter().map(|(n, a)| (n.clone(), if a.is_empty() { "–".into() } else { a.clone() }));
    let all: [Part; 4] = [
        ("Container", first),
        ("Folders and volumes", mounts.collect()),
        ("Networks", nets.collect()),
        ("Environment", d.env.clone()),
    ];
    all.into_iter().filter(|(_, r)| !r.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn past(all: &[(i64, f32)]) -> VecDeque<Point> {
        all.iter().map(|(at, cpu)| Point { at: *at, cpu: *cpu, memory: 0, came: 0., went: 0. }).collect()
    }

    #[test]
    fn a_short_peak_is_not_lost_and_a_gap_stays_one() {
        let p = past(&[(0, 1.), (1000, 9.), (2000, 1.), (60_000, 3.), (99_999, 4.)]);
        let got = steps(&p, 0, 100_000, 10, |p| p.cpu);
        assert_eq!(got[0], Some(9.), "the highest of its step");
        assert_eq!(got[1..6], [None; 5], "berth was not looking");
        assert_eq!((got[6], got[9]), (Some(3.), Some(4.)));
        // Looks closer than a step's length leave no holes between them.
        let p = past(&[(0, 1.), (15_000, 2.), (30_000, 3.)]);
        assert_eq!(
            steps(&p, 0, 40_000, 8, |p| p.cpu)[..7],
            [Some(1.), Some(2.), Some(2.), Some(2.), Some(3.), Some(3.), Some(3.)]
        );
        assert!(steps(&VecDeque::new(), 0, 10, 4, |p| p.cpu).iter().all(Option::is_none));
    }
}
