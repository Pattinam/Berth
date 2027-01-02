//! The window and what stays of berth without it.
//!
//! On Wayland no program can hide its window. So one that goes into the tray is closed, and what
//! berth knows stays: `Berth`, its links to the computers, and what it is doing. Asked for, it
//! gets a new window.

use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, Global, TitlebarOptions, Window, WindowBounds,
    WindowDecorations, WindowOptions, component::TitleBar, px, size,
};

#[cfg(target_os = "macos")]
use crate::mac::put_up;
#[cfg(target_os = "linux")]
use crate::tray::put_up;
#[cfg(windows)]
use crate::win::{Stand, put_up};
use crate::{app::Berth, chrome, own, prefs::Tray};

/// What is asked of berth from outside its window. The Dock and the menu of a Mac ask in their own way.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub enum Asked {
    /// With what lets its window come to the front.
    Show(Option<String>),
    /// The icon was clicked: the window comes to the front, or goes away if it is there already.
    Turn(Option<String>),
    Quit,
    /// Whether anything shows the icon.
    Panel(bool),
}

/// What holds the tray's icon up, and is told its new lines.
#[cfg(unix)]
type Stand = Sender<Vec<String>>;

pub struct Home {
    berth: Entity<Berth>,
    window: Option<AnyWindowHandle>,
    /// When it was last left for another one.
    left: Option<Instant>,
    /// A window is on its way.
    opening: bool,
    /// The tray's icon, as long as it is wanted.
    tray: Option<Stand>,
    lines: Vec<String>,
    /// Something shows it.
    panel: bool,
    name: String,
    to: Sender<Asked>,
}

impl Global for Home {}

/// What becomes of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// berth goes on in the tray.
    Tray,
    Minimize,
    Quit,
}

/// Without anybody to show the icon there would be no way back, so berth then does what every
/// other program does.
pub fn fate(closed: bool, wanted: Tray, panel: bool) -> Fate {
    match (closed, wanted, panel) {
        (true, Tray::Closed | Tray::Both, true) | (false, Tray::Both, true) => Fate::Tray,
        (true, ..) => Fate::Quit,
        (false, ..) => Fate::Minimize,
    }
}

/// The first window, and all that stays when it goes. `asked`: what others ask of berth.
pub fn begin(
    name: &'static str,
    seen: Option<(f32, f32, bool)>,
    new: impl FnOnce(&mut Window, &mut App) -> Entity<Berth> + 'static,
    (to, asked): (Sender<Asked>, Receiver<Asked>),
    cx: &mut App,
) {
    let first = move |window: &mut Window, cx: &mut App| {
        let berth = new(window, cx);
        let lines = berth.read(cx).in_short();
        let b = berth.clone();
        watch(&berth, window, cx);
        cx.set_global(Home {
            berth,
            window: Some(window.window_handle()),
            left: None,
            opening: false,
            tray: None,
            lines,
            panel: false,
            name: name.into(),
            to,
        });
        cx.defer(sync);
        b
    };
    open(seen, first, cx);
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() && !cx.global::<Home>().berth.read(cx).away {
            cx.quit();
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(what) = asked.recv().await {
            cx.update(|cx| match what {
                Asked::Show(leave) => show(leave, cx),
                Asked::Turn(leave) => turn(leave, cx),
                Asked::Quit => quit(cx),
                Asked::Panel(there) => cx.global_mut::<Home>().panel = there,
            });
        }
    })
    .detach();
}

