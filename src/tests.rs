//! berth without a screen: keys are pressed, the mouse is clicked, and pictures are taken.
//!
//! `cargo test` checks what happens. `cargo test pictures -- --ignored` also writes what it looks
//! like to `design/now/`, which needs a graphics card or a driver that does without
//! (Debian and Ubuntu: mesa-vulkan-drivers).

use std::sync::Arc;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Entity, Focusable as _, HeadlessAppContext, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PlatformInput, ScrollDelta, ScrollEvent, Window, point, px, size,
    test::TestWindowExt as _,
};

use crate::{
    act::{Phase, Step, What},
    app::{self, Berth, Graph, Link, Page, Pane, Tab, Wire},
    demo,
    doing::Of,
    finder::Go,
    machine::News,
    own,
    podman::{Said, State},
    prefs::{Files, Mode},
    pull::{Far, Fetched, Word},
    settings::Section,
    stores::Kind,
    theme,
};

struct Desk {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    berth: Entity<Berth>,
}

impl Desk {
    fn empty(w: f32, h: f32) -> Desk {
        let letters = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new_without_system_fonts("Archivo"));
        let mut cx = HeadlessAppContext::with_platform(letters, Arc::new(theme::Assets), || {
            gpui_kit::platform::current_headless_renderer().or(Ok(None))
        });
        cx.update(|cx| {
            theme::init(cx);
            theme::apply(cx, &Default::default(), false);
            app::keys(cx);
        });
        let mut berth = None;
        let window = cx
            .open_window(size(px(w), px(h)), |window, cx| {
                let view = cx.new(|cx| Berth::new(Files::none(), true, window, cx));
                window.focus(&view.read(cx).focus.clone(), cx);
                berth = Some(view.clone());
                cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
            })
            .unwrap();
        Desk { cx, window: window.into(), berth: berth.unwrap() }
    }

    fn new() -> Desk {
        let mut d = Self::empty(1440., 900.);
        d.with(|b, _, cx| b.demo(45, cx));
        d
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Berth, &mut Window, &mut gpui_kit::Context<Berth>) -> R) -> R {
        let berth = self.berth.clone();
        let r = self.cx.update_window(self.window, |_, window, cx| berth.update(cx, |b, cx| f(b, window, cx))).unwrap();
        self.cx.run_until_parked();
        r
    }

    fn act(&mut self, f: impl FnOnce(&mut Window, &mut App)) {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.render_frame(cx);
                f(window, cx);
                window.render_frame(cx);
            })
            .unwrap();
        self.cx.run_until_parked();
    }

    fn press(&mut self, keys: &str) {
        for k in keys.split_whitespace() {
            // With Cmd on a Mac.
            let k = k.replace("ctrl-", "secondary-");
            self.act(|w, cx| w.press(&k, cx));
        }
    }

    fn click(&mut self, id: &'static str) {
        self.act(|w, cx| w.click(id, cx));
    }

    fn project(&mut self) -> String {
        self.with(|b, _, _| b.site().project.clone().unwrap_or_default())
    }

    fn picture(&mut self) -> image::RgbaImage {
        // What moves comes to rest first: it goes by the clock on the wall.
        self.act(|_, _| {});
        std::thread::sleep(std::time::Duration::from_millis(260));
        self.act(|_, _| {});
        self.cx.capture_screenshot(self.window).unwrap()
    }

    fn shot(&mut self, name: &str) {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/design/now");
        std::fs::create_dir_all(dir).unwrap();
        self.picture().save(format!("{dir}/{name}.png")).unwrap();
    }

    /// One picture for the README: light on its left, dark on its right.
    fn both(&mut self, name: &str) {
        self.with(|b, _, cx| b.change(cx, |p| p.mode = Mode::Light));
        let mut all = self.picture();
        self.with(|b, _, cx| b.change(cx, |p| p.mode = Mode::Dark));
        let dark = self.picture();
        let (w, h) = (all.width() as f32, all.height() as f32);
        for (x, y, dot) in all.enumerate_pixels_mut() {
            // The edge leans to the right at its top.
            let edge = w * 0.5 + (0.5 - y as f32 / h) * w * 0.16;
            let part = (x as f32 - edge + 0.5).clamp(0., 1.);
            let other = dark.get_pixel(x, y);
            for i in 0..3 {
                dot.0[i] = (dot.0[i] as f32 * (1. - part) + other.0[i] as f32 * part).round() as u8;
            }
        }
        let small = image::imageops::resize(&all, 1920, 1200, image::imageops::FilterType::Lanczos3);
        let small = image::DynamicImage::ImageRgba8(small).into_rgb8();
        small.save(format!("{}/design/{name}.png", env!("CARGO_MANIFEST_DIR"))).unwrap();
    }
}

#[test]
fn keys_move_through_projects_and_containers() {
    let mut d = Desk::new();
    assert_eq!(d.project(), "bakery");
    d.press("j");
    assert_eq!(d.project(), "printer");
    d.press("j j j");
    assert_eq!(d.project(), "observatory", "the end is the end");
    d.press("g g");
    assert_eq!(d.project(), "bakery");
    d.press("l j j");
    assert_eq!(d.with(|b, _, _| (b.pane, b.row())), (Pane::Boxes, Some(2)));
    d.press("shift-g");
    assert_eq!(d.with(|b, _, _| b.row()), Some(4));
    d.press("h k");
    assert_eq!(d.with(|b, _, _| b.pane), Pane::Projects);
    d.press("m");
    assert_eq!(d.project(), "library", "the next computer");
    d.press("m");
    assert_eq!(d.project(), "bakery", "each computer keeps its place");
}

#[test]
fn logs_are_of_one_container_or_all_and_can_be_searched() {
    let mut d = Desk::new();
    let all = d.with(|b, _, _| b.shown.len());
    assert_eq!(all, 30);
    d.press("l j j enter");
    assert_eq!(d.with(|b, _, _| (b.only, b.shown.len())), (Some(2), 15));
    d.press("escape");
    assert_eq!(d.with(|b, _, _| (b.only, b.shown.len())), (None, 30));
    d.press("/");
    d.act(|w, cx| w.input("Order 11", cx));
    assert_eq!(d.with(|b, _, _| b.shown.len()), 6);
    assert_eq!(d.project(), "bakery", "letters that are written are not keys");
    d.press("escape");
    assert_eq!(d.with(|b, _, _| b.shown.len()), 30);
    d.press("j");
    assert_eq!(d.with(|b, _, _| b.row()), Some(3), "and are keys again afterwards");
}

#[test]
fn lines_of_an_older_reading_are_dropped() {
    let mut d = Desk::new();
    d.with(|b, _, cx| {
        let old = b.reading;
        b.choose_project("printer", cx);
        assert_ne!(b.reading, old);
        assert!(b.lines.is_empty(), "another project's lines do not stand under this one's name");
        let said = || Said { at: 0, text: "late".into() };
        b.hear(vec![Wire::Said(old, 0, said())], cx);
        assert!(b.lines.is_empty());
        b.hear(vec![Wire::Said(b.reading, 0, said())], cx);
        assert_eq!(b.lines.len(), 1);
    });
}

#[test]
fn lines_stand_in_the_order_of_time_and_do_not_pile_up() {
    let mut d = Desk::new();
    d.with(|b, _, cx| {
        let r = b.reading;
        let line = |at| Wire::Said(r, 0, Said { at, text: format!("{at}") });
        b.hear((0..7000).rev().map(line).collect(), cx);
        assert!(b.lines.len() <= 6000);
        assert!(b.lines.iter().zip(b.lines.iter().skip(1)).all(|(a, z)| a.at <= z.at));
    });
}

#[test]
fn the_finder_goes_where_it_says() {
    let mut d = Desk::new();
    d.press("ctrl-p");
    d.act(|w, cx| w.input("covers", cx));
    let first = d.with(|b, _, _| b.finder.as_ref().unwrap().items[0].go.clone());
    assert_eq!(first, Go::Box(1, "library/covers".into()));
    d.press("enter");
    assert!(d.with(|b, _, _| b.finder.is_none()));
    assert_eq!(d.project(), "library");
    assert_eq!(d.with(|b, _, _| (b.at, b.site().row.clone())), (1, Some("library/covers".into())));
    // Its arrows move in it, and Escape only closes it.
    d.press("ctrl-p down down up");
    assert_eq!(d.with(|b, _, _| b.finder.as_ref().unwrap().at), 1);
    d.press("escape");
    assert_eq!((d.project().as_str(), d.with(|b, _, _| b.finder.is_some())), ("library", false));
}

#[test]
fn settings_change_what_they_say() {
    let mut d = Desk::new();
    d.press("ctrl-,");
    assert_eq!(d.with(|b, _, _| b.settings), Some(Section::Appearance));
    d.click("mode-1");
    assert_eq!(d.with(|b, _, _| b.prefs.mode), Mode::Dark);
    assert!(d.with(|_, _, cx| theme::colors(cx).dark));
    d.click("theme-midnight");
    assert_eq!(d.with(|b, _, _| b.prefs.dark.clone()), "midnight");
    d.press("j");
    assert_eq!(d.project(), "bakery", "the list under it does not move");
    d.press("escape escape");
    assert_eq!(d.with(|b, _, _| b.settings), None);
}

#[test]
fn a_computer_is_added_and_removed_in_the_settings() {
    let mut d = Desk::new();
    let names = |d: &mut Desk| d.with(|b, _, _| b.prefs.computers.iter().map(|c| c.ssh.clone()).collect::<Vec<_>>());
    d.with(|b, window, cx| b.open_settings(Section::Computers, window, cx));
    d.with(|b, window, cx| b.add_box.update(cx, |t, cx| t.focus(window, cx)));
    d.act(|w, cx| w.input("ssh me@cellar", cx));
    d.press("enter");
    assert_eq!(names(&mut d), ["attic", "me@cellar"]);
    assert_eq!(d.with(|b, _, _| b.sites.len()), 3, "it stands in the title bar");
    // What could be read as an option of ssh is not taken.
    d.with(|b, window, cx| b.add_box.update(cx, |t, cx| t.focus(window, cx)));
    d.act(|w, cx| w.input("-oProxyCommand=x", cx));
    d.press("enter");
    assert_eq!(names(&mut d).len(), 2);
    d.click("forget-1");
    assert_eq!(names(&mut d), ["attic"]);
}

#[test]
fn a_computer_that_is_lost_keeps_its_place_and_says_so() {
    let mut d = Desk::new();
    d.with(|b, _, cx| {
        b.hear(vec![Wire::News(demo::OTHER.into(), News::Lost("attic cannot be reached".into()))], cx);
        assert_eq!(b.sites[1].link, Link::Lost("attic cannot be reached".into()));
        assert_eq!(b.sites[1].projects.len(), 2, "what was known stays");
    });
    d.press("m");
}

#[test]
fn a_project_that_starts_lets_its_boxes_down_and_the_rest_stand_still() {
    let mut d = Desk::new();
    d.with(|b, _, cx| {
        let here = |n| Wire::News(String::new(), n);
        let before = std::time::Instant::now();
        b.hear(vec![here(demo::listing("", true, 1_800_000_000))], cx);
        assert_eq!(b.site().projects.iter().filter(|p| p.live()).count(), 3);
        assert!(!b.site().known("observatory/camera"), "striped until it is measured");
        b.hear(vec![here(demo::figures("", true, 46))], cx);
        let s = b.site();
        let camera = &s.uses["observatory/camera"];
        assert_eq!(camera.down.len(), 20, "655 MB in boxes of 32");
        assert!(camera.down.iter().all(|t| *t >= before));
        assert!(s.uses["bakery/web"].down.iter().all(|t| *t < before));
        // Stopped, it is an outline as large as it was.
        b.hear(vec![here(demo::listing("", false, 1_800_000_000))], cx);
        let camera = &b.site().uses["observatory/camera"];
        assert_eq!((camera.down.len(), camera.memory), (0, 0));
        assert_eq!(camera.boxed, 655 << 20);
    });
}

