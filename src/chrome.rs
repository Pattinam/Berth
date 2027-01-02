//! The window's frame: our bar moves the window and carries its buttons.
//!
//! The bar that moves the window is from BoltTorrent 2.4.1 (`chrome.rs`), Copyright 2026 Piwqust,
//! Apache-2.0. Changed for berth.

#[cfg(windows)]
use gpui_kit::WindowControlArea;
use gpui_kit::{
    App, ClickEvent, Corners, Decorations, Div, InteractiveElement as _, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement as _, Pixels, Point, Role, Stateful, StatefulInteractiveElement as _, Styled as _, Window,
    WindowButton, WindowButtonLayout, div, px,
};

use crate::theme::{Palette, Words as _, icon, u};

/// How round the window's corners are, where it draws them itself.
pub const RADIUS: f32 = 12.;
/// What GPUI Kit 1.2.0 draws around such a window on each side: a shadow and a line (`SHADOW_SIZE` and `BORDER_SIZE`
/// in the `window_border.rs` of gpui-component, which are not public). Only Linux has them.
const SHADOW: f32 = if cfg!(target_os = "linux") { 20. } else { 0. };
const LINE: f32 = if cfg!(target_os = "linux") { 1. } else { 0. };
const FRAME: f32 = 2. * (SHADOW + LINE);

/// A Mac draws the frame and its three buttons itself: where they stand in our bar, and the room they take.
pub const LIGHTS: Point<Pixels> = Point { x: px(20.), y: px(19.) };
const PAST_LIGHTS: Pixels = px(90.);

/// Where the bar begins, clear of the system's own buttons. In full screen a Mac has none.
pub fn start(window: &Window) -> Pixels {
    if cfg!(target_os = "macos") && !window.is_fullscreen() { PAST_LIGHTS } else { u(20.) }
}

/// The size to open a window at for this much of it to be seen.
pub fn with_frame((w, h): (f32, f32)) -> (f32, f32) {
    (w + FRAME, h + FRAME)
}

/// The other way round.
pub fn without_frame((w, h): (f32, f32)) -> (f32, f32) {
    (w - FRAME, h - FRAME)
}

/// The part of a bar that moves the window: its empty places, for what stands on it and takes the
/// pointer covers it.
pub fn drag(bar: Stateful<Div>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    // A press on the bar, until it travels or ends.
    let pressed = window.use_keyed_state("chrome-drag", cx, |_, _| false);
    let (down, up, out, moved) = (pressed.clone(), pressed.clone(), pressed.clone(), pressed);
    bar.on_mouse_down(MouseButton::Left, move |_, window, cx| {
        let on = !window.default_prevented();
        down.update(cx, |p, _| *p = on);
    })
    .on_mouse_up(MouseButton::Left, move |_, _, cx| up.update(cx, |p, _| *p = false))
    .on_mouse_down_out(move |_, _, cx| out.update(cx, |p, _| *p = false))
    .on_mouse_move(move |e: &MouseMoveEvent, window, cx| {
        if !*moved.read(cx) {
            return;
        }
        moved.update(cx, |p, _| *p = false);
        if e.pressed_button == Some(MouseButton::Left) {
            window.start_window_move();
        }
    })
    .on_click(|_e: &ClickEvent, _window, _| {
        // What it does there is the user's choice.
        #[cfg(target_os = "macos")]
        if _e.click_count() == 2 {
            _window.titlebar_double_click();
        }
        #[cfg(target_os = "linux")]
        if _e.click_count() == 2 && _window.window_controls().maximize {
            _window.zoom_window();
        }
    })
    .on_mouse_down(MouseButton::Right, window_menu)
}

/// Windows moves a window by itself, by the part of it that is said to be its bar: the ground of ours, which lies
/// behind all that stands on it.
pub fn ground() -> Option<Div> {
    #[cfg(windows)]
    return Some(div().absolute().inset_0().window_control_area(WindowControlArea::Drag));
    #[cfg(not(windows))]
    None
}

