//! Colours, letters and sizes. berth's own two themes, and those of BoltTorrent 2.4.1
//! (`theme.rs`, Copyright 2026 Piwqust, Apache-2.0), whose colours were put into
//! the places that berth has.

use std::{borrow::Cow, cell::Cell};

use gpui_kit::{
    App, AssetSource, BoxShadow, Div, FontFeatures, Global, Hsla, ParentElement as _, Pixels, SharedString, Styled,
    component::{StyledExt as _, Theme, ThemeMode},
    div, point, px, svg,
};

use crate::prefs::Prefs;

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        match ICONS.binary_search_by(|(p, _)| (*p).cmp(path)) {
            Ok(i) => Ok(Some(Cow::Borrowed(ICONS[i].1))),
            Err(_) => gpui_kit::assets::AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        gpui_kit::assets::AllAssets.list(path)
    }
}

pub const FONTS: [&[u8]; 7] = [
    include_bytes!("../assets/fonts/Archivo-Regular.ttf"),
    include_bytes!("../assets/fonts/Archivo-Medium.ttf"),
    include_bytes!("../assets/fonts/Archivo-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Archivo-Bold.ttf"),
    include_bytes!("../assets/fonts/ArchivoWide-Bold.ttf"),
    include_bytes!("../assets/fonts/ArchivoClose-Bold.ttf"),
    include_bytes!("../assets/fonts/CommitMono_400_Regular.otf"),
];
pub const TEXT: &str = "Archivo";
pub const WIDE: &str = "Archivo Wide";
pub const CLOSE: &str = "Archivo Close";
pub const MONO: &str = "CommitMono";

/// The colours a theme is made of, 0xRRGGBB.
pub struct Preset {
    pub key: &'static str,
    pub name: &'static str,
    pub dark: bool,
    ground: u32,
    panel: u32,
    raise: u32,
    ink: u32,
    soft: u32,
    faint: u32,
    line: u32,
    hair: u32,
    sel: u32,
    /// The accent: what is chosen or can be pressed first, and the ink on it.
    btn: u32,
    btnt: u32,
    warn: u32,
    ok: u32,
    ghost: u32,
}