fn open(
    seen: Option<(f32, f32, bool)>,
    berth: impl FnOnce(&mut Window, &mut App) -> Entity<Berth> + 'static,
    cx: &mut App,
) {
    let (w, h, full) = seen.unwrap_or((1280., 820., false));
    let (w, h) = chrome::with_frame((w, h));
    let at = Bounds::centered(None, size(px(w), px(h)), cx);
    let least = chrome::with_frame((940., 600.));
    let options = WindowOptions {
        window_bounds: Some(if full { WindowBounds::Maximized(at) } else { WindowBounds::Windowed(at) }),
        titlebar: Some(TitlebarOptions {
            title: Some("Berth".into()),
            traffic_light_position: Some(chrome::LIGHTS),
            ..TitleBar::title_bar_options()
        }),
        window_min_size: Some(size(px(least.0), px(least.1))),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some("berth".into()),
        ..TitleBar::window_options()
    };
    let window = cx.open_window(options, move |window, cx| {
        let view = berth(window, cx);
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
        // Closed from the taskbar or by the desktop's key; our own button comes by `close`.
        window.on_window_should_close(cx, |window, cx| {
            leaves(window, true, cx);
            true
        });
        let begun = *own::BEGUN.get_or_init(std::time::Instant::now);
        window.on_next_frame(move |_, _| {
            let _ = own::FIRST.set(begun.elapsed());
        });
        cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
    });
    cx.spawn(async move |cx| {
        if let Err(e) = window.await {
            eprintln!("Berth could not open its window: {e}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

/// Brings the window to the front, or a new one if there is none.
pub fn show(leave: Option<String>, cx: &mut App) {
    let Some(home) = cx.try_global::<Home>() else { return };
    let (berth, window) = (home.berth.clone(), home.window);
    let opening = home.opening;
    // There a program comes to the front, and its windows with it.
    #[cfg(target_os = "macos")]
    cx.activate(true);
    if opening || window.is_some_and(|w| w.update(cx, |_, window, _| raise(window, leave.as_deref())).is_ok()) {
        return;
    }
    cx.global_mut::<Home>().opening = true;
    let seen = berth.read(cx).seen.window;
    let back = move |window: &mut Window, cx: &mut App| {
        berth.update(cx, |b, cx| b.comes_back(window, cx));
        watch(&berth, window, cx);
        let home = cx.global_mut::<Home>();
        (home.window, home.opening) = (Some(window.window_handle()), false);
        if leave.is_some() {
            window.on_next_frame(move |window, _| raise(window, leave.as_deref()));
        }
        berth
    };
    open(seen, back, cx);
}

/// Some panels take the keys when they are clicked: a window that was in front until a moment ago
/// is still the one that is meant.
const MOMENT: Duration = Duration::from_millis(400);

/// Notes when the window is no longer the one in front.
fn watch(berth: &Entity<Berth>, window: &mut Window, cx: &mut App) {
    berth.update(cx, |_, cx| {
        cx.observe_window_activation(window, |_, window, cx| {
            let active = window.is_window_active();
            if cx.has_global::<Home>() {
                cx.global_mut::<Home>().left = (!active).then(Instant::now);
            }
        })
        .detach();
    });
}

/// Whether a click on the icon puts the window away: it is in front, or was until the click.
fn in_front(active: bool, left: Option<Duration>) -> bool {
    active || left.is_some_and(|l| l < MOMENT)
}

/// A click on the icon.
fn turn(leave: Option<String>, cx: &mut App) {
    let Some(home) = cx.try_global::<Home>() else { return };
    let (berth, window, left) = (home.berth.clone(), home.window, home.left.map(|l| l.elapsed()));
    let gone = window.and_then(|w| {
        w.update(cx, |_, window, cx| {
            let goes = in_front(window.is_window_active(), left);
            if goes {
                hide(&berth, window, cx);
                window.remove_window();
            }
            goes
        })
        .ok()
    });
    if gone != Some(true) {
        show(leave, cx);
    }
}

/// berth goes on in the tray, and its window is about to go.
fn hide(berth: &Entity<Berth>, window: &mut Window, cx: &mut App) {
    berth.update(cx, |b, cx| {
        b.keep_window(window);
        b.goes_away(cx);
    });
    let home = cx.global_mut::<Home>();
    (home.window, home.left) = (None, None);
}

/// The window is about to go. Says what becomes of berth.
fn leaves(window: &mut Window, closed: bool, cx: &mut App) -> Fate {
    let Some(home) = cx.try_global::<Home>() else { return if closed { Fate::Quit } else { Fate::Minimize } };
    let (berth, panel) = (home.berth.clone(), home.panel);
    let fate = fate(closed, berth.read(cx).prefs.tray, panel);
    match fate {
        Fate::Tray => hide(&berth, window, cx),
        Fate::Quit => {
            berth.update(cx, |b, _| b.keep_window(window));
            cx.global_mut::<Home>().window = None;
        }
        Fate::Minimize => {}
    }
    fate
}

/// The button that closes the window.
pub fn close(window: &mut Window, cx: &mut App) {
    leaves(window, true, cx);
    window.remove_window();
}

/// The button that puts it away.
pub fn minimize(window: &mut Window, cx: &mut App) {
    match leaves(window, false, cx) {
        Fate::Minimize => window.minimize_window(),
        _ => window.remove_window(),
    }
}

pub fn quit(cx: &mut App) {
    let home = cx.global::<Home>();
    let (berth, window) = (home.berth.clone(), home.window);
    if let Some(w) = window {
        let _ = w.update(cx, |_, window, cx| berth.update(cx, |b, _| b.keep_window(window)));
    }
    // On Windows it would stay in the tray without its program.
    #[cfg(windows)]
    drop(cx.global_mut::<Home>().tray.take());
    cx.quit();
}

/// Puts the icon up or takes it away, as the settings say.
pub fn sync(cx: &mut App) {
    let Some(home) = cx.try_global::<Home>() else { return };
    let wanted = home.berth.read(cx).prefs.tray != Tray::Never;
    if wanted == home.tray.is_some() {
        return;
    }
    let home = cx.global_mut::<Home>();
    home.panel = false;
    home.tray = wanted.then(|| put_up(home.name.clone(), home.lines.clone(), home.to.clone()));
}

/// What the icon says of the computers.
pub fn tell(lines: Vec<String>, cx: &mut App) {
    if !cx.has_global::<Home>() {
        return;
    }
    let home = cx.global_mut::<Home>();
    if home.lines != lines {
        if let Some(tray) = &home.tray {
            let _ = tray.try_send(lines.clone());
        }
        home.lines = lines;
    }
}

/// Whether the icon is seen. None: it is not known, as in the tests.
pub fn panel(cx: &App) -> Option<bool> {
    cx.try_global::<Home>().map(|h| h.panel)
}

/// Brings the window to the front. Without a leave from what the user has pressed, KDE and GNOME
/// only mark it in the taskbar, and GPUI has no way to hand one over.
fn raise(window: &Window, leave: Option<&str>) {
    #[cfg(target_os = "linux")]
    if leave.is_some_and(|l| wayland::activate(window, l).is_some()) {
        return;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = leave;
    window.activate_window();
}

#[cfg(target_os = "linux")]
mod wayland {
    //! GPUI can only ask the compositor for a token of its own. So this speaks to it over GPUI's connection, as a
    //! guest: with an event queue of its own, so that nothing meant for GPUI is taken from it.

    use gpui_kit::Window;
    use raw_window_handle::{HasDisplayHandle as _, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    use wayland_backend::client::{Backend, ObjectId};
    use wayland_client::{
        Connection, Dispatch, Proxy as _, QueueHandle, delegate_noop,
        globals::{GlobalListContents, registry_queue_init},
        protocol::{wl_registry, wl_surface::WlSurface},
    };
    use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

    /// Nothing is kept: what is asked here has no answers.
    struct Guest;

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Guest {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    delegate_noop!(Guest: ignore XdgActivationV1);

    /// Asks the compositor to bring the window to the front, with the token `leave`. None where that cannot be
    /// asked: on X11, or if the compositor does not have the protocol.
    pub fn activate(window: &Window, leave: &str) -> Option<()> {
        // The protocol's words end at a zero, and the library panics at one within. Leaves come from other programs.
        if leave.contains('\0') {
            return None;
        }
        // The window has a method of the same name for GPUI's own handle.
        let RawWindowHandle::Wayland(surface) = HasWindowHandle::window_handle(window).ok()?.as_raw() else {
            return None;
        };
        let RawDisplayHandle::Wayland(display) = window.display_handle().ok()?.as_raw() else { return None };
        // SAFETY: it is the `wl_display` of GPUI's connection, which lives at least as long as the window that is
        // borrowed here. All that is made from it is dropped before this returns. It is a guest's: it does not
        // close the connection.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        // SAFETY: it is the window's `wl_surface`, a live object of the same connection. The window is borrowed for
        // as long as the id is used, and its interface is checked.
        let surface = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.surface.as_ptr().cast()) }.ok()?;
        let connection = Connection::from_backend(backend);
        let surface = WlSurface::from_id(&connection, surface).ok()?;
        let (globals, queue) = registry_queue_init::<Guest>(&connection).ok()?;
        let activation = globals.bind::<XdgActivationV1, _, _>(&queue.handle(), 1..=1, ()).ok();
        if let Some(activation) = &activation {
            activation.activate(leave.to_owned(), &surface);
            activation.destroy();
        }
        globals.destroy();
        // If it cannot be sent at once, GPUI sends it with its own.
        let _ = connection.flush();
        activation.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_puts_away_only_what_is_in_front() {
        let ms = |n| Some(Duration::from_millis(n));
        assert!(in_front(true, None), "in front");
        assert!(in_front(false, ms(50)), "until the panel was clicked");
        assert!(!in_front(false, ms(3000)), "behind another window: it comes to the front");
        assert!(!in_front(false, None));
    }

    #[test]
    fn berth_never_hides_where_nobody_shows_its_icon() {
        for wanted in [Tray::Never, Tray::Closed, Tray::Both] {
            assert_eq!(fate(true, wanted, false), Fate::Quit);
            assert_eq!(fate(false, wanted, false), Fate::Minimize);
        }
        assert_eq!([fate(true, Tray::Closed, true), fate(false, Tray::Closed, true)], [Fate::Tray, Fate::Minimize]);
        assert_eq!([fate(true, Tray::Both, true), fate(false, Tray::Both, true)], [Fate::Tray; 2]);
        assert_eq!([fate(true, Tray::Never, true), fate(false, Tray::Never, true)], [Fate::Quit, Fate::Minimize]);
    }
}