/// What stands on the bar and takes the pointer, so that the ground behind it does not.
pub fn stands<E: gpui_kit::InteractiveElement>(it: E) -> E {
    if cfg!(windows) { it.occlude() } else { it }
}

/// The right button on the bar: the desktop's own menu for the window, if it has one.
fn window_menu(e: &MouseDownEvent, window: &mut Window, _: &mut App) {
    if !window.default_prevented() && window.window_controls().window_menu {
        window.show_window_menu(e.position);
    }
}

/// Which buttons the desktop wants at which end. None where the system always draws them itself.
fn layout(_cx: &App) -> Option<WindowButtonLayout> {
    #[cfg(target_os = "linux")]
    return Some(_cx.button_layout().unwrap_or_else(WindowButtonLayout::linux_default));
    // Windows leaves them to a window that draws its own bar.
    #[cfg(windows)]
    return Some(WindowButtonLayout {
        left: [None; 3],
        right: [Some(WindowButton::Minimize), Some(WindowButton::Maximize), Some(WindowButton::Close)],
    });
    #[cfg(target_os = "macos")]
    None
}

/// The window's buttons for one end of our bar.
pub fn buttons(right: bool, p: &Palette, window: &Window, cx: &App) -> Option<Div> {
    if !cfg!(windows) && !matches!(window.window_decorations(), Decorations::Client { .. }) {
        return None;
    }
    let layout = layout(cx)?;
    let can = window.window_controls();
    let all: Vec<_> = (if right { layout.right } else { layout.left })
        .into_iter()
        .flatten()
        .filter(|b| match b {
            WindowButton::Minimize => can.minimize,
            WindowButton::Maximize => can.maximize,
            WindowButton::Close => true,
        })
        .map(|b| button(b, p, window.is_maximized()))
        .collect();
    (!all.is_empty()).then(|| div().flex_shrink_0().row().gap(u(2.)).children(all))
}

fn button(which: WindowButton, p: &Palette, maximized: bool) -> Stateful<Div> {
    let (id, sign, name) = match which {
        WindowButton::Minimize => ("cap-min", icon("cap-min", 18.), "Minimize"),
        WindowButton::Maximize if maximized => ("cap-max", icon("cap-restore", 18.), "Restore"),
        WindowButton::Maximize => ("cap-max", icon("cap-max", 18.), "Maximize"),
        WindowButton::Close => ("cap-close", icon("cap-close", 18.), "Close"),
    };
    let lit = p.sel;
    let button = div()
        .id(id)
        .role(Role::Button)
        .aria_label(name)
        .flex_shrink_0()
        .size(u(30.))
        .middle()
        .rounded(px(8.))
        .text_color(p.soft)
        .hover(move |s| s.bg(lit))
        .child(sign.text_color(p.soft));
    // Windows does this one itself, and shows its choice of places for the window over it.
    #[cfg(windows)]
    if which == WindowButton::Maximize {
        return button
            .occlude()
            .window_control_area(WindowControlArea::Max)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
    }
    button
        // The bar must not take the press: it would move the window, or zoom it at the second one.
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(move |_, window, cx| match which {
            WindowButton::Minimize => crate::home::minimize(window, cx),
            WindowButton::Maximize => window.zoom_window(),
            WindowButton::Close => crate::home::close(window, cx),
        })
}

/// The corners that a part which touches them has to round. They are those within the frame's line, and square
/// where the window stands against an edge or another window.
pub fn corners(window: &Window) -> Corners<Pixels> {
    let Decorations::Client { tiling: t } = window.window_decorations() else { return Corners::default() };
    let round = |tiled: bool| px(if tiled { 0. } else { RADIUS - LINE });
    Corners {
        top_left: round(t.top || t.left),
        top_right: round(t.top || t.right),
        bottom_right: round(t.bottom || t.right),
        bottom_left: round(t.bottom || t.left),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_opens_at_the_size_that_was_kept() {
        assert_eq!(without_frame(with_frame((1280., 820.))), (1280., 820.));
        if cfg!(target_os = "linux") {
            assert_eq!(with_frame((940., 600.)), (982., 642.));
        }
    }
}
