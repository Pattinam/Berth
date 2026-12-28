//! The window's frame: our bar moves the window and carries its buttons.
//!
//! From BoltTorrent 2.9.2 (`chrome.rs` and `chrome/linux.rs`), Copyright 2026 Piwqust,
//! GPL-3.0-or-later. Changed for berth: Linux only, and the buttons are drawn as berth draws them.

use gpui_kit::{
    App, ClickEvent, Corners, Decorations, Div, InteractiveElement as _, MouseButton, MouseMoveEvent,
    ParentElement as _, Pixels, Stateful, StatefulInteractiveElement as _, Styled as _, Window, WindowButton,
    WindowButtonLayout, div, px,
};

use crate::theme::{Palette, Words as _, icon, u};

/// The corners of a window that lies free, and the line and shadow around it, which the library
/// draws along with the edges that resize it.
pub const RADIUS: f32 = 12.;
const LINE: f32 = 1.;
const SHADOW: f32 = 20.;

/// The size to open a window at for this much of it to be seen: the frame lies within it.
pub fn with_frame((w, h): (f32, f32)) -> (f32, f32) {
    let both = 2. * (SHADOW + LINE);
    (w + both, h + both)
}

/// The other way round.
pub fn without_frame((w, h): (f32, f32)) -> (f32, f32) {
    let both = with_frame((0., 0.)).0;
    (w - both, h - both)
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
    .on_click(|e: &ClickEvent, window, _| {
        if e.click_count() == 2 && window.window_controls().maximize {
            window.zoom_window();
        }
    })
    .on_mouse_down(MouseButton::Right, |e, window, _| {
        if !window.default_prevented() && window.window_controls().window_menu {
            window.show_window_menu(e.position);
        }
    })
}

/// The buttons the desktop wants, on the side it wants them; none where it draws the frame.
pub fn buttons(right: bool, p: &Palette, window: &Window, cx: &App) -> Option<Div> {
    if window.window_decorations() == Decorations::Server {
        return None;
    }
    let layout = cx.button_layout().unwrap_or_else(WindowButtonLayout::linux_default);
    let can = window.window_controls();
    let side = if right { layout.right } else { layout.left };
    let (hover, ink) = (p.sel, p.ink);
    let shown: Vec<WindowButton> = side
        .into_iter()
        .flatten()
        .filter(|b| match b {
            WindowButton::Minimize => can.minimize,
            WindowButton::Maximize => can.maximize,
            WindowButton::Close => true,
        })
        .collect();
    let big = window.is_maximized();
    (!shown.is_empty()).then(|| {
        div().row().gap(u(2.)).flex_shrink_0().children(shown.into_iter().map(|b| {
            let (id, sign) = match b {
                WindowButton::Minimize => ("cap-min", "cap-min"),
                WindowButton::Maximize if big => ("cap-max", "cap-restore"),
                WindowButton::Maximize => ("cap-max", "cap-max"),
                WindowButton::Close => ("cap-close", "cap-close"),
            };
            div()
                .id(id)
                .size(u(30.))
                .middle()
                .rounded(px(8.))
                .text_color(p.soft)
                .hover(move |s| s.bg(hover).text_color(ink))
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    match b {
                        WindowButton::Minimize => crate::home::minimize(window, cx),
                        WindowButton::Maximize => window.zoom_window(),
                        WindowButton::Close => crate::home::close(window, cx),
                    }
                })
                .child(icon(sign, 18.).text_color(p.soft))
        }))
    })
}

/// The round corners of a window that lies free and has no other frame: inside its line. A part
/// that touches a corner has to take them, for the window is cut only to a rectangle.
pub fn corners(window: &Window) -> Corners<Pixels> {
    let Decorations::Client { tiling: t } = window.window_decorations() else {
        return Corners::default();
    };
    let round = |square: bool| if square { px(0.) } else { px(RADIUS - LINE) };
    Corners {
        top_left: round(t.top || t.left),
        top_right: round(t.top || t.right),
        bottom_left: round(t.bottom || t.left),
        bottom_right: round(t.bottom || t.right),
    }
}