#[rustfmt::skip]
pub const PRESETS: [Preset; 12] = [
    Preset { key: "berth-dark", name: "Berth", dark: true, ground: 0x0d1417, panel: 0x141d21, raise: 0x1c272c, ink: 0xe9f0f2, soft: 0xa3b3b9, faint: 0x84959b, line: 0x26343a, hair: 0x1f2b30, sel: 0x212e34, btn: 0xe9f0f2, btnt: 0x10181b, warn: 0xf0a066, ok: 0x6cc795, ghost: 0x43555c },
    Preset { key: "night", name: "Night", dark: true, ground: 0x0a0a0b, panel: 0x131315, raise: 0x1f1f23, ink: 0xf2f2f3, soft: 0x9a9aa1, faint: 0x828289, line: 0x2b2b2e, hair: 0x1f1f21, sel: 0x242427, btn: 0xe4f21a, btnt: 0x151600, warn: 0xffb224, ok: 0x5fd08a, ghost: 0x4c4c53 },
    Preset { key: "graphite", name: "Graphite", dark: true, ground: 0x1b1c1f, panel: 0x222327, raise: 0x2c2d32, ink: 0xececee, soft: 0xa6a7ae, faint: 0x909198, line: 0x3a3b40, hair: 0x2e2f34, sel: 0x303136, btn: 0x6ee7b7, btnt: 0x05201a, warn: 0xffbd59, ok: 0x6ee7b7, ghost: 0x5b5c64 },
    Preset { key: "midnight", name: "Midnight", dark: true, ground: 0x090d17, panel: 0x0f1522, raise: 0x182033, ink: 0xe8edf7, soft: 0x97a2ba, faint: 0x7f899f, line: 0x263049, hair: 0x1a2235, sel: 0x1b263c, btn: 0x7dd3fc, btnt: 0x041420, warn: 0xfbbf5a, ok: 0x6cd6a0, ghost: 0x43506b },
    Preset { key: "contrast", name: "Contrast", dark: true, ground: 0x000000, panel: 0x0a0a0a, raise: 0x1a1a1a, ink: 0xffffff, soft: 0xd9d9de, faint: 0xb0b0b8, line: 0x6a6a6a, hair: 0x4d4d4d, sel: 0x2e2c00, btn: 0xfff200, btnt: 0x000000, warn: 0xffb020, ok: 0x6bff9d, ghost: 0x8c8c94 },
    Preset { key: "oled", name: "Black", dark: true, ground: 0x000000, panel: 0x0c0c0d, raise: 0x161618, ink: 0xf2f2f3, soft: 0xa1a1aa, faint: 0x7e7e87, line: 0x2a2a2d, hair: 0x1a1a1c, sel: 0x1b1b1f, btn: 0x7aa5ff, btnt: 0x04101f, warn: 0xfbbf24, ok: 0x3ecf8e, ghost: 0x4a4a52 },
    Preset { key: "berth-light", name: "Berth", dark: false, ground: 0xe4e9eb, panel: 0xf6f8f9, raise: 0xffffff, ink: 0x132024, soft: 0x4c5c62, faint: 0x607077, line: 0xd3dadd, hair: 0xe2e7e9, sel: 0xdfe6e9, btn: 0x132024, btnt: 0xf6f8f9, warn: 0xa34a12, ok: 0x1f7a4d, ghost: 0xa9b6bb },
    Preset { key: "paper", name: "Paper", dark: false, ground: 0xeeede8, panel: 0xf7f6f2, raise: 0xffffff, ink: 0x141414, soft: 0x5a5955, faint: 0x6c6a64, line: 0xdad8d2, hair: 0xe5e4df, sel: 0xe7e5df, btn: 0x141414, btnt: 0xe8f53a, warn: 0x9a5300, ok: 0x2c7434, ghost: 0xb3b0a6 },
    Preset { key: "sand", name: "Sand", dark: false, ground: 0xece3d4, panel: 0xf5efe5, raise: 0xfffbf5, ink: 0x2a2118, soft: 0x5f5244, faint: 0x6f6256, line: 0xdccfbc, hair: 0xe8dfd1, sel: 0xe6dccb, btn: 0x0e7065, btnt: 0xf2fffc, warn: 0x8f5300, ok: 0x0e7065, ghost: 0xb9a992 },
    Preset { key: "chalk", name: "Chalk", dark: false, ground: 0xeef0f3, panel: 0xf7f8fa, raise: 0xffffff, ink: 0x161a22, soft: 0x535b6a, faint: 0x656c7a, line: 0xd9dde4, hair: 0xe6e8ed, sel: 0xe5e8ee, btn: 0x3f47d4, btnt: 0xffffff, warn: 0x945500, ok: 0x24794a, ghost: 0xaab1be },
    Preset { key: "frost", name: "Frost", dark: false, ground: 0xe9edf2, panel: 0xf8f9fb, raise: 0xffffff, ink: 0x2e3440, soft: 0x4c566a, faint: 0x616a7c, line: 0xd8dde6, hair: 0xe5e9ef, sel: 0xdfe7f1, btn: 0x3b6ea5, btnt: 0xffffff, warn: 0x8c6100, ok: 0x4a7437, ghost: 0xa6afbf },
    Preset { key: "parchment", name: "Parchment", dark: false, ground: 0xf5eedb, panel: 0xfdf6e3, raise: 0xfffcf3, ink: 0x2f3d43, soft: 0x4a5c63, faint: 0x5e6c70, line: 0xe0d7bd, hair: 0xece4cd, sel: 0xeee6cf, btn: 0x1f6fb0, btnt: 0xffffff, warn: 0x896300, ok: 0x597200, ghost: 0xb5ad95 },
];

/// The colours projects get, in this order. Orange-red is kept for warnings.
const PROJECTS: [u32; 8] = [0x2468b4, 0xc47a12, 0x1f8069, 0x8b4c94, 0x6d8420, 0x2a8aa0, 0xad4f7c, 0x5e5cb0];
pub const COLOURS: u8 = PROJECTS.len() as u8;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub ground: Hsla,
    pub panel: Hsla,
    pub raise: Hsla,
    pub ink: Hsla,
    pub soft: Hsla,
    pub faint: Hsla,
    pub line: Hsla,
    pub hair: Hsla,
    pub sel: Hsla,
    pub btn: Hsla,
    pub btnt: Hsla,
    pub warn: Hsla,
    pub ok: Hsla,
    pub ghost: Hsla,
    /// The dim layer under a dialog.
    pub smoke: Hsla,
}

impl Global for Palette {}

pub fn hex(v: u32) -> Hsla {
    gpui_kit::rgb(v).into()
}

/// `p` of `a` in `b`.
pub fn mix(a: Hsla, b: Hsla, p: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    let m = |x: f32, y: f32| x * p + y * (1. - p);
    gpui_kit::Rgba { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: m(a.a, b.a) }.into()
}