#[test]
fn a_container_opens_beside_the_list_and_the_keys_go_on() {
    let mut d = Desk::new();
    d.press("l j j enter");
    assert_eq!(d.with(|b, _, _| (b.drawer, b.only, b.tab)), (true, Some(2), Tab::Logs));
    d.press("k");
    assert_eq!(d.with(|b, _, _| (b.drawer, b.only)), (true, Some(1)), "it follows what is chosen");
    d.press("j tab");
    assert_eq!(d.with(|b, _, _| b.tab), Tab::Settings);
    assert!(d.with(|b, _, _| b.site().details["bakery/web"].env.iter().any(|(n, _)| n == "SESSION_SECRET")));
    d.press("v");
    assert!(d.with(|b, _, _| b.reveal.contains("SESSION_SECRET")));
    d.press("k j");
    assert!(d.with(|b, _, _| b.reveal.is_empty()), "another container's secrets are hidden again");
    d.click("graph-Memory");
    d.click("range-60");
    assert_eq!(d.with(|b, _, _| (b.graph, b.range)), (Graph::Memory, 60));
    d.press("escape");
    assert_eq!(d.with(|b, _, _| (b.drawer, b.only)), (false, None));
    d.press("h j");
    assert_eq!(d.project(), "printer");
}

/// Bakery with 24 containers.
fn many_boxes(d: &mut Desk) {
    let News::Listing { all, empty } = demo::listing("", false, 1_800_000_000) else { unreachable!() };
    let more = all[..5].iter().cycle().take(19).enumerate().map(|(i, c)| {
        let mut c = c.clone();
        (c.id, c.name) = (format!("{}-{i}", c.id), format!("bakery-shop{:02}-1", i + 1));
        c
    });
    let all = more.chain(all.iter().cloned()).collect();
    d.with(|b, _, cx| b.hear(vec![Wire::News(String::new(), News::Listing { all, empty })], cx));
}

/// Where the logs are.
fn log_place(d: &mut Desk) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    d.act(|_, _| {});
    d.with(|b, _, _| b.log_list.0.borrow().base_handle.bounds())
}

#[test]
fn a_click_never_moves_the_logs() {
    let mut d = Desk::new();
    d.with(|b, _, cx| b.change(cx, |p| p.motion = crate::prefs::Motion::Off));
    let now = |d: &mut Desk| d.with(|b, _, _| (b.drawer, b.only, b.row()));
    let wide = log_place(&mut d);
    d.click("box-bakery-web-1");
    assert_eq!((now(&mut d), log_place(&mut d)), ((false, Some(2), Some(2)), wide));
    d.click("box-bakery-mongodb-1");
    assert_eq!((now(&mut d), log_place(&mut d)), ((false, Some(1), Some(1)), wide), "the next one, just there");
    d.press("j j");
    assert_eq!((now(&mut d), log_place(&mut d)), ((false, Some(3), Some(3)), wide), "by key too");
    d.click("logs-4");
    assert_eq!(now(&mut d), (false, Some(4), Some(4)), "the list shows whose they are");
    d.press("escape k");
    assert_eq!(now(&mut d), (false, None, Some(3)), "those of all stay those of all");
    // Open, it is the same: another one takes its place, and it stays open.
    d.click("open-bakery-web-1");
    let beside = log_place(&mut d);
    assert_eq!(now(&mut d), (true, Some(2), Some(2)));
    assert_ne!(beside, wide);
    d.click("box-bakery-mongodb-1");
    assert_eq!((now(&mut d), log_place(&mut d)), ((true, Some(1), Some(1)), beside));
    d.click("open-close");
    assert_eq!((now(&mut d), log_place(&mut d)), ((false, None, Some(1)), wide));
}

#[test]
fn the_logs_are_dragged_higher_and_lower() {
    let mut d = Desk::new();
    d.with(|b, _, cx| b.change(cx, |p| p.motion = crate::prefs::Motion::Off));
    many_boxes(&mut d);
    many_lines(&mut d, 0, 1000);
    let place = |d: &mut Desk| {
        d.act(|_, _| {});
        d.with(|b, _, _| b.log_place.get())
    };
    let end = |d: &mut Desk| {
        d.act(|_, _| {});
        d.with(|b, _, _| b.log_list.is_scrolled_to_end())
    };
    let list = |d: &mut Desk| f32::from(d.with(|b, _, _| b.rows_scroll.bounds().size.height));
    let send = |d: &mut Desk, e: PlatformInput| d.act(|w, cx| _ = w.dispatch_event(e, cx));
    let button = MouseButton::Left;
    let down = |position, n| {
        PlatformInput::MouseDown(MouseDownEvent { position, button, click_count: n, ..Default::default() })
    };
    let moved = |position, held: bool| {
        let pressed_button = held.then_some(button);
        PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button, ..Default::default() })
    };
    let up = |position| PlatformInput::MouseUp(MouseUpEvent { position, button, ..Default::default() });
    let usual = place(&mut d);
    let high = |d: &mut Desk| f32::from(place(d).size.height);
    let (x, top) = (usual.center().x, usual.top() + px(2.));
    // It is held where it was pressed, and the newest line stays in view.
    send(&mut d, down(point(x, top), 1));
    assert_eq!((place(&mut d), d.with(|b, _, _| b.seen.logs)), (usual, None), "a press alone changes nothing");
    send(&mut d, moved(point(x + px(200.), top - px(150.)), true));
    assert_eq!(place(&mut d).top(), usual.top() - px(150.));
    assert_eq!(place(&mut d).bottom(), usual.bottom());
    assert_eq!(end(&mut d), Some(true));
    // Neither the list nor the logs go away.
    send(&mut d, moved(point(x, px(0.)), true));
    assert_eq!((list(&mut d), end(&mut d)), (99., Some(true)));
    send(&mut d, moved(point(x, px(899.)), true));
    assert!((high(&mut d) - 132.).abs() <= 1., "{}", high(&mut d));
    assert_eq!(end(&mut d), Some(true));
    send(&mut d, moved(point(x, top - px(100.)), true));
    send(&mut d, up(point(x, top - px(100.))));
    send(&mut d, moved(point(x, px(300.)), false));
    let chosen = place(&mut d);
    assert_eq!(chosen.top(), usual.top() - px(100.), "let go, it stays");
    // It is the same in another project, and after a container was open or the logs in full size.
    d.press("j");
    assert_eq!((d.project().as_str(), place(&mut d)), ("printer", chosen));
    d.press("k l enter escape z z");
    assert_eq!((d.project().as_str(), place(&mut d)), ("bakery", chosen));
    // Older lines that are read stay where they are.
    d.press("ctrl-home shift-k");
    assert_eq!((high(&mut d), first_seen(&mut d).1), (f32::from(chosen.size.height) + 40., 0.));
    d.press("shift-j");
    assert_eq!(place(&mut d), chosen);
    d.press("0");
    assert_eq!((place(&mut d), d.with(|b, _, _| b.seen.logs)), (usual, None));
    d.press("shift-up");
    let at = point(x, place(&mut d).top() + px(2.));
    send(&mut d, down(at, 1));
    send(&mut d, up(at));
    send(&mut d, down(at, 2));
    send(&mut d, up(at));
    assert_eq!(place(&mut d), usual, "a double click");
    // Where there is no such height the keys do nothing.
    for (go, back) in [("l enter", "escape"), ("z", "z"), ("2", "1")] {
        d.press(go);
        assert!(!d.with(|b, _, _| b.wide_logs()), "{go}");
        d.press("shift-k shift-j 0");
        assert_eq!(d.with(|b, _, _| b.seen.logs), None, "{go}");
        d.press(back);
        assert!(d.with(|b, _, _| b.wide_logs()), "{back}");
    }
}

