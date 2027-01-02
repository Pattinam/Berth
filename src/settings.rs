//! Settings: the sections on the left, their cards on the right.
//!
//! The frame, the theme cards and the segmented choices are after BoltTorrent 2.4.1
//! (`views/settings`), Copyright 2026 Piwqust, Apache-2.0.

use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, accesskit::Toggled,
    base::TestSupportExt as _, component::input::Input, div, prelude::FluentBuilder as _, px,
};

use crate::{
    app::{Berth, KEYS, Link, Point},
    bar::segment,
    chrome,
    drawer::steps,
    hint::Hint as _,
    motion::{self, Spot},
    own,
    prefs::{self, Mode, Motion, Prefs, Rows, Tray},
    project::line_of,
    theme::{self, Palette, Preset, Words as _, icon, key, u},
    words,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Appearance,
    Reading,
    Usage,
    Computers,
    Keys,
    About,
}

impl Section {
    pub const ALL: [Section; 6] =
        [Section::Appearance, Section::Reading, Section::Usage, Section::Computers, Section::Keys, Section::About];

    pub fn name(self) -> &'static str {
        match self {
            Section::Appearance => "Appearance",
            Section::Reading => "Figures and logs",
            Section::Usage => "Usage",
            Section::Computers => "Computers",
            Section::Keys => "Keys",
            Section::About => "About",
        }
    }

    pub fn sign(self) -> &'static str {
        match self {
            Section::Appearance => "palette",
            Section::Reading => "layers",
            Section::Usage => "pulse",
            Section::Computers => "tower",
            Section::Keys => "keyboard",
            Section::About => "info",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Section::Appearance => "Themes, text size, rows and movement",
            Section::Reading => "How often Berth looks, and how much it shows",
            Section::Usage => "What Berth itself needs, and how quickly it answers",
            Section::Computers => "Where your containers run",
            Section::Keys => "Everything can be done from the keyboard",
            Section::About => "Version, license and thanks",
        }
    }
}

fn card(p: &Palette) -> Div {
    div().col().rounded(px(12.)).border_1().border_color(p.line).bg(p.panel)
}

/// The tests have the demo's computers on every system.
const NO_OTHERS: bool = cfg!(all(windows, not(test)));

/// One row of a card, and the words by which it is found.
struct Row {
    words: String,
    is: AnyElement,
}

impl Row {
    fn new(words: impl Into<String>, is: impl IntoElement) -> Row {
        Row { words: words.into().to_lowercase(), is: is.into_any_element() }
    }

    /// Every word that was typed is in it, in any order.
    fn has(&self, typed: &str) -> bool {
        typed.split_whitespace().all(|w| self.words.contains(w))
    }
}

/// Rows that stand in one card under a heading.
struct Part {
    title: &'static str,
    rows: Vec<Row>,
    /// Said under the card.
    under: &'static str,
}

fn part(title: &'static str, rows: Vec<Row>) -> Part {
    Part { title, rows, under: "" }
}

/// A setting: its name, what it does, and its control. `also`: other words for it, and its choices.
fn line(name: &'static str, about: impl Into<SharedString>, also: &str, control: impl IntoElement, p: &Palette) -> Row {
    let about = about.into();
    let is = div()
        .row()
        .gap(u(18.))
        .px(u(18.))
        .py(u(13.))
        .child(
            div()
                .rest()
                .child(div().font_weight(FontWeight::MEDIUM).child(name))
                .when(!about.is_empty(), |d| d.child(div().text(12.5).text_color(p.faint).child(about.clone()))),
        )
        .child(control);
    Row::new(format!("{name} {about} {also}"), is)
}

/// A switch, 38 by 22.
fn switch(id: &'static str, on: bool, p: &Palette, window: &mut Window, cx: &mut App) -> gpui_kit::Stateful<Div> {
    let t = motion::fade(window, cx, SharedString::from(format!("{id}-t")), on, motion::TOGGLE);
    div()
        .id(id)
        .role(Role::Switch)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .flex_shrink_0()
        .w(u(38.))
        .h(u(22.))
        .p(u(3.))
        .rounded_full()
        .bg(theme::mix(p.btn, p.ghost, t))
        .child(div().ml(u(16. * t)).size(u(16.)).rounded_full().bg(theme::mix(p.btnt, p.panel, t)))
}