impl Palette {
    pub fn of(p: &Preset) -> Self {
        Palette {
            dark: p.dark,
            ground: hex(p.ground),
            panel: hex(p.panel),
            raise: hex(p.raise),
            ink: hex(p.ink),
            soft: hex(p.soft),
            faint: hex(p.faint),
            line: hex(p.line),
            hair: hex(p.hair),
            sel: hex(p.sel),
            btn: hex(p.btn),
            btnt: hex(p.btnt),
            warn: hex(p.warn),
            ok: hex(p.ok),
            ghost: hex(p.ghost),
            smoke: gpui_kit::black().opacity(if p.dark { 0.55 } else { 0.28 }),
        }
    }

    /// Under the pointer.
    pub fn hover(&self) -> Hsla {
        self.sel.opacity(0.55)
    }

    /// A project's boxes.
    pub fn project(&self, n: u8) -> Hsla {
        hex(PROJECTS[usize::from(n) % PROJECTS.len()])
    }

    /// The same as a thin line, which has to be seen on the panel.
    pub fn trace(&self, n: u8) -> Hsla {
        let c = self.project(n);
        if self.dark { mix(c, hex(0xcfe6ff), 0.62) } else { c }
    }

    pub fn shadow(&self) -> Vec<BoxShadow> {
        let one = |a: f32, y: f32, blur: f32| BoxShadow {
            color: gpui_kit::black().opacity(if self.dark { a * 2.4 } else { a }),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(0.),
            inset: false,
        };
        vec![one(0.18, 24., 64.), one(0.10, 3., 10.)]
    }
}

pub fn presets(dark: bool) -> impl Iterator<Item = &'static Preset> {
    PRESETS.iter().filter(move |p| p.dark == dark)
}

pub fn chosen(prefs: &Prefs, dark: bool) -> &'static Preset {
    let key = if dark { &prefs.dark } else { &prefs.light };
    presets(dark).find(|p| p.key == key).or_else(|| presets(dark).next()).expect("a theme")
}

thread_local! {
    /// The user's text size in percent. Only the window's own thread draws; the tests draw in many.
    static SCALE: Cell<u32> = const { Cell::new(100) };
}

/// So many pixels at the usual text size, and more or less with the user's.
pub fn u(v: f32) -> Pixels {
    px((v * SCALE.get() as f32 / 100. * 2.).round() / 2.)
}

pub fn scale() -> f32 {
    SCALE.get() as f32 / 100.
}

pub fn colors(cx: &App) -> Palette {
    *cx.global::<Palette>()
}

/// Figures of one width, so that what changes does not dance.
pub fn tnum() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}

/// The library's own parts (text boxes, scroll bars, the window's frame) in our colours.
pub fn init(cx: &mut App) {
    let _ = cx.text_system().add_fonts(FONTS.iter().map(|f| Cow::Borrowed(*f)).collect());
    let mut theme = Theme::default();
    theme.font_family = TEXT.into();
    theme.mono_font_family = MONO.into();
    cx.set_global(theme);
    gpui_kit::init(cx);
}

pub fn apply(cx: &mut App, prefs: &Prefs, dark: bool) {
    SCALE.set(prefs.text);
    let p = Palette::of(chosen(prefs, dark));
    cx.set_global(p);
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    Theme::update(cx, |t| {
        t.font_family = TEXT.into();
        t.mono_font_family = MONO.into();
        t.font_size = u(13.5);
        t.radius = px(8.);
        t.window_radius = px(crate::chrome::RADIUS);
        let c = &mut t.colors;
        c.background = p.ground;
        c.foreground = p.ink;
        c.border = p.line;
        c.input = p.line;
        c.ring = p.faint;
        c.caret = p.ink;
        c.selection = p.faint.opacity(0.35);
        c.window_border = p.line;
        c.muted_foreground = p.faint;
        c.popover = p.raise;
        c.popover_foreground = p.ink;
        c.accent = p.sel;
        c.accent_foreground = p.ink;
        c.scrollbar = gpui_kit::transparent_black();
        c.scrollbar_thumb = p.ghost.opacity(0.6);
        c.scrollbar_thumb_hover = p.ghost;
        c.title_bar = p.ground;
    });
}

/// An icon in the colour of the words around it, or in its own.
pub fn icon(name: &str, size: f32) -> gpui_kit::Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(u(size)).flex_shrink_0()
}

/// Short words for how parts are laid out, for everything that can be styled.
pub trait Words: Styled + Sized {
    /// Its parts stand in a line, centered across it.
    fn row(self) -> Self {
        self.h_flex()
    }