#[test]
fn the_height_of_the_logs_is_kept() {
    let dir = std::env::temp_dir().join(format!("berth-height-{}", std::process::id()));
    let mut d = Desk::new();
    let files = || crate::prefs::Files::at(&dir);
    d.with(|b, _, _| b.files = files());
    d.press("shift-k");
    let by_key = d.with(|b, _, _| b.seen.logs);
    assert!(by_key.is_some());
    assert_eq!(files().seen().logs, by_key);
    // By hand it is kept once it is let go.
    let at = d.with(|b, _, _| b.log_place.get().origin) + point(px(300.), px(2.));
    let button = MouseButton::Left;
    let to = at + point(px(0.), px(60.));
    let down = MouseDownEvent { position: at, button, click_count: 1, ..Default::default() };
    let moved = MouseMoveEvent { position: to, pressed_button: Some(button), ..Default::default() };
    let up = MouseUpEvent { position: to, button, ..Default::default() };
    d.act(|w, cx| _ = w.dispatch_event(PlatformInput::MouseDown(down), cx));
    d.act(|w, cx| _ = w.dispatch_event(PlatformInput::MouseMove(moved), cx));
    assert_eq!(files().seen().logs, by_key);
    d.act(|w, cx| _ = w.dispatch_event(PlatformInput::MouseUp(up), cx));
    assert_eq!(files().seen().logs, by_key.map(|h| h - 60.));
    d.press("0");
    assert_eq!(files().seen().logs, None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_chosen_height_of_the_logs_gives_way_to_a_low_window() {
    let mut d = Desk::empty(1100., 640.);
    d.with(|b, _, cx| b.demo(45, cx));
    many_boxes(&mut d);
    d.with(|b, _, _| b.seen.logs = Some(2000.));
    d.act(|_, _| {});
    d.act(|_, _| {});
    let (list, logs) = d.with(|b, _, _| (b.rows_scroll.bounds(), b.log_place.get()));
    assert_eq!(list.size.height, px(99.));
    assert!(logs.bottom() <= px(640.) && (logs.top() - list.bottom()).abs() <= px(1.));
}

#[test]
fn the_chosen_one_of_many_stays_in_view() {
    let mut d = Desk::new();
    many_boxes(&mut d);
    let seen = |d: &mut Desk| {
        d.act(|_, _| {});
        d.act(|_, _| {});
        d.with(|b, _, _| {
            let (list, row) = (b.rows_scroll.bounds(), b.row().unwrap());
            let row = b.rows_scroll.bounds_for_item(row).unwrap();
            let y = row.top() + b.rows_scroll.offset().y;
            (b.drawer, y >= list.top() - px(1.) && y + row.size.height <= list.bottom() + px(1.))
        })
    };
    d.press("l shift-g");
    assert_eq!(seen(&mut d), (false, true));
    d.press("enter");
    assert_eq!(seen(&mut d), (true, true));
    d.press("g g");
    assert_eq!(seen(&mut d), (true, true));
    d.press("j j j j j j j j j j j j j j j j j j j j");
    assert_eq!(seen(&mut d), (true, true));
    d.press("escape");
    assert_eq!(seen(&mut d), (false, true));
}

/// What is said when the pointer rests on it.
fn hint_of(d: &mut Desk, id: &'static str) -> Option<String> {
    let go = |d: &mut Desk, position| {
        let e = MouseMoveEvent { position, ..Default::default() };
        d.act(|w, cx| _ = w.dispatch_event(PlatformInput::MouseMove(e), cx));
    };
    go(d, point(px(1.), px(1.)));
    let mut at = point(px(0.), px(0.));
    d.act(|w, _| at = w.find(id).bounds().center());
    go(d, at);
    let said = |d: &mut Desk| {
        let mut said = None;
        d.act(|w, _| said = w.try_find("hint").and_then(|h| h.label().map(|l| l.to_string())));
        said
    };
    assert_eq!(said(d), None, "not at once: the pointer may only pass by");
    d.cx.advance_clock(crate::hint::REST + std::time::Duration::from_millis(20));
    d.cx.run_until_parked();
    said(d)
}

#[test]
fn a_button_with_only_an_icon_says_what_it_does() {
    let mut d = Desk::new();
    d.click("box-bakery-web-1");
    for (id, says) in [
        ("row-shell", "Shell in the container"),
        ("row-restart", "Restart"),
        ("row-stop", "Stop"),
        ("open-bakery-web-1", "Open web"),
        ("project-more", "Everything that can be done with it"),
        ("log-size", "Logs in full size"),
    ] {
        assert_eq!(hint_of(&mut d, id).as_deref(), Some(says), "{id}");
    }
    d.press("enter");
    for (id, says) in [
        ("open-shell", "Shell in the container"),
        ("open-Restart", "Restart"),
        ("open-Stop", "Stop"),
        ("open-close", "Close"),
        ("project-Restart", "Restart"),
        ("project-Stop", "Stop project"),
    ] {
        assert_eq!(hint_of(&mut d, id).as_deref(), Some(says), "{id}");
    }
}

#[test]
fn the_left_panes_fold_into_strips() {
    let mut d = Desk::new();
    d.with(|b, _, cx| b.change(cx, |p| p.motion = crate::prefs::Motion::Off));
    let wide = |d: &mut Desk| {
        d.act(|_, _| {});
        f32::from(d.with(|b, _, _| b.log_list.0.borrow().base_handle.bounds().size.width))
    };
    let folds = |d: &mut Desk| d.with(|b, _, _| (b.seen.fold_projects, b.seen.fold_boxes));
    let before = wide(&mut d);
    // Without an open container the list of containers is no side pane.
    d.press("ctrl-shift-b");
    assert_eq!(folds(&mut d), (false, false));
    d.click("fold-projects");
    assert_eq!((folds(&mut d), wide(&mut d)), ((true, false), before + 220.));
    // A strip chooses as the list does, by mouse and by key.
    d.click("project-printer");
    assert_eq!(d.project(), "printer");
    d.press("k");
    assert_eq!(d.project(), "bakery");
    assert_eq!(hint_of(&mut d, "project-bakery").as_deref(), Some("bakery, 5 of 5 running"));
    // All have room: there is nothing more to tell.
    d.act(|w, _| assert!(w.try_find("projects-more").is_none()));
    d.press("l enter");
    let beside = wide(&mut d);
    d.click("fold-boxes");
    assert_eq!(folds(&mut d), (true, true));
    assert!(wide(&mut d) > beside + 300., "{} {beside}", wide(&mut d));
    d.click("box-bakery-web-1");
    assert_eq!(d.with(|b, _, _| (b.drawer, b.only, b.row())), (true, Some(2), Some(2)));
    d.press("j");
    assert_eq!(d.with(|b, _, _| (b.drawer, b.only)), (true, Some(3)));
    // Closed, the containers are a list again; the next one that opens has them as a strip.
    d.press("escape");
    assert_eq!(wide(&mut d), before + 220.);
    d.press("enter ctrl-shift-b ctrl-b");
    assert_eq!((folds(&mut d), wide(&mut d) < beside), ((false, false), true));
    // Where they are not seen, nothing folds unseen.
    d.press("escape z ctrl-b z 2 ctrl-b 1");
    assert_eq!((folds(&mut d), wide(&mut d)), ((false, false), before));
}

#[test]
fn a_full_strip_says_how_many_are_below() {
    let mut d = Desk::new();
    many_boxes(&mut d);
    d.press("l enter ctrl-shift-b g g");
    // How many tiles are not wholly seen, and whether the chosen one is.
    let look = |d: &mut Desk| {
        for _ in 0..3 {
            d.act(|_, _| {});
        }
        d.with(|b, _, _| {
            let (list, down) = (b.rows_scroll.bounds(), b.rows_scroll.offset().y);
            let end = |i| b.rows_scroll.bounds_for_item(i).unwrap().bottom() + down;
            let n = b.site().current().unwrap().boxes.len();
            let below = (0..n).filter(|i| end(*i) > list.bottom() + px(1.)).count();
            let on = end(b.row().unwrap());
            (b.rows_foot.get().below, below, on <= list.bottom() + px(1.) && on > list.top())
        })
    };
    let (says, below, seen) = look(&mut d);
    assert!(says == below && says > 5 && seen, "{says} {below}");
    assert_eq!(hint_of(&mut d, "box-tiles-more"), Some(format!("Show {says} more")));
    // The chosen one is never under the foot.
    for _ in 0..23 {
        d.press("j");
        let (says, below, seen) = look(&mut d);
        assert!(says == below && seen, "{says} {below}");
    }
    assert_eq!(look(&mut d).0, 0);
    assert_eq!(hint_of(&mut d, "box-tiles-more").as_deref(), Some("Back to the first"));
    d.click("box-tiles-more");
    assert_eq!(look(&mut d).0, says);
    d.click("box-tiles-more");
    assert!(look(&mut d).0 < says);
    // Fewer again, and it is gone.
    d.press("ctrl-b h j");
    look(&mut d);
    d.act(|w, _| assert!(w.try_find("projects-more").is_none()));
}

#[test]
fn a_lost_link_is_told_by_the_strip_too() {
    let mut d = Desk::new();
    d.press("ctrl-b");
    d.with(|b, _, _| b.sites[0].link = Link::Lost("No route to host".into()));
    let says = hint_of(&mut d, "projects-lost");
    assert_eq!(says.as_deref(), Some("Not connected. No route to host. Berth keeps trying."));
}

#[test]
fn a_hint_names_only_the_key_that_does_the_same() {
    let mut d = Desk::new();
    d.click("box-bakery-web-1");
    let key = |d: &mut Desk, what| {
        d.with(|b, _, _| {
            let c = b.site().current().unwrap().boxes[b.row().unwrap()].clone();
            b.key_of(&c, what)
        })
    };
    assert_eq!((key(&mut d, What::Stop), key(&mut d, What::Restart)), (Some("S"), Some("R")));
    // Now they would stop the whole project.
    d.press("h");
    assert_eq!((key(&mut d, What::Stop), key(&mut d, What::Restart)), (None, None));
    d.press("l");
    d.with(|b, _, _| {
        let mut c = b.site().current().unwrap().boxes[b.row().unwrap()].clone();
        c.state = State::Paused;
        assert_eq!((b.key_of(&c, What::Stop), b.key_of(&c, What::Resume)), (None, Some("P")));
    });
}

#[test]
fn a_double_click_opens_a_container() {
    let mut d = Desk::new();
    let row = d.with(|b, _, _| b.rows_scroll.bounds());
    let at = point(row.left() + px(120.), row.top() + px(2.5 * 43.));
    for n in [1, 2] {
        d.act(|w, cx| {
            let button = MouseButton::Left;
            let down = MouseDownEvent { position: at, button, click_count: n, ..Default::default() };
            _ = w.dispatch_event(PlatformInput::MouseDown(down), cx);
            let up = MouseUpEvent { position: at, button, click_count: n, ..Default::default() };
            _ = w.dispatch_event(PlatformInput::MouseUp(up), cx);
        });
        assert_eq!(d.with(|b, _, _| (b.drawer, b.only)), (n == 2, Some(2)));
    }
}

#[test]
fn the_chosen_name_over_the_logs_is_in_view() {
    let mut d = Desk::empty(940., 600.);
    d.with(|b, _, cx| b.demo(45, cx));
    let moved = |d: &mut Desk| {
        d.act(|_, _| {});
        d.with(|b, _, _| (-b.names_scroll.offset().x, b.names_scroll.max_offset().x))
    };
    let show = |d: &mut Desk, who| d.with(|b, _, cx| b.show_only(who, cx));
    show(&mut d, Some(1));
    assert_eq!(moved(&mut d).0, px(0.), "it is seen as it is");
    show(&mut d, Some(4));
    let (at, most) = moved(&mut d);
    assert!(at > px(0.) && at <= most, "the last one: {at:?} of {most:?}");
    // Moved by hand they stay so.
    d.with(|b, _, _| b.names_scroll.set_offset(point(px(0.), px(0.))));
    assert_eq!(moved(&mut d).0, px(0.));
    show(&mut d, Some(3));
    show(&mut d, Some(4));
    assert!(moved(&mut d).0 > px(0.));
    show(&mut d, None);
    assert_eq!(moved(&mut d).0, px(0.));
}

#[test]
fn a_question_mark_shows_the_keys() {
    let mut d = Desk::new();
    d.press("?");
    assert_eq!(d.with(|b, _, _| b.settings), Some(Section::Keys));
    d.press("escape");
    assert_eq!(d.with(|b, _, _| b.settings), None);
    // While something is written, or a question or a sheet is open, it is a letter like any other.
    d.press("ctrl-f ?");
    assert_eq!(d.with(|b, _, _| b.settings), None);
    d.press("escape escape h d ?");
    assert!(d.with(|b, _, _| b.ask.is_some() && b.settings.is_none()));
    d.press("n b enter ?");
    assert!(d.with(|b, _, _| b.sheet() && b.settings.is_none()));
}

#[test]
fn whose_logs_are_shown_is_chosen_in_their_row() {
    let mut d = Desk::new();
    d.click("logs-2");
    assert_eq!(d.with(|b, _, _| b.only), Some(2));
    d.click("logs-all");
    assert_eq!(d.with(|b, _, _| b.only), None);
}

/// So many lines more, one second apart; every hundredth is a warning.
fn many_lines(d: &mut Desk, from: i64, n: i64) {
    d.with(|b, _, cx| {
        let first = b.lines.back().map_or(0, |l| l.at) + 1000;
        let say = |i: i64| if i % 100 == 0 { format!("warning: line {i}") } else { format!("line {i}") };
        let all = (0..n).map(|i| Said { at: first + i * 1000, text: say(from + i) });
        b.hear(all.map(|s| Wire::Said(b.reading, 2, s)).collect(), cx);
    });
    d.act(|_, _| {});
}

/// The text of the first line on screen, how far down it is, and whether the last one is seen.
fn first_seen(d: &mut Desk) -> (String, f32, bool) {
    d.act(|_, _| {});
    d.with(|b, _, _| {
        let list = b.log_list.0.borrow().base_handle.clone();
        let at = -f32::from(list.offset().y);
        let line = &b.lines[b.shown[(at / 20.).round() as usize]];
        (line.text.to_string(), at, at >= f32::from(list.max_offset().y))
    })
}

#[test]
fn logs_in_full_size_stay_so_with_another_container_and_project() {
    let mut d = Desk::new();
    let now = |d: &mut Desk| d.with(|b, _, _| (b.fills(), b.only, b.pane));
    d.click("log-size");
    assert_eq!(now(&mut d), (true, None, Pane::Projects));
    d.click("logs-2");
    assert_eq!(now(&mut d), (true, Some(2), Pane::Boxes));
    assert_eq!(d.with(|b, _, _| b.row()), Some(2), "the keys mean the container whose logs are seen");
    d.press("l");
    assert_eq!(now(&mut d), (true, Some(3), Pane::Boxes));
    d.press("h h h h h h");
    assert_eq!(now(&mut d), (true, None, Pane::Projects), "before the first are all");
    d.press("l tab");
    assert_eq!((d.project().as_str(), now(&mut d)), ("printer", (true, None, Pane::Projects)));
    d.click("log-project");
    d.press("enter");
    assert_eq!((d.project().as_str(), now(&mut d).0), ("bakery", true));
    // A name that is found shows its logs.
    d.press("ctrl-p");
    d.act(|w, cx| w.input("postgres", cx));
    d.press("enter");
    assert_eq!(now(&mut d), (true, Some(3), Pane::Boxes));
    d.press("m");
    assert_eq!((d.project().as_str(), now(&mut d)), ("library", (true, None, Pane::Projects)));
    d.press("m 2");
    assert!(!now(&mut d).0, "another page is seen");
    d.press("1");
    assert!(now(&mut d).0);
    // What is written goes first, then the size.
    d.press("/");
    d.act(|w, cx| w.input("order", cx));
    d.press("escape");
    assert!(now(&mut d).0);
    d.press("escape");
    assert!(!d.with(|b, _, _| b.full || b.drawer));
}

#[test]
fn an_open_container_is_open_again_after_full_size() {
    let mut d = Desk::new();
    d.press("l j j enter z");
    assert_eq!(d.with(|b, _, _| (b.fills(), b.only)), (true, Some(2)));
    d.press("l z");
    assert_eq!(d.with(|b, _, _| (b.fills(), b.drawer, b.only, b.row())), (false, true, Some(3), Some(3)));
    d.press("z");
    d.click("logs-all");
    d.press("escape");
    assert_eq!(d.with(|b, _, _| (b.full, b.drawer, b.only)), (false, false, None), "all is of no container");
    // Its settings are not in the logs.
    d.press("l enter tab z ctrl-f");
    d.act(|w, cx| w.input("warning", cx));
    assert_eq!(d.with(|b, _, _| b.query.clone()), "warning");
}

#[test]
fn the_logs_go_to_their_ends_and_say_what_is_new() {
    let mut d = Desk::new();
    many_lines(&mut d, 0, 500);
    assert!(first_seen(&mut d).2, "new lines are followed");
    d.click("log-oldest");
    assert_eq!(first_seen(&mut d).1, 0.);
    many_lines(&mut d, 500, 12);
    assert_eq!((first_seen(&mut d).1, d.with(|b, _, _| b.unread)), (0., 12));
    d.click("log-newest");
    assert!(first_seen(&mut d).2);
    assert_eq!(d.with(|b, _, _| b.unread), 0);
    d.with(|b, _, cx| b.scroll_logs(-9., cx));
    many_lines(&mut d, 0, 3);
    d.with(|b, _, cx| b.scroll_logs(99., cx));
    d.act(|_, _| {});
    assert_eq!(d.with(|b, _, _| b.unread), 0, "seen by hand");
    many_lines(&mut d, 512, 5);
    assert!(first_seen(&mut d).2, "and are followed again");
    d.press("ctrl-home");
    assert_eq!(first_seen(&mut d).1, 0.);
    d.press("ctrl-end");
    assert!(first_seen(&mut d).2);
    d.press("z");
    assert!(first_seen(&mut d).2, "the end stays the end in another size");
    d.press("k k");
    assert!(!first_seen(&mut d).2);
    d.press("g g");
    assert_eq!(first_seen(&mut d).1, 0.);
    d.press("shift-g z");
    assert!(first_seen(&mut d).2);
}

#[test]
fn what_is_read_stays_when_the_oldest_lines_go() {
    let mut d = Desk::new();
    many_lines(&mut d, 0, 6000);
    d.with(|b, _, cx| b.scroll_logs(-1000., cx));
    let was = first_seen(&mut d);
    many_lines(&mut d, 6000, 70);
    let now = first_seen(&mut d);
    assert_eq!((now.0, now.1), (was.0, was.1 - 1400.));
}

#[test]
fn what_is_read_stays_when_a_container_starts_again() {
    let mut d = Desk::new();
    many_lines(&mut d, 0, 300);
    d.with(|b, _, cx| b.scroll_logs(-150., cx));
    let was = first_seen(&mut d);
    // They are read once more, the first of them in a batch of their own, and three are new.
    let (reading, all) = d.with(|b, _, _| {
        b.hold = b.held_logs();
        b.anew = true;
        (b.reading, b.lines.iter().map(|l| (l.at, l.who, l.text.to_string())).collect::<Vec<_>>())
    });
    let last = all.last().unwrap().0;
    let new = (1..4).map(|i| (last + i, 2, "started again".to_owned()));
    let mut all: Vec<_> = all.into_iter().chain(new).collect();
    let rest = all.split_off(40);
    for part in [all, rest] {
        let part = part.into_iter().map(|(at, who, text)| Wire::Said(reading, who, Said { at, text })).collect();
        d.with(|b, _, cx| b.hear(part, cx));
        d.act(|_, _| {});
    }
    assert_eq!(first_seen(&mut d), was);
    assert_eq!(d.with(|b, _, _| b.unread), 3);
    // From the end they are followed.
    d.press("ctrl-end");
    assert!(d.with(|b, _, _| b.held_logs().is_none()));
}

#[test]
fn the_scroll_bar_is_pressed_and_dragged() {
    let mut d = Desk::new();
    many_lines(&mut d, 0, 1000);
    let rail = d.with(|b, _, _| b.log_list.0.borrow().base_handle.bounds());
    let at = |part: f32| point(rail.right() + px(5.), rail.top() + rail.size.height * part);
    let send = |d: &mut Desk, e: PlatformInput| d.act(|w, cx| _ = w.dispatch_event(e, cx));
    let down = |p| MouseDownEvent { position: p, button: MouseButton::Left, click_count: 1, ..Default::default() };
    let moved = |p, b| MouseMoveEvent { position: p, pressed_button: b, ..Default::default() };
    send(&mut d, PlatformInput::MouseMove(moved(at(0.5), None)));
    send(&mut d, PlatformInput::MouseDown(down(at(0.5))));
    let middle = first_seen(&mut d).1 / 20.;
    assert!((480. ..530.).contains(&middle), "{middle}");
    // Held, it follows the pointer away from the bar, and to the very end.
    let far = point(at(0.).x - px(300.), rail.top() - px(50.));
    send(&mut d, PlatformInput::MouseMove(moved(far, Some(MouseButton::Left))));
    assert_eq!(first_seen(&mut d).1, 0.);
    let up = MouseUpEvent { position: far, button: MouseButton::Left, ..Default::default() };
    send(&mut d, PlatformInput::MouseUp(up));
    assert_eq!(d.with(|b, _, _| b.held), None);
    send(&mut d, PlatformInput::MouseMove(moved(at(0.9), None)));
    assert_eq!(first_seen(&mut d).1, 0., "let go, it stays");
    // A quick hand has let go before the next picture is drawn.
    d.press("ctrl-end");
    d.act(|w, cx| {
        for e in [
            PlatformInput::MouseDown(down(at(0.99))),
            PlatformInput::MouseMove(moved(far, Some(MouseButton::Left))),
            PlatformInput::MouseUp(MouseUpEvent { position: far, button: MouseButton::Left, ..Default::default() }),
        ] {
            _ = w.dispatch_event(e, cx);
        }
    });
    assert_eq!((first_seen(&mut d).1, d.with(|b, _, _| b.held)), (0., None));
}

#[test]
fn a_stretch_of_the_graph_chooses_the_lines() {
    let mut d = Desk::new();
    d.press("l j j enter");
    let all = d.with(|b, _, _| b.shown.len());
    d.with(|b, _, cx| {
        let from = b.lines[b.shown[2]].at;
        let to = b.lines[b.shown[5]].at;
        b.set_span(Some((from, to)), cx);
        assert_eq!(b.shown.len(), 4);
    });
    d.press("escape");
    assert_eq!(d.with(|b, _, _| (b.span, b.shown.len(), b.drawer)), (None, all, true), "the container stays open");
    d.press("[");
    let first = d.with(|b, _, _| b.span).unwrap();
    d.press("[");
    assert_eq!(d.with(|b, _, _| b.span).unwrap().1, first.0, "the one before it");
    d.press("] ]");
    assert_eq!(d.with(|b, _, _| b.span), None, "after the latest there is only now");
}

#[test]
fn a_project_stops_and_can_be_started_again() {
    let mut d = Desk::new();
    d.press("s");
    assert_eq!(d.with(|b, _, _| b.site().projects.iter().find(|p| p.name == "bakery").unwrap().up()), 0);
    assert_eq!(d.project(), "bakery", "it stays chosen");
    let notice = d.with(|b, _, _| b.notice.clone()).unwrap();
    assert_eq!((notice.text.as_str(), notice.trouble), ("Stopped bakery", false));
    d.press("u");
    assert_eq!(d.with(|b, _, _| b.site().current().unwrap().up()), 5);
    assert!(d.with(|b, _, _| b.notice.is_none() && b.site().doing.is_empty()));
    // One container, by its own keys.
    d.press("l j p");
    let state = |d: &mut Desk| d.with(|b, _, _| b.site().current().unwrap().boxes[b.row().unwrap()].state);
    assert_eq!(state(&mut d), State::Paused);
    d.press("s");
    assert_eq!(state(&mut d), State::Running);
    d.press("s");
    assert_eq!((state(&mut d), d.with(|b, _, _| b.site().current().unwrap().up())), (State::Stopped, 4));
}

#[test]
fn on_another_computer_a_whole_project_stops_only_after_a_question() {
    let mut d = Desk::new();
    d.press("m s");
    let up = |d: &mut Desk| d.with(|b, _, _| b.site().current().unwrap().up());
    assert_eq!(d.with(|b, _, _| b.ask.as_ref().unwrap().title.clone()), "Stop library on attic?");
    d.press("j enter");
    assert_eq!(
        (d.project().as_str(), up(&mut d)),
        ("library", 3),
        "nothing else hears the keys, and Enter is no answer"
    );
    d.press("n");
    assert!(d.with(|b, _, _| b.ask.is_none()));
    assert_eq!(up(&mut d), 3);
    d.press("s y");
    assert_eq!(up(&mut d), 0);
    // One container there does not have to be asked for.
    d.press("s l s");
    assert_eq!((d.with(|b, _, _| b.ask.is_none()), up(&mut d)), (true, 2));
}

#[test]
fn deleting_always_asks_and_escape_is_no() {
    let mut d = Desk::new();
    d.press("l j d");
    let (title, mind) = d.with(|b, _, _| b.ask.as_ref().map(|a| (a.title.clone(), a.mind.clone())).unwrap());
    assert_eq!(title, "Delete mongodb?");
    assert!(mind.unwrap().contains("running"));
    d.press("escape");
    assert_eq!(d.with(|b, _, _| (b.ask.is_none(), b.site().current().unwrap().boxes.len())), (true, 5));
    d.press("d y");
    assert_eq!(d.with(|b, _, _| b.site().current().unwrap().boxes.len()), 4);
    d.press("h d");
    d.click("ask-yes");
    assert_eq!(d.project(), "printer", "the project is gone, and another one is chosen");
}

#[test]
fn what_went_wrong_is_said_and_who_only_waited_is_counted() {
    let mut d = Desk::new();
    d.with(|b, _, cx| {
        b.demo_pace = std::time::Duration::from_secs(3600);
        b.want(0, What::Restart, Of::Project("bakery".into()), cx);
        let job = b.last_job;
        let step = |b: &mut Berth, s, cx: &mut gpui_kit::Context<Berth>| b.hear(vec![Wire::Step(job, s)], cx);
        step(b, Step::Phase("bakery/web".into(), Phase::Waits("bakery/postgres".into())), cx);
        let web = b.site().current().unwrap().boxes[2].clone();
        assert_eq!(b.state_words(&web, 0).0, "waits for postgres");
        // It is not begun twice.
        b.want(0, What::Stop, Of::Project("bakery".into()), cx);
        assert_eq!(b.last_job, job);
        step(
            b,
            Step::Failed("bakery/postgres".into(), "listen tcp 0.0.0.0:5432: bind: address already in use".into()),
            cx,
        );
        step(b, Step::Failed("bakery/web".into(), String::new()), cx);
        step(b, Step::Over, cx);
        let n = b.notice.clone().unwrap();
        assert_eq!(n.text, "postgres could not be restarted");
        assert_eq!(n.more, "port 5432 is taken by another program. 1 more needs it");
        assert!(n.trouble && b.site().doing.is_empty());
    });
}

#[test]
fn volumes_in_use_cannot_be_chosen_and_the_rest_go_after_a_question() {
    let mut d = Desk::new();
    d.press("3");
    assert_eq!(d.with(|b, _, _| b.page), Page::Store(Kind::Volumes));
    let rows = d.with(|b, _, cx| b.shelf(Kind::Volumes, cx));
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[0].name, "greenhouse_models", "the largest first");
    d.press("d");
    assert!(d.with(|b, _, _| b.ask.is_none()), "nothing is chosen");
    d.press("space j j space");
    assert_eq!(d.with(|b, _, _| b.picked.len()), 2);
    // observatory's: stopped, but its container is there.
    let kept = rows.iter().position(|r| r.name == "observatory_pgdata").unwrap();
    d.with(|b, _, cx| {
        b.shelf_at = kept;
        b.pick_this(cx);
        assert_eq!(b.picked.len(), 2);
    });
    d.press("c");
    assert_eq!(d.with(|b, _, _| b.notice.clone().unwrap().text), "Saved 2 copies");
    d.press("d");
    let ask = d.with(|b, _, _| b.ask.clone()).unwrap();
    assert_eq!(ask.title, "Delete these 2 volumes?");
    assert!(ask.mind.unwrap().starts_with("One of them may hold a database"));
    d.press("y");
    assert_eq!(d.with(|b, _, cx| (b.shelf(Kind::Volumes, cx).len(), b.picked.len())), (6, 0));
    d.press("/");
    d.act(|w, cx| w.input("photo", cx));
    assert_eq!(d.with(|b, _, cx| b.shelf(Kind::Volumes, cx).len()), 1);
    d.press("escape escape");
    assert_eq!(d.with(|b, _, _| b.page), Page::Projects);
}

#[test]
fn all_nameless_images_are_chosen_at_once() {
    let mut d = Desk::new();
    d.press("2");
    d.click("pick-nameless");
    assert_eq!(d.with(|b, _, _| b.picked.len()), 3);
    d.click("delete-picked");
    d.press("y");
    assert!(d.with(|b, _, cx| b.shelf(Kind::Images, cx).iter().all(|r| r.names[0] != r.id)));
    d.press("m");
    assert!(d.with(|b, _, cx| !b.shelf(Kind::Images, cx).is_empty()), "the other computer's are read too");
}

#[test]
fn a_project_is_made_anew_only_after_its_images_came_and_a_question() {
    let mut d = Desk::new();
    let behind = |d: &mut Desk| d.with(|b, _, _| b.site().behind(b.site().current().unwrap()).len());
    let said = |d: &mut Desk| d.with(|b, _, _| b.notice.clone().unwrap());
    d.press("n");
    assert_eq!(said(&mut d).text, "Fetched 2 images");
    assert_eq!(behind(&mut d), 2, "fetching changes no container");
    assert!(d.with(|b, _, _| b.ask.is_none()), "and asks nothing by itself: a key pressed then would answer it");
    d.press("u");
    let ask = d.with(|b, _, _| b.ask.clone()).unwrap();
    assert_eq!(ask.title, "Make bakery anew?");
    assert!(ask.more.starts_with("mongodb and postgres run older images. Compose makes all 5 anew"), "{}", ask.more);
    assert!(ask.mind.unwrap().starts_with("mongodb and postgres hold databases"));
    d.press("n");
    assert_eq!(behind(&mut d), 2, "no is no");
    d.click("project-anew");
    d.press("y");
    assert_eq!(behind(&mut d), 0);
    d.press("n");
    assert_eq!(said(&mut d).text, "bakery has the newest images");
    // All of the printer's are the newest from the start.
    d.press("j n");
    assert_eq!(said(&mut d).text, "printer has the newest images");
}

#[test]
fn the_page_of_images_looks_first_and_fetches_then() {
    let mut d = Desk::new();
    d.press("2 n");
    let said = |d: &mut Desk| d.with(|b, _, _| b.notice.clone().unwrap());
    assert_eq!(said(&mut d).text, "2 images have a newer one");
    assert_eq!(d.with(|b, _, _| (b.site().newer.len(), b.site().newest.len() > 5)), (2, false), "nothing came yet");
    d.click("newer-images");
    let n = said(&mut d);
    assert_eq!((n.text.as_str(), n.more.as_str()), ("Fetched 2 images", "bakery still runs the older"));
    assert!(d.with(|b, _, _| b.site().newer.is_empty()));
    // What was not fetched is told, and the rest is kept.
    d.with(|b, _, cx| {
        b.demo_pace = std::time::Duration::from_secs(3600);
        b.fetch(0, vec!["docker.io/library/cups:2.4".into(), "docker.io/library/no:1".into()], None, cx);
        let nth = b.last_fetch;
        b.fetch(0, vec!["docker.io/library/redis:8".into()], None, cx);
        assert_eq!((b.last_fetch, b.fetch.is_some()), (nth, true), "one at a time");
        let far = Far { done: 5 << 20, of: 40 << 20, bytes: true };
        b.hear(vec![Wire::Fetch(nth, Word::At(1, far))], cx);
        let failed = vec![("docker.io/library/no:1".into(), "manifest unknown: manifest unknown".into())];
        b.hear(vec![Wire::Fetch(nth, Word::Fetched(Fetched { failed, ..Fetched::default() }))], cx);
        let n = b.notice.clone().unwrap();
        assert_eq!((n.text.as_str(), n.trouble), ("no:1 could not be fetched", true));
        assert_eq!(n.more, "the registry has no image of that name");
        assert!(b.site().newest.len() > 5, "what is known stays, when the list could not be read");
        b.fetch(0, vec!["docker.io/library/redis:8".into()], None, cx);
    });
    d.click("fetch-stop");
    assert_eq!(
        d.with(|b, _, _| (b.fetch.is_none(), b.notice.clone().unwrap().text)),
        (true, "Stopped fetching".into())
    );
}

#[test]
fn an_image_is_fetched_by_its_name() {
    let mut d = Desk::new();
    d.press("a");
    assert_eq!(d.with(|b, _, _| b.page), Page::Store(Kind::Images));
    let items = |d: &mut Desk| {
        d.with(|b, _, _| b.finder.as_ref().unwrap().items.iter().map(|i| i.name.to_string()).collect::<Vec<_>>())
    };
    assert!(items(&mut d).contains(&"Fetch mongo:9.0".to_owned()), "those that are here are offered");
    d.act(|w, cx| w.input("caddy:2", cx));
    assert_eq!(items(&mut d), ["Fetch caddy:2"]);
    let has = |d: &mut Desk, n: &str| {
        d.with(|b, _, cx| b.shelf(Kind::Images, cx).iter().any(|r| r.names.contains(&n.to_owned())))
    };
    assert!(!has(&mut d, "docker.io/library/caddy:2"));
    d.press("enter");
    assert!(d.with(|b, _, _| b.finder.is_none()) && has(&mut d, "docker.io/library/caddy:2"));
    d.press("a");
    d.act(|w, cx| w.input("not a name", cx));
    assert!(items(&mut d).is_empty());
    // It was opened before they were read: they are offered as soon as they are.
    d.press("escape 1");
    let read = d.with(|b, _, _| b.sites[0].stores.take());
    d.with(|b, w, cx| b.go(crate::finder::Go::Get, w, cx));
    d.with(|b, _, _| b.sites[0].stores = None);
    d.with(|b, _, cx| b.images_came(cx));
    assert!(items(&mut d).is_empty());
    d.with(|b, _, _| b.sites[0].stores = read);
    d.with(|b, _, cx| b.images_came(cx));
    assert!(items(&mut d).contains(&"Fetch mongo:9.0".to_owned()));
}

#[test]
fn an_image_is_run() {
    let mut d = Desk::new();
    let said = |d: &mut Desk| d.with(|b, _, _| b.notice.clone().map(|n| n.text).unwrap_or_default());
    let trouble = |d: &mut Desk| d.with(|b, _, _| b.run.as_ref().unwrap().trouble.clone().unwrap_or_default());
    let fields = |d: &mut Desk| {
        d.with(|b, _, cx| {
            let r = b.run.as_ref().unwrap();
            let lines = [&r.ports, &r.places, &r.vars].map(|t| t.read(cx).value().to_string());
            (r.name.read(cx).value().to_string(), lines)
        })
    };
    let choose = |d: &mut Desk, name: &str| {
        d.with(|b, _, cx| {
            b.shelf_at = b.shelf(Kind::Images, cx).iter().position(|r| r.names.contains(&name.to_owned())).unwrap();
        });
    };
    d.press("2");
    choose(&mut d, "docker.io/library/mongo:9.0");
    d.press("r");
    // The name and the port of the one that runs are not taken again, and its port is not opened to all.
    let (name, [ports, places, _]) = fields(&mut d);
    assert_eq!((name.as_str(), ports.as_str()), ("mongo", "127.0.0.1:27018:27017"));
    assert_eq!(places, "mongo-configdb:/data/configdb\nmongo-db:/data/db");
    // Letters are written, Tab goes on to the next field, and nothing of the list's happens.
    d.press("end 2 tab");
    d.act(|w, cx| w.press("secondary-a", cx));
    d.act(|w, cx| w.input("27017:27017", cx));
    d.press("tab tab");
    d.act(|w, cx| w.input("TZ", cx));
    d.press("ctrl-enter");
    assert_eq!(trouble(&mut d), "Line 1 of the variables: write it as NAME=value");
    d.act(|w, cx| w.input("=UTC", cx));
    assert_eq!(trouble(&mut d), "", "it may be right now");
    d.press("ctrl-enter");
    assert_eq!(trouble(&mut d), "port 27017 is taken by another program");
    d.press("shift-tab shift-tab");
    d.act(|w, cx| w.press("secondary-a", cx));
    d.act(|w, cx| w.input("127.0.0.1:27019:27017", cx));
    // The window may go into the tray meanwhile.
    d.with(|b, window, cx| {
        b.goes_away(cx);
        b.comes_back(window, cx);
    });
    let (name, [ports, _, vars]) = fields(&mut d);
    assert_eq!([name.as_str(), &ports, &vars], ["mongo2", "127.0.0.1:27019:27017", "TZ=UTC"]);
    d.press("escape");
    assert!(trouble(&mut d).contains("Esc once more"));
    d.press("ctrl-enter");
    assert_eq!(said(&mut d), "mongo2 runs");
    let open = d.with(|b, _, _| {
        let c = &b.site().current().unwrap().boxes[b.row().unwrap()];
        (c.name.clone(), b.page, b.drawer, b.tab, b.run.is_none())
    });
    assert_eq!(open, ("mongo2".into(), Page::Projects, true, Tab::Logs, true), "one sees it run");
    d.press("d");
    assert!(d.with(|b, _, _| b.ask.is_some()), "and the keys are the list's again");
    d.press("n 2");
    choose(&mut d, "docker.io/library/node:22");
    d.press("r escape");
    assert!(d.with(|b, _, _| b.run.is_none()), "nothing was written, so nothing is lost");
    let at = d.with(|b, _, _| b.shelf_at);
    d.act(|w, cx| w.click(gpui_kit::SharedString::from(format!("run-image-{at}")), cx));
    d.click("run-no");
    assert!(d.with(|b, _, _| b.run.is_none() && b.picked.is_empty()));
    // One that was just fetched is offered.
    d.with(|b, w, cx| b.go(Go::Fetch("docker.io/library/caddy:2".into()), w, cx));
    d.press("u");
    let (name, [ports, ..]) = fields(&mut d);
    assert_eq!((name.as_str(), ports.as_str()), ("caddy", "127.0.0.1:8080:80"));
    d.press("escape ctrl-p");
    d.act(|w, cx| w.input("run cad", cx));
    d.press("enter");
    assert!(d.with(|b, _, _| b.run.is_some()));
}

#[test]
fn a_container_that_ends_at_once_says_so() {
    let mut d = Desk::new();
    let id = d.with(|b, _, _| b.site().current().unwrap().boxes[0].id.clone());
    for (code, trouble) in [(0, false), (127, true)] {
        let id = id.clone();
        d.with(move |b, _, cx| b.hear(vec![Wire::EndedAtOnce(String::new(), id, code)], cx));
        let n = d.with(|b, _, _| b.notice.clone().unwrap());
        assert_eq!((n.trouble, n.offer.is_some(), n.text.starts_with("keycloak")), (trouble, true, true));
    }
}

#[test]
fn an_image_is_built_and_what_runs_the_older_is_made_anew() {
    let mut d = Desk::new();
    let items = |d: &mut Desk| {
        d.with(|b, _, _| b.finder.as_ref().unwrap().items.iter().map(|i| i.name.to_string()).collect::<Vec<_>>())
    };
    d.press("b");
    assert_eq!(items(&mut d)[..2], ["Build bakery", "Build docs"], "those of the projects are first");
    d.act(|w, cx| w.input("~/other/thing", cx));
    assert_eq!(items(&mut d), ["Build thing"], "a folder that berth does not know");
    d.press("escape b enter");
    let written = |d: &mut Desk| {
        d.with(|b, _, cx| {
            let b = b.build.as_ref().unwrap();
            [&b.image, &b.folder].map(|t| t.read(cx).value().to_string())
        })
    };
    assert_eq!(written(&mut d), ["bakery:latest", "~/src/bakery"]);
    d.act(|w, cx| w.press("secondary-a", cx));
    d.act(|w, cx| w.input("Bakery", cx));
    d.press("ctrl-enter");
    assert!(d.with(|b, _, _| b.build.as_ref().unwrap().trouble.clone().unwrap().contains("small letters")));
    d.act(|w, cx| w.press("secondary-a", cx));
    d.act(|w, cx| w.input("bakery", cx));
    d.press("ctrl-enter");
    let n = d.with(|b, _, _| b.notice.clone().unwrap());
    assert_eq!((n.text.as_str(), n.more.as_str()), ("Built bakery:latest", "bakery still runs the older"));
    assert_eq!(n.offer.unwrap().1, Go::Anew(0, "bakery".into()));
    d.press("u");
    assert!(d.with(|b, _, _| b.ask.is_some()), "that needs an answer");
    d.press("n");
    // One that fails keeps its sheet, and what it said.
    d.with(|b, _, _| b.demo_pace = std::time::Duration::from_secs(3600));
    d.press("b enter ctrl-enter");
    let fail = |b: &mut crate::app::Berth, cx: &mut gpui_kit::Context<crate::app::Berth>| {
        let n = b.last_build;
        let said = vec!["STEP 3/8: RUN make".to_owned(), "make: *** no rule".into()];
        b.hear(vec![Wire::Building(n, said), Wire::Built(n, Err("RUN make ended with error 2".into()))], cx);
    };
    d.press("escape");
    assert!(d.with(|b, _, _| b.building_apart()), "it goes on without its sheet");
    d.with(|b, window, cx| {
        b.goes_away(cx);
        b.comes_back(window, cx);
    });
    d.click("build");
    assert!(d.with(|b, _, _| b.sheet()));
    d.press("escape");
    d.with(|b, _, cx| fail(b, cx));
    let n = d.with(|b, _, _| b.notice.clone().unwrap());
    assert_eq!((n.text.as_str(), n.trouble), ("bakery:latest could not be built", true));
    d.press("u");
    let left = d.with(|b, _, _| b.build.as_ref().map(|b| (b.open, b.trouble.clone(), b.lines.len())).unwrap());
    assert!(left.0 && left.1.unwrap().contains("error 2") && left.2 >= 2);
    d.click("build-yes");
    d.click("build-end");
    assert_eq!(d.with(|b, _, _| b.build.as_ref().unwrap().trouble.clone().unwrap()), "It was stopped");
    d.press("escape");
    assert!(d.with(|b, _, _| b.build.is_none()));
    d.press("j");
    assert_eq!(d.project(), "printer", "the keys are the list's again");
}

#[test]
fn a_unit_is_shown_and_changed() {
    let mut d = Desk::new();
    let said = |d: &mut Desk| d.with(|b, _, _| b.notice.clone().map(|n| n.text).unwrap_or_default());
    let typed = |d: &mut Desk, t: &str| {
        let t = t.to_owned();
        d.with(move |b, window, cx| {
            b.edit.as_ref().unwrap().text.clone().update(cx, |x, cx| x.set_value(t.clone(), window, cx));
        });
    };
    let text = |d: &mut Desk| d.with(|b, _, cx| b.edit.as_ref().unwrap().text.read(cx).value().to_string());
    // Of bakery compose has the say.
    d.press("l enter tab tab e");
    assert!(d.with(|b, _, _| b.tab == crate::app::Tab::Logs && b.edit.is_none()));
    assert_eq!(said(&mut d), "keycloak has no unit file");
    d.press("escape h j l enter tab tab");
    assert!(d.with(|b, _, _| b.tab == crate::app::Tab::Unit), "printer belongs to systemd");
    d.press("e");
    let was = text(&mut d);
    assert!(was.contains("ADMIN_PASSWORD=only-for-the-demo"), "to change it one has to see it");
    // Its letters are written now, and do nothing else.
    d.press("s");
    assert!(d.with(|b, _, _| b.jobs.is_empty()));
    typed(&mut d, &was.replace("Image=", "Imgae="));
    d.press("ctrl-s");
    assert!(d.with(|b, _, _| b.edit.as_ref().unwrap().trouble.clone().unwrap().contains("No Image")));
    d.press("escape");
    assert!(d.with(|b, _, _| b.edit.is_some()), "one Esc does not throw it away");
    d.press("escape");
    assert!(d.with(|b, _, _| b.edit.is_none()));
    d.press("e");
    assert_eq!(text(&mut d), was);
    typed(&mut d, &was.replace("TZ=UTC", "TZ=Asia/Tokyo"));
    // The window may go into the tray meanwhile.
    d.with(|b, window, cx| {
        b.goes_away(cx);
        b.comes_back(window, cx);
    });
    d.press("ctrl-s");
    assert_eq!(said(&mut d), "Saved printer.container");
    let offer = d.with(|b, _, _| b.notice.clone().unwrap().offer.unwrap().0.to_string());
    assert_eq!(offer, "Restart printer");
    d.press("e");
    assert!(text(&mut d).contains("Asia/Tokyo"));
    d.press("escape");
    assert!(d.with(|b, _, _| b.edit.is_none()), "nothing was changed");
    d.press("d");
    assert_eq!(said(&mut d), "printer belongs to systemd");
    assert!(d.with(|b, _, _| b.ask.is_none()));
}

#[test]
fn what_systemd_stopped_is_still_there() {
    let mut d = Desk::new();
    d.press("j l");
    let news = |b: &crate::app::Berth, but: &[&str], id: &str| {
        let crate::machine::News::Listing { mut all, empty } =
            crate::demo::listing(&b.site().key, false, 2_000_000_000)
        else {
            unreachable!()
        };
        all.retain(|c| !but.contains(&c.name.as_str()));
        for c in all.iter_mut().filter(|c| c.name == "printer") {
            c.id = id.into();
        }
        Wire::News(b.site().key.clone(), crate::machine::News::Listing { all, empty })
    };
    let printer = |d: &mut Desk| {
        d.with(|b, _, _| {
            let p = b.site().current().unwrap();
            let c = p.boxes.iter().find(|c| c.name == "printer").unwrap();
            (p.boxes.len(), c.id.clone(), c.up(), b.site().row.clone().unwrap() == c.id)
        })
    };
    let before = printer(&mut d);
    assert_eq!((before.0, before.2, before.3), (2, true, true));
    // Podman has no such container any more.
    d.with(|b, _, cx| {
        let n = news(b, &["printer"], "");
        b.hear(vec![n], cx);
    });
    assert_eq!(printer(&mut d), (2, "unit:printer.service".into(), false, true));
    // Stopped by its unit, it takes with it what needs it, and both are offered to be started again.
    d.with(|b, _, cx| {
        let n = news(b, &[], "again");
        b.hear(vec![n], cx);
        b.want(0, crate::act::What::Stop, crate::doing::Of::Box("printer/printer-queue".into()), cx);
    });
    assert_eq!(d.with(|b, _, _| b.notice.clone().unwrap().more), "", "the demo's others go on");
    // Its new one is another to Podman, and the same to whoever looks at it.
    d.with(|b, _, cx| {
        let n = news(b, &[], "new");
        b.hear(vec![n], cx);
        assert_eq!(b.site().now_called(&before.1), "new");
    });
    assert_eq!(printer(&mut d), (2, "new".into(), true, true));
    d.with(|b, _, cx| {
        let n = news(b, &["printer"], "");
        b.hear(vec![n], cx);
        assert_eq!(b.site().now_called("new"), "unit:printer.service");
    });
}

#[test]
fn the_finder_does_things_and_the_menu_lists_them() {
    let mut d = Desk::new();
    d.press("ctrl-p");
    d.act(|w, cx| w.input("re bak", cx));
    let names =
        d.with(|b, _, _| b.finder.as_ref().unwrap().items.iter().map(|i| i.name.to_string()).collect::<Vec<_>>());
    assert_eq!(names[0], "Restart bakery", "{names:?}");
    d.press("escape ctrl-p");
    d.act(|w, cx| w.input("bakery", cx));
    let first = d.with(|b, _, _| b.finder.as_ref().unwrap().items[0].go.clone());
    assert_eq!(first, Go::Project(0, "bakery".into()), "a name alone goes there, and does nothing");
    d.press("escape .");
    let names =
        d.with(|b, _, _| b.finder.as_ref().unwrap().items.iter().map(|i| i.name.to_string()).collect::<Vec<_>>());
    assert_eq!(
        names,
        [
            "Restart bakery",
            "Stop bakery",
            "Update bakery",
            "Open the folder of bakery",
            "Compose up bakery",
            "Delete bakery"
        ]
    );
    d.act(|w, cx| w.input("stop", cx));
    d.press("enter");
    assert_eq!(d.with(|b, _, _| b.site().projects.iter().filter(|p| p.live()).count()), 1);
}

#[test]
fn every_key_that_is_listed_is_bound_and_every_button_can_be_pressed() {
    let mut d = Desk::new();
    d.click("project-more");
    assert!(d.with(|b, _, _| b.finder.is_some()));
    d.press("escape");
    d.click("project-Stop");
    assert_eq!(d.with(|b, _, _| b.site().current().unwrap().up()), 0);
    d.click("notice-offer");
    assert_eq!(d.with(|b, _, _| b.site().current().unwrap().up()), 5);
    d.press("l j j");
    d.click("row-stop");
    assert_eq!(d.with(|b, _, _| b.site().current().unwrap().up()), 4);
    d.click("notice-close");
    d.press("enter");
    d.click("open-Start");
    assert_eq!(d.with(|b, _, _| b.site().current().unwrap().up()), 5);
    d.click("open-shell");
    assert!(d.with(|b, _, _| b.notice.clone()).unwrap().text.contains("demo"));
    d.click("tab-Settings");
    d.click("reveal");
    assert!(d.with(|b, _, _| !b.reveal.is_empty()));
    d.click("open-close");
    assert!(d.with(|b, _, _| !b.drawer));
    d.click("page-Images");
    assert_eq!(d.with(|b, _, _| b.page), Page::Store(Kind::Images));
}

#[test]
fn text_grows_and_shrinks_by_key() {
    let mut d = Desk::new();
    let text = |d: &mut Desk| d.with(|b, _, _| b.prefs.text);
    d.press("ctrl-= ctrl-+");
    assert_eq!(text(&mut d), 125);
    d.press("ctrl-+ ctrl-+");
    assert_eq!(text(&mut d), 150, "no larger");
    assert_eq!(d.with(|b, _, _| b.notice.clone()).unwrap().more, "It does not get larger");
    d.press("ctrl-0");
    assert_eq!(text(&mut d), 100);
    // While something is written, too: these are no letters.
    d.press("/ ctrl-- ctrl-- ctrl--");
    assert_eq!(text(&mut d), 80);
    d.press("ctrl-0");
}

#[test]
fn ctrl_f_searches_all_settings_and_the_rows_work_there() {
    let mut d = Desk::new();
    let typed = |d: &mut Desk| d.with(|b, _, cx| b.settings_box.read(cx).value().to_string());
    d.press("ctrl-,");
    d.act(|w, cx| w.input("movement", cx));
    assert_eq!(typed(&mut d), "movement", "the cursor is there from the start");
    let was = d.with(|b, _, _| b.prefs.motion);
    d.click("motion");
    assert_ne!(d.with(|b, _, _| b.prefs.motion), was, "the switch works among what was found");
    for (words, n) in
        [("text size", 2), ("size text", 2), ("no such thing", 0), ("attic", 2), ("zoom", 1), ("delete", 1)]
    {
        d.with(|b, window, cx| b.settings_box.update(cx, |t, cx| t.set_value(words, window, cx)));
        d.with(|_, _, cx| cx.notify());
        assert_eq!(d.with(|b, _, _| b.settings_found), n, "{words}");
    }
    // It stays there after a click, a section, the finder and Escape.
    let there = |d: &mut Desk| d.with(|b, window, cx| b.settings_box.focus_handle(cx).is_focused(window));
    assert!(there(&mut d));
    d.press("escape");
    assert_eq!((typed(&mut d).as_str(), d.with(|b, _, _| b.settings.is_some()), there(&mut d)), ("", true, true));
    d.click("section-Keys");
    assert!(there(&mut d));
    d.press("ctrl-p escape");
    assert!(there(&mut d));
    let at = d.with(|b, _, _| b.settings_scroll.offset().y);
    d.press("pagedown");
    assert!(d.with(|b, _, _| b.settings_scroll.offset().y) < at, "and the page still turns");
    // Nothing is written: one Escape closes them, and the letters are keys again.
    d.press("escape");
    assert!(d.with(|b, _, _| b.settings.is_none()));
    d.press("j");
    assert_eq!(d.project(), "printer");
    d.press("ctrl-, ctrl-, k ctrl-,");
    assert_eq!(d.project(), "bakery");
    d.click("settings-close");
    d.press("j");
    assert_eq!(d.project(), "printer");
}

/// What a berth may use, invented: no picture tells of the computer it was drawn on.
fn uses(b: &mut Berth) {
    let now = jiff::Timestamp::now().as_millisecond();
    let wave = |i: i64| ((i * 37 % 17) as f64 / 17.).powi(3);
    b.own.card = Some(("Example Graphics 100".into(), "Example driver 1.0".into(), false));
    let ms = |m: f64| std::time::Duration::from_secs_f64(m / 1000.);
    let _ = own::BEGUN.set(std::time::Instant::now().checked_sub(ms(1.9e6)).unwrap());
    let _ = own::FIRST.set(ms(120.));
    let mut cpu = 9.;
    for i in 0..=150 {
        cpu += 2. * (0.004 + 0.011 * wave(i));
        b.own.answers = Some(own::Answers {
            last: ms(7. + 9. * wave(i * 3)),
            most: ms(17.),
            slowest: ms(41.),
            draw: ms(3.4),
            drawn: 2140,
        });
        let engine = own::Engine { busy: (cpu * 4e8) as u64, of: None, many: 1 };
        b.own.take(own::Look {
            at: now - (150 - i) * 2000,
            cpu: std::time::Duration::from_secs_f64(cpu),
            memory: (118 << 20) + ((i as u64 * 60) << 10),
            most: 131 << 20,
            shared: 62 << 20,
            threads: 28,
            files: 45,
            card: Some(own::Card {
                driver: "example".into(),
                memory: 3 << 20,
                engines: [("gfx".to_owned(), engine)].into(),
            }),
            ssh: 1,
            ssh_memory: 9 << 20,
            ..Default::default()
        });
    }
    b.own.pings = [(String::new(), Some(ms(0.6))), ("attic".to_owned(), Some(ms(14.)))].into();
}

#[test]
fn berth_tells_what_it_uses_itself() {
    let mut d = Desk::new();
    let watched = |d: &mut Desk| d.with(|b, _, _| b.own.watched);
    d.press("ctrl-,");
    assert!(!watched(&mut d), "seldom, while nobody looks");
    d.click("section-Usage");
    assert!(watched(&mut d));
    // Nothing is known yet, and it can be drawn.
    d.with(|b, _, cx| {
        uses(b);
        cx.notify();
    });
    let (cpu, card) = d.with(|b, _, _| b.own.share.map(|s| (s.cpu, s.card.unwrap()))).unwrap();
    assert!((0.3..1.6).contains(&cpu) && card < cpu, "{cpu} {card}");
    assert!(d.with(|b, _, _| b.own.past.len()) >= 150);
    let answers = d.with(|b, _, _| b.own.answers);
    assert!(answers.is_none_or(|a| a.last <= a.slowest), "{answers:?}");
    // The search finds it, and it is read often there too.
    d.click("section-Keys");
    assert!(!watched(&mut d));
    d.act(|w, cx| w.input("gpu", cx));
    assert!(watched(&mut d));
    assert_eq!(d.with(|b, _, _| b.settings_found), 3, "the figures, the card, and thanks to GPUI");
    d.press("escape escape");
    assert!(!watched(&mut d));
}

#[test]
fn the_tray_is_told_in_short() {
    let mut d = Desk::new();
    assert_eq!(d.with(|b, _, _| b.in_short().join(", ")), "This laptop: 7/11, attic: 5/5");
    d.with(|b, _, cx| b.hear(vec![Wire::News("attic".into(), News::Lost("gone".into()))], cx));
    assert_eq!(d.with(|b, _, _| b.in_short()[1].clone()), "attic: not connected");
}

#[test]
fn ctrl_f_searches_what_is_on_screen() {
    let mut d = Desk::new();
    d.press("ctrl-f");
    d.act(|w, cx| w.input("warning", cx));
    assert_eq!(d.with(|b, _, _| b.query.clone()), "warning");
    d.press("escape 3 ctrl-f");
    d.act(|w, cx| w.input("photo", cx));
    assert_eq!(d.with(|b, _, cx| b.shelf(Kind::Volumes, cx).len()), 1);
    d.press("escape 1 l j j enter tab ctrl-f");
    d.act(|w, cx| w.input("log_level", cx));
    assert_eq!(d.with(|b, _, cx| b.detail_box.read(cx).value().to_string()), "log_level");
    d.press("escape escape");
    assert!(d.with(|b, _, _| !b.drawer));
}

#[test]
fn what_lies_beyond_the_deck_can_be_shown() {
    let mut d = Desk::empty(940., 600.);
    d.with(|b, _, cx| b.demo(45, cx));
    d.press("ctrl-= ctrl-= ctrl-=");
    assert_eq!((d.project().as_str(), d.with(|b, _, _| b.slide)), ("bakery", 0.));
    d.click("deck-more");
    let far = d.with(|b, _, _| b.slide);
    assert!(far > 0.);
    // The button slides on until there is no more, and then back.
    for _ in 0..3 {
        d.click("deck-more");
        if d.with(|b, _, _| b.slide) == 0. {
            break;
        }
    }
    assert_eq!(d.with(|b, _, _| b.slide), 0.);
    // What is chosen comes into view by itself, and so in the folded deck.
    d.press("j j");
    assert!(d.with(|b, _, _| b.slide) > 0.);
    d.press("g g");
    assert_eq!(d.with(|b, _, _| b.slide), 0.);
    d.press("j j l enter");
    assert!(d.with(|b, _, _| b.drawer && b.slide > 0.));
    d.press("escape h g g");
    // Two fingers: along the deck, or down as a plain wheel does.
    for delta in [point(px(-60.), px(4.)), point(px(0.), px(-60.))] {
        let at = d.with(|b, _, _| b.slide);
        d.act(|w, cx| {
            let e = ScrollEvent {
                position: point(px(200.), px(120.)),
                delta: ScrollDelta::Pixels(delta),
                ..Default::default()
            };
            w.dispatch_event(PlatformInput::Scroll(e), cx);
        });
        assert!(d.with(|b, _, _| b.slide) > at, "{delta:?}");
    }
    d.press("ctrl-0");
    assert_eq!(d.with(|b, _, _| b.slide), 0., "with room for all there is nowhere to slide");
}

#[test]
fn known_sizes_stay_until_new_ones_come() {
    let mut d = Desk::new();
    d.press("3");
    d.with(|b, _, cx| {
        let mut new = demo::stores("");
        let first = new.volumes.remove(0).name;
        new.disk = None;
        new.volumes.iter_mut().for_each(|v| v.size = None);
        b.hear(vec![Wire::Stores(String::new(), Ok(new))], cx);
        let rows = b.shelf(Kind::Volumes, cx);
        assert!(rows.len() == 7 && rows.iter().all(|r| r.size.is_some() && r.name != first));
    });
}

#[test]
fn news_that_changes_nothing_draws_nothing() {
    let mut d = Desk::empty(1000., 700.);
    let drawn = std::rc::Rc::new(std::cell::Cell::new(0));
    let berth = d.berth.clone();
    let count = drawn.clone();
    let _watch = d.cx.update(|cx| cx.observe(&berth, move |_, _| count.set(count.get() + 1)));
    let here = |n| Wire::News(String::new(), n);
    d.with(|b, _, cx| {
        b.hear(
            vec![
                here(News::Found { home: String::new() }),
                here(demo::room("")),
                here(News::Listing { all: vec![], empty: vec![] }),
            ],
            cx,
        );
    });
    let was = drawn.get();
    assert!(was > 0);
    d.with(|b, _, cx| b.hear(vec![here(News::Figures(vec![])), here(demo::room(""))], cx));
    assert_eq!(drawn.get(), was);
}

#[test]
fn every_size_and_state_can_be_drawn() {
    for (w, h) in [(940., 600.), (1100., 700.), (2560., 1440.)] {
        let mut d = Desk::empty(w, h);
        d.act(|_, _| {});
        d.with(|b, _, cx| {
            b.demo(3, cx);
            for (i, state) in [State::Paused, State::Moving].into_iter().enumerate() {
                let News::Listing { mut all, empty } = demo::listing("", true, 0) else { unreachable!() };
                all[i].state = state;
                b.hear(vec![Wire::News(String::new(), News::Listing { all, empty })], cx);
            }
        });
        d.act(|_, _| {});
        d.press("l enter tab");
        d.press("tab [ escape escape 2 3 d space space j space d");
        d.press("escape escape escape 2 n a escape 1");
        d.with(|b, _, cx| {
            b.demo_pace = std::time::Duration::from_secs(3600);
            b.fetch(1, vec!["docker.io/library/a-very-long-name-of-an-image-that-goes-on:1".into()], None, cx);
        });
        for s in Section::ALL {
            d.with(|b, window, cx| b.open_settings(s, window, cx));
            d.act(|_, _| {});
        }
        d.press("escape ctrl-p");
    }
}

#[test]
#[ignore = "writes the two pictures of the README"]
fn for_the_readme() {
    let mut d = Desk::new();
    d.press("l j j");
    d.both("projects");
    d.press("enter");
    d.click("range-60");
    d.both("container");
}

#[test]
#[ignore = "writes pictures to design/now"]
fn pictures() {
    let mut d = Desk::new();
    d.press("l j j");
    d.shot("1-projects");
    d.press("m h");
    d.shot("2-other-computer");
    d.press("m ctrl-p");
    d.shot("3-commands");
    d.press("escape ctrl-,");
    d.shot("4-settings");
    d.with(|b, window, cx| b.open_settings(Section::Computers, window, cx));
    d.shot("5-computers");
    d.with(|b, _, cx| b.change(cx, |p| p.mode = Mode::Dark));
    d.press("escape");
    d.shot("6-dark");
    d.with(|b, _, cx| {
        let first = b.lines.back().map_or(0, |l| l.at);
        let all = (1..250).map(|i| demo::said(i, first + i as i64 * 1900));
        b.hear(all.map(|(who, s)| Wire::Said(b.reading, who, s)).collect(), cx);
        b.log_list.scroll_to_item_strict(120, gpui_kit::ScrollStrategy::Top);
    });
    d.act(|_, _| {});
    d.with(|b, _, cx| {
        let first = b.lines.back().map_or(0, |l| l.at);
        let all = (1..13).map(|i| demo::said(i, first + i as i64 * 1900));
        b.hear(all.map(|(who, s)| Wire::Said(b.reading, who, s)).collect(), cx);
    });
    d.shot("38-logs-scrolled");
    d.click("box-bakery-web-1");
    d.shot("41-logs-of-one");
    d.press("shift-k shift-k shift-k");
    d.shot("42-higher-logs");
    hint_of(&mut d, "row-shell");
    d.shot("43-hint");
    d.press("ctrl-b");
    d.shot("44-projects-folded");
    d.press("enter ctrl-shift-b");
    d.shot("45-both-folded");
    let mut many = Desk::new();
    many_boxes(&mut many);
    many.press("l enter ctrl-b ctrl-shift-b");
    many.shot("46-strip-of-many");
    d.press("ctrl-shift-b ctrl-b escape");
    d.press("0 escape");
    d.press("z");
    d.shot("39-logs-in-full-size");
    let mut small = Desk::empty(940., 600.);
    small.with(|b, _, cx| b.demo(45, cx));
    small.shot("7-small");
    small.press("l j j enter");
    small.shot("13-small-container");
    small.press("z");
    small.shot("40-small-logs-in-full-size");
    small.press("z escape 2");
    small.shot("37-small-images");
    small.press("r");
    small.shot("34-small-run");
    small.with(|b, _, cx| b.change(cx, |p| p.mode = Mode::Dark));
    small.with(|b, _, _| b.demo_pace = std::time::Duration::from_secs(3600));
    small.press("escape b enter ctrl-enter");
    small.with(|b, _, cx| {
        let all = demo::BUILDS[1..].iter().map(|l| (*l).to_owned()).collect();
        b.hear(vec![Wire::Building(b.last_build, all)], cx);
    });
    small.shot("35-small-building");

    let mut d = Desk::new();
    d.press("ctrl-, ctrl-f");
    d.act(|w, cx| w.input("colours", cx));
    d.shot("19-settings-search");
    d.press("escape escape l j j enter tab ctrl-f");
    d.act(|w, cx| w.input("data", cx));
    d.shot("20-container-search");

    let mut d = Desk::new();
    d.with(|b, window, cx| {
        uses(b);
        b.open_settings(Section::Usage, window, cx);
    });
    d.shot("22-usage");
    d.with(|b, _, _| b.settings_scroll.scroll_to_bottom());
    d.shot("23-usage-in-detail");

    let mut large = Desk::empty(1100., 700.);
    large.with(|b, _, cx| b.demo(45, cx));
    large.press("ctrl-= ctrl-= ctrl-=");
    large.with(|b, _, _| b.notice = None);
    large.shot("16-large");
    large.click("deck-more");
    large.shot("17-large-slid");
    large.press("l enter");
    large.shot("18-large-container");
    large.press("escape 2 r");
    large.shot("36-large-run");
    large.press("tab ctrl-f");
    large.shot("21-large-search");
    large.press("escape");
    large.press("ctrl-0");

    let mut d = Desk::new();
    d.with(|b, _, cx| b.change(cx, |p| p.mode = Mode::Dark));
    d.press("l j j enter");
    d.click("range-60");
    d.shot("8-container");
    d.press("tab");
    d.shot("9-container-settings");
    d.with(|b, _, cx| b.change(cx, |p| p.mode = Mode::Light));
    d.press("escape 3 space j space j j j space");
    d.shot("10-volumes");
    d.press("d");
    d.shot("11-question");
    d.press("n 2");
    d.click("pick-nameless");
    d.shot("12-images");
    d.press("1 h g g .");
    d.shot("14-menu");
    d.press("escape 2 n");
    d.shot("24-newer-images");
    d.press("a");
    d.act(|w, cx| w.input("po", cx));
    d.shot("26-get-an-image");
    d.press("escape 1 n u");
    d.shot("27-make-anew");
    d.press("n h j l enter tab");
    d.shot("28-unit");
    d.press("e");
    d.shot("29-unit-changed");
    d.press("escape escape h k");
    d.with(|b, _, cx| {
        b.demo_pace = std::time::Duration::from_secs(3600);
        b.fetch(0, vec!["docker.io/library/redis:8".into(), "docker.io/library/cups:2.4".into()], None, cx);
    });
    d.with(|b, _, cx| {
        let far = Far { done: 71 << 20, of: 112 << 20, bytes: true };
        b.hear(vec![Wire::Fetch(b.last_fetch, Word::At(0, far))], cx);
    });
    d.shot("25-fetching");
    d.with(|b, _, cx| {
        b.stop_fetching(cx);
        b.notice = None;
    });
    d.press("2");
    d.with(|b, _, cx| {
        b.shelf_at = b.shelf(Kind::Images, cx).iter().position(|r| r.name == "postgres:18-alpine").unwrap();
    });
    d.press("r tab end enter");
    d.act(|w, cx| w.input("8080:80", cx));
    d.press("tab end enter");
    d.act(|w, cx| w.input("~/src/bakery/seed:/seed:ro", cx));
    d.press("tab");
    d.act(|w, cx| w.input("POSTGRES_PASSWORD=only-for-the-demo\nPOSTGRES_DB=bakery\nTZ", cx));
    d.shot("30-run");
    d.press("escape escape b");
    d.shot("31-build-from");
    d.press("enter ctrl-enter");
    d.with(|b, _, cx| {
        let all = demo::BUILDS[1..13].iter().map(|l| (*l).to_owned()).collect();
        b.hear(vec![Wire::Building(b.last_build, all)], cx);
    });
    d.shot("32-building");
    d.press("escape");
    d.shot("33-building-apart");
    d.with(|b, _, cx| {
        b.stop_build(cx);
        b.notice = None;
        b.demo_pace = std::time::Duration::ZERO;
    });
    d.press("escape j j");
    d.with(|b, _, cx| {
        b.demo_pace = std::time::Duration::from_secs(3600);
        b.want(0, What::Start, Of::Project("observatory".into()), cx);
    });
    d.with(|b, _, cx| {
        let job = b.last_job;
        let step = |id: &str, p| Wire::Step(job, Step::Phase(format!("observatory/{id}"), p));
        b.demo_state.insert("observatory/catalogue".into(), State::Running);
        let ready = Phase::Ready(std::time::Duration::from_millis(1240), std::time::Instant::now());
        let all = [step("catalogue", ready), step("camera", Phase::Starting)];
        let wait = ["dome", "weather"].map(|n| step(n, Phase::Waits("observatory/camera".into())));
        b.hear(all.into_iter().chain(wait).collect(), cx);
        b.demo_look(46, cx);
    });
    d.shot("15-starting");
}

/// `cargo test --release speed -- --ignored --nocapture`
#[test]
#[ignore = "measures; use a release build"]
fn speed() {
    let mut d = Desk::empty(1440., 900.);
    d.with(|b, _, cx| {
        // Forty projects of six, and a long log.
        let News::Listing { all, .. } = demo::listing("", true, 0) else { unreachable!() };
        let many = (0..40).flat_map(|n| {
            all.iter().take(5).cloned().map(move |mut c| {
                c.id = format!("{n}/{}", c.id);
                c.project = Some(format!("project-{n:02}"));
                c
            })
        });
        b.demo(45, cx);
        b.hear(vec![Wire::News(String::new(), News::Listing { all: many.collect(), empty: vec![] })], cx);
        let r = b.reading;
        b.hear(
            (0..5000).map(|i| Wire::Said(r, 0, Said { at: i, text: format!("line {i} of a long log") })).collect(),
            cx,
        );
    });
    for keys in ["j", "k", "ctrl-p", "escape", "z"] {
        let mut took: Vec<_> = (0..60)
            .map(|_| {
                let t = std::time::Instant::now();
                d.act(|w, cx| w.press(keys, cx));
                t.elapsed()
            })
            .collect();
        took.sort();
        println!("{keys}: half within {:?}, the slowest {:?} (three pictures laid out)", took[30], took[59]);
    }
}
