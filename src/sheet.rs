//! What the sheets to run and to build an image have in common: the card, its fields and its foot.

use gpui_kit::{
    AnyElement, App, Div, Entity, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window,
    base::TestSupportExt as _,
    component::{
        Sizable as _,
        input::{Input, InputState, Textarea, TextareaState},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    chrome, motion,
    theme::{MONO, Palette, Words as _, u},
};

/// What stands beside a field: what is written there means, and whether to look at it twice.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    pub mind: bool,
}

pub fn note(text: impl Into<String>) -> Note {
    Note { text: text.into(), mind: false }
}

pub fn mind(text: impl Into<String>) -> Note {
    Note { text: text.into(), mind: true }
}

/// So high is a line in a field, and the word beside it.
const LINE: f32 = 21.;
/// Fields of many lines grow to this many.
pub const MOST: usize = 6;

/// The smoke over the window, and the card on it.
pub fn layer(id: &'static str, card: Option<Stateful<Div>>, v: f32, p: &Palette, window: &Window) -> AnyElement {
    let round = chrome::corners(window);
    let smoke = div()
        .id(id)
        .cover()
        .middle()
        .bg(p.smoke.opacity(p.smoke.a * v))
        .rounded_tl(round.top_left)
        .rounded_tr(round.top_right)
        .rounded_bl(round.bottom_left)
        .rounded_br(round.bottom_right);
    let Some(card) = card else { return smoke.into_any_element() };
    smoke
        .occlude()
        .child(
            motion::rise_by(card, v, motion::RISE).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
        )
        .into_any_element()
}

pub fn card(id: &'static str, title: String, more: String, p: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .key_context("Sheet")
        .role(Role::Dialog)
        .aria_label(title.clone())
        .occlude()
        .w(u(820.))
        .max_w(gpui_kit::relative(0.94))
        .max_h(gpui_kit::relative(0.92))
        .col()
        .rounded(px(14.))
        .border_1()
        .border_color(p.line)
        .bg(p.raise)
        .shadow(p.shadow())
        .child(
            div()
                .flex_shrink_0()
                .px(u(22.))
                .pt(u(16.))
                .pb(u(10.))
                .child(div().truncate().text(19.).line_height(u(25.)).font_weight(FontWeight::BOLD).child(title))
                .child(div().truncate().text_color(p.soft).child(more)),
        )
}

pub enum Field<'a> {
    Line(&'a Entity<InputState>),
    Lines(&'a Entity<TextareaState>),
}

/// A field: its name, where one writes, and the words beside it. Those of a field of many lines stand line by
/// line, as long as all lines are in view.
pub fn field(name: &'static str, of: Field, notes: Vec<Note>, still: bool, p: &Palette, cx: &App) -> Div {
    let rows = match of {
        Field::Line(_) => 1,
        Field::Lines(t) => t.read(cx).value().split('\n').count(),
    };
    let notes = if rows <= MOST {
        notes
    } else {
        let wrong = notes.iter().enumerate().filter(|(_, n)| n.mind);
        let wrong: Vec<Note> = wrong.map(|(i, n)| mind(format!("line {}: {}", i + 1, n.text))).collect();
        if wrong.is_empty() { vec![note(format!("{rows} lines"))] } else { wrong }
    };
    let many = matches!(of, Field::Lines(_));
    let input = match of {
        // The smallest size: it brings no height of its own, and the notes stand beside their lines.
        Field::Line(t) => Input::new(t)
            .xsmall()
            .aria_label(name)
            .appearance(false)
            .bordered(false)
            .readonly(still)
            .h(u(LINE))
            .px(u(0.))
            .py(u(0.))
            .font_family(MONO)
            .text(12.5)
            .line_height(u(LINE))
            .into_any_element(),
        Field::Lines(t) => Textarea::new(t)
            .xsmall()
            .aria_label(name)
            .appearance(false)
            .bordered(false)
            .readonly(still)
            .px(u(0.))
            .py(u(0.))
            .font_family(MONO)
            .text(12.5)
            .line_height(u(LINE))
            .into_any_element(),
    };
    div()
        .flex()
        .gap(u(16.))
        .child(
            div()
                .w(u(104.))
                .flex_shrink_0()
                .pt(u(7.))
                .line_height(u(LINE))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.soft)
                .child(name),
        )
        .child(
            div()
                .flex_basis(gpui_kit::relative(0.5))
                .flex_grow(1.)
                .min_w_0()
                // A field of many lines keeps 4 px at its sides, whatever it is told.
                .px(u(11.) - px(if many { 4. } else { 0. }))
                .py(u(6.))
                .rounded(px(8.))
                .border_1()
                .border_color(p.line)
                .bg(p.panel)
                .when(many, |d| d.min_h(u(LINE * 2. + 14.)))
                .child(input),
        )
        .child(div().w(u(236.)).flex_shrink_0().pt(u(7.)).children(notes.into_iter().take(MOST).map(|n| {
            div()
                .h(u(LINE))
                .line_height(u(LINE))
                .truncate()
                .text(12.5)
                .text_color(if n.mind { p.warn } else { p.faint })
                .when(n.mind, |d| d.font_weight(FontWeight::MEDIUM))
                .child(n.text)
        })))
}

/// The lowest part: a word on how it stands, and room for the buttons.
pub fn foot(id: &'static str, word: SharedString, mind: bool, p: &Palette) -> Div {
    div().flex_shrink_0().min_h(u(58.)).row().gap(u(8.)).pl(u(22.)).pr(u(14.)).py(u(10.)).child(
        div()
            .id(id)
            .role(Role::Status)
            .aria_label(word.clone())
            .rest()
            .text(12.5)
            .text_color(if mind { p.warn } else { p.soft })
            .when(mind, |d| d.font_weight(FontWeight::MEDIUM))
            .child(word)
            .test_support(),
    )
}