    /// Its parts stand one under another, each as wide as it is.
    fn col(self) -> Self {
        self.v_flex()
    }

    /// What is in it stands in its middle, both ways.
    fn middle(self) -> Self {
        self.flex().items_center().justify_center()
    }

    /// Takes the room that the others leave. Without the two zeros it would never be smaller than what is in it,
    /// and push the others out.
    fn rest(self) -> Self {
        self.flex_1().min_w_0().min_h_0()
    }

    /// Lies over all of its parent.
    fn cover(self) -> Self {
        self.absolute().inset_0()
    }

    /// The size of its letters, which goes with the user's.
    fn text(self, size: f32) -> Self {
        self.text_size(u(size))
    }
}

impl<T: Styled> Words for T {}

/// A button: an icon, words, or both. `strong`: the one that does it.
pub fn button(
    id: impl Into<gpui_kit::ElementId>,
    sign: Option<&'static str>,
    text: Option<SharedString>,
    strong: bool,
    p: &Palette,
) -> gpui_kit::Stateful<Div> {
    use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _, prelude::FluentBuilder as _};
    let (ground, ink, soft) = if strong { (p.btn, p.btnt, p.btnt) } else { (p.raise, p.ink, p.soft) };
    let hover = if strong { mix(p.btn, p.btnt, 0.86) } else { p.sel };
    div()
        .id(id)
        .role(gpui_kit::Role::Button)
        .flex_shrink_0()
        .h(u(34.))
        .row()
        .gap(u(8.))
        .when_some(text.clone(), |d, t| d.px(u(13.)).aria_label(t))
        .when(text.is_none(), |d| d.min_w(u(34.)).px(u(7.)).justify_center())
        .rounded(px(8.))
        .border_1()
        .border_color(if strong { p.btn } else { p.line })
        .bg(ground)
        .hover(move |s| s.bg(hover))
        .text_color(ink)
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .whitespace_nowrap()
        .children(sign.map(|s| icon(s, 17.).text_color(soft)))
        .children(text)
}

/// A key, as it is written on the keyboard.
pub fn key(k: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .flex_shrink_0()
        .px(u(6.))
        .h(u(19.))
        .middle()
        .rounded(px(5.))
        .border_1()
        .border_color(p.line)
        .text_color(p.soft)
        .text(11.5)
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .child(keys(k))
}

/// The names of keys, as they are on this computer.
pub fn keys(names: impl Into<SharedString>) -> SharedString {
    let names = names.into();
    if cfg!(target_os = "macos") { names.replace("Ctrl", "Cmd").into() } else { names }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(c: Hsla) -> f32 {
        let c = c.to_rgb();
        let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * l(c.r) + 0.7152 * l(c.g) + 0.0722 * l(c.b)
    }

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn words_can_be_read_in_every_theme() {
        for t in &PRESETS {
            let p = Palette::of(t);
            for (ground, on) in [("ground", p.ground), ("panel", p.panel)] {
                for (name, c) in [("ink", p.ink), ("soft", p.soft), ("faint", p.faint), ("warn", p.warn), ("ok", p.ok)]
                {
                    let r = contrast(c, on);
                    assert!(r >= 4.2, "{} {name} on {ground}: {r:.2}", t.key);
                }
            }
            for (name, c, on) in [("chosen", p.ink, p.sel), ("chosen, soft", p.soft, p.sel), ("button", p.btnt, p.btn)]
            {
                let r = contrast(c, on);
                assert!(r >= 4.2, "{} {name}: {r:.2}", t.key);
            }
        }
    }

    #[test]
    fn a_projects_line_is_seen_on_every_panel() {
        for t in &PRESETS {
            let p = Palette::of(t);
            for n in 0..COLOURS {
                let r = contrast(p.trace(n), p.panel);
                assert!(r >= 2.8, "{} {n}: {r:.2}", t.key);
            }
        }
    }

    #[test]
    fn every_icon_that_is_named_is_there() {
        let mut missing = Vec::new();
        for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap().flatten() {
            let Ok(text) = std::fs::read_to_string(f.path()) else { continue };
            for part in text.split("icon(\"").skip(1) {
                let name = part.split('"').next().unwrap();
                if !ICONS.iter().any(|(p, _)| *p == format!("icons/{name}.svg")) {
                    missing.push(name.to_owned());
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
        assert!(ICONS.windows(2).all(|w| w[0].0 < w[1].0), "they are looked up by halves");
    }
}