impl Berth {
    /// Several choices side by side, one of them on.
    #[allow(clippy::too_many_arguments)]
    fn choice<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        now: T,
        all: &[(T, &'static str)],
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
        set: fn(&mut Prefs, T),
    ) -> Div {
        let spot = Spot::default();
        let ground = motion::glider(id, &spot, p.btn, px(7.), window, cx);
        div().relative().flex_shrink_0().flex().gap(u(2.)).p(u(3.)).rounded(px(9.)).bg(p.sel).child(ground).children(
            all.iter()
                .enumerate()
                .map(|(i, (v, name))| {
                    let v = *v;
                    segment(format!("{id}-{i}").into(), None, *name, v == now, &spot, p.btnt, p, window, cx)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change(cx, |q| set(q, v))))
                        .test_support()
                        .into_any_element()
                })
                .collect::<Vec<_>>(),
        )
    }

    /// A theme as a small picture of the window.
    fn theme_card(&self, t: &'static Preset, on: bool, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let q = Palette::of(t);
        let bar = |w: f32, c| div().h(u(5.)).w(u(w)).rounded_full().bg(c);
        let boxes = |n: u8, k: usize| {
            div()
                .flex()
                .gap(px(1.5))
                .children((0..k).map(move |_| div().w(u(9.)).h(u(6.)).rounded(px(1.)).bg(q.project(n))))
        };
        let hover = p.ghost;
        div()
            .id(SharedString::from(format!("theme-{}", t.key)))
            .role(Role::Button)
            .aria_label(format!("{} theme", t.name))
            .aria_selected(on)
            .w(u(108.))
            .col()
            .rounded(px(10.))
            .border_1()
            .border_color(if on { p.ink } else { p.line })
            .when(!on, |d| d.hover(move |s| s.border_color(hover)))
            .overflow_hidden()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.change(cx, |p| if t.dark { p.dark = t.key.into() } else { p.light = t.key.into() });
            }))
            .child(
                div()
                    .h(u(66.))
                    .rounded_tl(px(9.))
                    .rounded_tr(px(9.))
                    .bg(q.ground)
                    .col()
                    .gap(u(5.))
                    .p(u(10.))
                    .child(div().row().gap(u(5.)).child(boxes(0, 3)).child(boxes(1, 2)).child(boxes(2, 2)))
                    .child(
                        div()
                            .flex_1()
                            .rounded(px(5.))
                            .bg(q.panel)
                            .border_1()
                            .border_color(q.line)
                            .px(u(7.))
                            .row()
                            .gap(u(5.))
                            .child(bar(26., q.ink))
                            .child(bar(14., q.faint))
                            .child(div().flex_1())
                            .child(bar(16., q.btn)),
                    ),
            )
            .child(
                div()
                    .h(u(32.))
                    .row()
                    .px(u(10.))
                    .child(div().rest().font_weight(FontWeight::MEDIUM).child(t.name))
                    .when(on, |d| {
                        d.child(
                            div()
                                .size(u(17.))
                                .rounded_full()
                                .middle()
                                .bg(p.btn)
                                .child(icon("check", 13.).text_color(p.btnt)),
                        )
                    }),
            )
            .test_support()
            .into_any_element()
    }

    fn themes(&self, dark: bool, p: &Palette, cx: &mut Context<Self>) -> Row {
        let now = theme::chosen(&self.prefs, dark).key;
        let when = if dark { "When dark" } else { "When light" };
        let is = div()
            .px(u(18.))
            .py(u(14.))
            .child(
                div().row().gap(u(8.)).mb(u(9.)).text_color(p.soft).font_weight(FontWeight::MEDIUM).child(when).when(
                    dark == p.dark,
                    |d| {
                        d.child(
                            div().px(u(7.)).rounded_full().bg(p.sel).text(11.5).text_color(p.ink).child("on screen"),
                        )
                    },
                ),
            )
            .child(
                div().flex().flex_wrap().gap(u(10.)).children(
                    theme::presets(dark).map(|t| self.theme_card(t, t.key == now, p, cx)).collect::<Vec<_>>(),
                ),
            );
        let names: Vec<&str> = theme::presets(dark).map(|t| t.name).collect();
        Row::new(format!("{when} theme colors colours {}", names.join(" ")), is)
    }

    fn appearance(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Vec<Part> {
        let q = &self.prefs;
        let (mode, text, rows, moves) = (q.mode, q.text, q.rows, q.motion);
        let tray = q.tray;
        let modes = [(Mode::System, "Match the system"), (Mode::Dark, "Dark"), (Mode::Light, "Light")];
        let mode = self.choice("mode", mode, &modes, p, window, cx, |p, v| p.mode = v);
        let text = self.choice("text", text, &crate::app::TEXTS, p, window, cx, |p, v| p.text = v);
        let kinds = [(Rows::Auto, "By their number"), (Rows::Roomy, "Roomy"), (Rows::Compact, "Compact")];
        let rows = self.choice("rows", rows, &kinds, p, window, cx, |p, v| p.rows = v);
        // On a Mac the Dock takes the place of the tray, and keeps what is minimized anyway.
        let mac = cfg!(target_os = "macos");
        let tray = if mac && tray == Tray::Both { Tray::Closed } else { tray };
        let kinds = [(Tray::Never, "Never"), (Tray::Closed, "Closed"), (Tray::Both, "Closed or minimized")];
        let kinds = if mac { &kinds[..2] } else { &kinds[..] };
        let kept = self.choice("tray", tray, kinds, p, window, cx, |p, v| p.tray = v);
        let nobody = tray != Tray::Never && crate::home::panel(cx) == Some(false);
        let moves = switch("motion", moves == Motion::Full, p, window, cx)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.change(cx, |p| p.motion = if p.motion == Motion::Full { Motion::Off } else { Motion::Full });
            }))
            .test_support();
        vec![
            part(
                "Theme",
                vec![
                    line("Light or dark", "", "theme mode colors colours match the system", mode, p),
                    self.themes(true, p, cx),
                    self.themes(false, p, cx),
                ],
            ),
            part(
                "Window",
                vec![
                    line(
                        "Text size",
                        theme::keys("Everything grows with it. Ctrl + and Ctrl -"),
                        "zoom font scale larger smaller",
                        text,
                        p,
                    ),
                    line("Rows", "By their number: compact from eight containers on", "roomy density height", rows, p),
                    line(
                        if mac { "Stay in the Dock when" } else { "Stay in the tray when" },
                        if nobody {
                            "Nothing on this desktop shows a tray now, so closing ends Berth".into()
                        } else {
                            theme::keys("The links stay up, and Berth is back at once. Ctrl Q ends it")
                        },
                        "tray dock icon background minimize minimise close quit hide window",
                        kept,
                        p,
                    ),
                    line(
                        "Movement",
                        "Boxes come down, choices fade. Never longer than 0.2 seconds",
                        "animation motion",
                        moves,
                        p,
                    ),
                ],
            ),
        ]
    }

    fn reading(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Vec<Part> {
        let q = &self.prefs;
        let (every, unit, lines, empty) = (q.every, q.unit, q.lines, q.empty);
        let all = [(1, "1 s"), (2, "2 s"), (5, "5 s"), (10, "10 s")];
        let every = self.choice("every", every, &all, p, window, cx, |p, v| p.every = v);
        let all = [(0, "To fit"), (32, "32 MB"), (64, "64 MB"), (128, "128 MB"), (256, "256 MB")];
        let unit = self.choice("unit", unit, &all, p, window, cx, |p, v| p.unit = v);
        let all = [(100, "100"), (200, "200"), (500, "500"), (1000, "1000")];
        let lines = self.choice("lines", lines, &all, p, window, cx, |p, v| p.lines = v);
        let empty = switch("empty", empty, p, window, cx)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.change(cx, |p| p.empty = !p.empty)))
            .test_support();
        let mut names: Vec<(&'static str, &'static str)> = vec![("", "The first found")];
        names.extend(self.terminals.iter().copied().take(5));
        let now = names.iter().map(|n| n.0).find(|n| *n == self.prefs.terminal).unwrap_or("");
        let found = !self.terminals.is_empty();
        let terminal = self.choice("terminal", now, &names, p, window, cx, |p, v| p.terminal = v.into());
        let where_to = if found { "A terminal on this computer" } else { "No terminal was found on this computer" };
        let terminal = if found { terminal } else { div() };
        vec![
            part(
                "Figures",
                vec![
                    line(
                        "Look every",
                        "Only at the computer on screen",
                        "seconds refresh interval processor memory",
                        every,
                        p,
                    ),
                    line(
                        "One box on the deck is",
                        "To fit: 32 MB, or more when there is much to show",
                        "unit size memory",
                        unit,
                        p,
                    ),
                ],
            ),
            part(
                "Lists",
                vec![
                    line("Earlier lines of each log", "New ones always come by themselves", "logs history", lines, p),
                    line(
                        "Projects with nothing in them",
                        "Pods that were made and never filled",
                        "empty nothing created yet",
                        empty,
                        p,
                    ),
                ],
            ),
            part("Outside Berth", vec![line("Shells open in", where_to, "terminal console", terminal, p)]),
        ]
    }

    /// What Berth itself uses.
    fn usage(&mut self, p: &Palette, window: &mut Window) -> Vec<Part> {
        self.own.measure(window);
        let own = &self.own;
        let now = jiff::Timestamp::now().as_millisecond();
        // The lines fill their place from the first minute on.
        let known = own.past.front().map_or(0, |p| now - p.at).clamp(60_000, own::PAST);
        let dash = || "–".to_owned();
        let up = own::BEGUN.get().map(|b| b.elapsed()).unwrap_or_default();
        let (look, share, answers) = (own.look.as_ref(), own.share, own.answers);
        let card = look.and_then(|l| l.card.as_ref());
        let average = look.filter(|_| up.as_secs() > 0).map(|l| l.cpu.as_secs_f32() / up.as_secs_f32() * 100.);

        let tile = |i: usize, name: &'static str, value: String, under: String, least: f32, of: fn(&Point) -> f32| {
            // The past as far as it is known without a gap.
            let past = steps(&own.past, now - known, now, 150, of);
            let mut run: Vec<f32> = past.into_iter().rev().skip_while(Option::is_none).map_while(|v| v).collect();
            run.reverse();
            let (n, unit) =
                value.rsplit_once(' ').map_or((value.clone(), String::new()), |(a, b)| (a.into(), b.into()));
            div()
                .flex_1()
                .min_w_0()
                .px(u(18.))
                .pt(u(13.))
                .when(i > 0, |d| d.border_l_1().border_color(p.hair))
                .child(div().text(12.5).text_color(p.faint).truncate().child(name))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(u(4.))
                        .child(
                            div()
                                .font_family(theme::CLOSE)
                                .font_weight(FontWeight::BOLD)
                                .text(27.)
                                .line_height(u(33.))
                                .child(n),
                        )
                        .child(div().pb(u(3.)).text_color(p.soft).font_weight(FontWeight::MEDIUM).child(unit)),
                )
                .child(div().h(u(32.)).text(12.).line_height(u(16.)).text_color(p.soft).child(under))
                .child(line_of(run, 150, least, p.trace(i as u8)).w_full().h(u(34.)).mt(u(8.)))
        };
        let tiles = div()
            .flex()
            .pb(u(14.))
            .child(tile(
                0,
                "Processor",
                share.map_or_else(dash, |s| format!("{:.1} %", s.cpu)),
                average.map_or_else(String::new, |a| format!("of one processor, {a:.1}% on average")),
                5.,
                |p| p.cpu,
            ))
            .child(tile(
                1,
                "Memory",
                look.map_or_else(dash, |l| words::memory(l.memory)),
                look.map_or_else(String::new, |l| format!("{} at most", words::memory(l.most))),
                200.,
                |p| p.memory as f32 / 1048576.,
            ))
            .child(tile(
                2,
                "Graphics card",
                share.and_then(|s| s.card).map_or_else(dash, |c| format!("{c:.1} %")),
                match (card, &own.card) {
                    (Some(c), _) => format!("and {} of memory", words::memory(c.memory)),
                    (None, Some((_, _, true))) => "The processor draws".into(),
                    _ => "Its driver does not tell".into(),
                },
                5.,
                |p| p.came,
            ))
            .child(tile(
                3,
                "From key to picture",
                answers.map_or_else(dash, |a| words::quick(a.last)),
                answers.map_or_else(String::new, |a| format!("99 of 100 within {}", words::quick(a.most))),
                20.,
                |p| p.went,
            ));

        let say = |text: String| {
            div().flex_shrink_0().max_w(u(330.)).text_right().font_weight(FontWeight::MEDIUM).child(text)
        };
        let or = |t: Option<String>| t.unwrap_or_else(|| "not known here".into());
        let mut quick = vec![
            line(
                "Slowest answer to a key or a click",
                "From the key until its picture goes to the screen",
                "latency response input delay ms",
                say(or(answers.map(|a| words::quick(a.slowest)))),
                p,
            ),
            line(
                "Drawing one picture",
                "Half of them take less. None is drawn when nothing changes",
                "latency frame fps render",
                say(or(answers.map(|a| format!("{}, {} so far", words::quick(a.draw), a.drawn)))),
                p,
            ),
            line(
                "First picture",
                "After the start of the program",
                "startup launch time",
                say(or(own::FIRST.get().map(|t| words::quick(*t)))),
                p,
            ),
        ];
        for s in &self.sites {
            let took = match (own.pings.get(&s.key), &s.link) {
                (_, Link::Off | Link::Lost(_)) => "not connected".into(),
                (Some(Some(t)), _) => words::quick(*t),
                (Some(None), _) => "no answer".into(),
                (None, _) => "–".into(),
            };
            let name = s.name();
            let is = div()
                .row()
                .gap(u(20.))
                .px(u(18.))
                .py(u(13.))
                .child(
                    div().rest().child(div().font_weight(FontWeight::MEDIUM).child(format!("Podman on {name}"))).child(
                        div().text(12.5).text_color(p.faint).child(if s.here() {
                            "How long it takes for a short answer"
                        } else {
                            "The same, through SSH"
                        }),
                    ),
                )
                .child(say(took));
            quick.push(Row::new(format!("podman {name} latency ping answer ssh network"), is));
        }

        let memory = look.filter(|l| l.shared > 0).map(|l| {
            let own = l.memory.saturating_sub(l.shared);
            format!("{} its own, {} shared", words::memory(own), words::memory(l.shared))
        });
        let device = match &own.card {
            Some((name, _, false)) => name.clone(),
            Some((_, _, true)) => "none, the processor draws".into(),
            None => "not known here".into(),
        };
        let ssh = look.map(|l| match l.ssh {
            0 => "none".into(),
            n => {
                let cpu = share.map_or(0., |s| s.ssh);
                format!("{n} running, {}, {cpu:.1}%", words::memory(l.ssh_memory))
            }
        });
        let deep = vec![
            line(
                "Memory",
                "Shared: libraries that other programs use as well",
                "ram rss resident private",
                say(or(memory)),
                p,
            ),
            line(
                "Processor time",
                "All that Berth has used since it was started",
                "cpu uptime",
                say(or(look.map(|l| format!("{} in {}", words::spent(l.cpu), words::long(up.as_secs() as i64))))),
                p,
            ),
            line("Graphics card", "It draws the window", "gpu driver vulkan", say(device), p),
            line(
                "SSH programs",
                "Berth starts them for the other computers. They are not in the figures above",
                "tunnel children",
                say(or(ssh)),
                p,
            ),
            line(
                "Threads and open files",
                "",
                "handles descriptors",
                say(or(look.map(|l| format!("{} and {}", l.threads, l.files)))),
                p,
            ),
        ];
        let all = "usage performance stats cpu processor ram memory gpu graphics card latency key picture";
        vec![
            part("Now", vec![Row::new(all, tiles)]),
            part("How quickly it answers", quick),
            Part {
                title: "In detail",
                rows: deep,
                under: "While this page is open Berth reads and draws it anew every second, and that is in the \
                        figures too. The lines show the last five minutes at most.",
            },
        ]
    }

    fn computers(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Vec<Part> {
        let say = |l: &Link| match l {
            Link::Up => ("Connected".to_owned(), p.ok),
            Link::Waiting => ("Connecting".into(), p.soft),
            Link::Off => ("Connects when you choose it".into(), p.faint),
            Link::Lost(why) => (why.clone(), p.warn),
        };
        let row = |sign: &'static str, name: SharedString, l: &Link| {
            let (words, colour) = say(l);
            div().row().gap(u(14.)).px(u(18.)).py(u(12.)).child(icon(sign, 20.).text_color(p.soft)).child(
                div()
                    .rest()
                    .child(div().font_weight(FontWeight::MEDIUM).child(name))
                    .child(div().text(12.5).text_color(colour).child(words)),
            )
        };
        let words = |name: &str| format!("computers machine {name} connect at the start remove");
        let mine = self.sites[0].name();
        let mut list = vec![Row::new(words(&mine), row("laptop", mine, &self.sites[0].link))];
        for (i, c) in self.prefs.computers.clone().into_iter().enumerate() {
            let link = self.sites.iter().find(|s| s.key == c.ssh).map_or(Link::Off, |s| s.link.clone());
            let id: &'static str = [
                "connect-0",
                "connect-1",
                "connect-2",
                "connect-3",
                "connect-4",
                "connect-5",
                "connect-6",
                "connect-7",
            ][i % 8];
            let (hover, ink) = (p.sel, p.ink);
            list.push(Row::new(
                words(&c.ssh),
                row("tower", c.ssh.clone().into(), &link)
                    .child(div().text(12.5).text_color(p.soft).child("Connect at the start"))
                    .child(switch(id, c.connect, p, window, cx).on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.change(cx, |p| p.computers[i].connect = !p.computers[i].connect);
                        },
                    )))
                    .child(
                        div()
                            .id(SharedString::from(format!("forget-{i}")))
                            .px(u(10.))
                            .h(u(28.))
                            .middle()
                            .rounded(px(7.))
                            .text_color(p.soft)
                            .hover(move |s| s.bg(hover).text_color(ink))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.change(cx, |p| {
                                    p.computers.remove(i);
                                });
                            }))
                            .child("Remove from the list")
                            .test_support(),
                    ),
            ));
        }
        let typed = self.add_box.read(cx).value().trim().trim_start_matches("ssh ").to_owned();
        let good = prefs::valid_host(&typed);
        // Where there is no way to another one, none is offered.
        if !NO_OTHERS {
            list.push(Row::new(
                "computers add a computer ssh host machine",
                div()
                    .row()
                    .gap(u(10.))
                    .px(u(18.))
                    .py(u(12.))
                    .child(
                        div()
                            .rest()
                            .h(u(34.))
                            .row()
                            .px(u(4.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(p.line)
                            .bg(p.raise)
                            .child(Input::new(&self.add_box).appearance(false)),
                    )
                    .child(
                        div()
                            .id("add-computer")
                            .h(u(34.))
                            .px(u(16.))
                            .middle()
                            .rounded(px(8.))
                            .font_weight(FontWeight::MEDIUM)
                            .bg(if good { p.btn } else { p.sel })
                            .text_color(if good { p.btnt } else { p.faint })
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.add_computer(window, cx)))
                            .child("Add"),
                    ),
            ));
        }
        vec![Part {
            title: "Your computers",
            rows: list,
            under: if NO_OTHERS {
                "Berth on Windows shows the Podman of this computer. It can not reach others yet: the SSH that Windows \
                 comes with does not bring their sockets here"
            } else {
                "Berth reaches another computer through SSH with the key you already have, and opens no port on it. \
                    It needs Podman's socket there: systemctl --user enable --now podman.socket"
            },
        }]
    }

    fn all_keys(&self, p: &Palette) -> Vec<Part> {
        let row = |(what, keys): &(&'static str, &'static [&'static str])| {
            line(
                what,
                "",
                &format!("keys {}", keys.join(" ")),
                div().flex().gap(u(5.)).children(keys.iter().map(|k| key(*k, p))),
                p,
            )
        };
        vec![part("", KEYS.iter().map(row).collect())]
    }

    fn about(&self, p: &Palette) -> Vec<Part> {
        let say = |name: &'static str, text: String| {
            let is = div()
                .col()
                .gap(u(2.))
                .px(u(18.))
                .py(u(13.))
                .child(div().font_weight(FontWeight::MEDIUM).child(name))
                .child(div().text_color(p.soft).child(text.clone()));
            Row::new(format!("{name} {text}"), is)
        };
        vec![part("", vec![
            say("Berth", format!("Version {}, in Rust.", env!("CARGO_PKG_VERSION"))),
            say("License", "Copyright 2026-2027 Arun Chandrasekaran. Apache License, version 2.0. It comes without any warranty.".into()),
            say("Thanks", "To BoltTorrent by Piwqust (Apache), for its movement, themes and settings; to GPUI by Zed Industries and GPUI Kit by Longbridge (Apache); to the with icons set (MIT); and to Archivo and Commit Mono (Open Font License).".into()),
        ])]
    }

    fn parts(&mut self, of: Section, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Vec<Part> {
        match of {
            Section::Appearance => self.appearance(p, window, cx),
            Section::Reading => self.reading(p, window, cx),
            Section::Usage => self.usage(p, window),
            Section::Computers => self.computers(p, window, cx),
            Section::Keys => self.all_keys(p),
            Section::About => self.about(p),
        }
    }

    /// The cards of a section; or, if something was typed, those rows of all sections that have
    /// it, and how many. They work there as they do in their own place.
    fn cards(
        &mut self,
        at: Section,
        typed: &str,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, usize) {
        let mut out = Vec::new();
        let mut n = 0;
        for section in Section::ALL.into_iter().filter(|s| !typed.is_empty() || *s == at) {
            for part in self.parts(section, p, window, cx) {
                let rows: Vec<Row> = part.rows.into_iter().filter(|r| r.has(typed)).collect();
                if rows.is_empty() {
                    continue;
                }
                n += rows.len();
                let title = match (part.title, typed.is_empty()) {
                    ("", true) => None,
                    ("", false) => Some((section.name(), "")),
                    (t, true) => Some((t, "")),
                    (t, false) => Some((t, section.name())),
                };
                out.push(match title {
                    None => div().h(u(22.)).into_any_element(),
                    Some((title, of)) => div()
                        .row()
                        .gap(u(8.))
                        .mt(u(22.))
                        .mb(u(9.))
                        .child(div().text(15.).font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(div().text_color(p.faint).child(of))
                        .into_any_element(),
                });
                out.push(
                    card(p)
                        .children(
                            rows.into_iter()
                                .enumerate()
                                .map(|(i, r)| div().when(i > 0, |d| d.border_t_1().border_color(p.hair)).child(r.is)),
                        )
                        .into_any_element(),
                );
                if !part.under.is_empty() && typed.is_empty() {
                    out.push(div().mt(u(12.)).text_color(p.soft).child(part.under).into_any_element());
                }
            }
        }
        (out, n)
    }

    pub fn settings_layer(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.settings.is_some();
        let v = self.settings_shown.tick(open, motion::DIALOG_IN, motion::DIALOG_OUT, window, cx)?;
        let at = self.settings.unwrap_or(self.settings_last);
        let round = chrome::corners(window);
        let typed = self.settings_box.read(cx).value().trim().to_lowercase();
        let sections = Section::ALL.map(|s| {
            let on = s == at && typed.is_empty();
            let hover = p.hover();
            div()
                .id(SharedString::from(format!("section-{}", s.name())))
                .h(u(34.))
                .row()
                .gap(u(11.))
                .px(u(11.))
                .rounded(px(8.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if on { p.ink } else { p.soft })
                .when(on, |d| d.bg(p.panel))
                .when(!on, |d| d.hover(move |s| s.bg(hover)))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_settings(s, window, cx)))
                .child(icon(s.sign(), 18.).text_color(if on { p.ink } else { p.soft }))
                .child(s.name())
                .test_support()
        });
        let (page, found) = self.cards(at, &typed, p, window, cx);
        self.settings_found = found;
        let (sign, title, about): (_, SharedString, SharedString) = match (typed.is_empty(), found) {
            (true, _) => (at.sign(), at.name().into(), at.about().into()),
            (_, 0) => ("search", "Nothing found".into(), "No setting and no key has all these words".into()),
            (_, 1) => ("search", "1 found".into(), "In all sections".into()),
            (_, n) => ("search", format!("{n} found").into(), "In all sections".into()),
        };
        let search = div()
            .h(u(34.))
            .mb(u(8.))
            .row()
            .pl(u(9.))
            .pr(u(6.))
            .rounded(px(8.))
            .bg(p.panel)
            .child(icon("search", 16.).text_color(p.faint))
            .child(div().rest().child(Input::new(&self.settings_box).appearance(false).px(u(6.)).cleanable(true)))
            .when(typed.is_empty(), |d| d.child(key("Ctrl F", p)));
        let hover = p.sel;
        let close = div()
            .id("settings-close")
            .role(Role::Button)
            .hint("Close the settings", Some("Esc"))
            .size(u(32.))
            .middle()
            .rounded(px(8.))
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_settings(window, cx)))
            .child(icon("x", 18.).text_color(p.soft))
            .test_support();
        let card = div()
            .id("settings-card")
            .occlude()
            .w(u(1010.))
            .max_w(gpui_kit::relative(0.94))
            .h_full()
            .max_h(u(760.))
            .flex()
            .rounded(px(14.))
            .border_1()
            .border_color(p.line)
            .bg(p.ground)
            .shadow(p.shadow())
            .overflow_hidden()
            .child(
                div()
                    .w(u(218.))
                    .flex_shrink_0()
                    .col()
                    .gap(u(2.))
                    .p(u(12.))
                    .border_r_1()
                    .border_color(p.line)
                    .child(
                        div().px(u(11.)).pt(u(8.)).pb(u(14.)).text(19.).font_weight(FontWeight::BOLD).child("Settings"),
                    )
                    .child(search)
                    .children(sections),
            )
            .child(
                div()
                    .rest()
                    .col()
                    .child(
                        div()
                            .flex_shrink_0()
                            .row()
                            .gap(u(13.))
                            .px(u(26.))
                            .h(u(72.))
                            .border_b_1()
                            .border_color(p.line)
                            .child(
                                div()
                                    .size(u(38.))
                                    .middle()
                                    .rounded(px(9.))
                                    .bg(p.panel)
                                    .border_1()
                                    .border_color(p.line)
                                    .child(icon(sign, 20.).text_color(p.ink)),
                            )
                            .child(
                                div()
                                    .rest()
                                    .child(div().text(16.).font_weight(FontWeight::SEMIBOLD).child(title))
                                    .child(div().text(12.5).text_color(p.soft).child(about)),
                            )
                            .child(close),
                    )
                    .when_some(self.trouble.clone(), |d, t| {
                        d.child(div().px(u(26.)).py(u(9.)).bg(p.sel).text_color(p.warn).child(t))
                    })
                    .child(
                        div()
                            .id("settings-page")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.settings_scroll)
                            .px(u(26.))
                            .pb(u(26.))
                            .children(page),
                    ),
            );
        Some(
            div()
                .id("settings-smoke")
                .cover()
                .occlude()
                .middle()
                .py(u(44.))
                .bg(p.smoke.opacity(p.smoke.a * v))
                .rounded_tl(round.top_left)
                .rounded_tr(round.top_right)
                .rounded_bl(round.bottom_left)
                .rounded_br(round.bottom_right)
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close_settings(window, cx)))
                .child(
                    motion::rise_by(card, v, motion::RISE)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
                .into_any_element(),
        )
    }
}
