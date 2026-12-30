//! What a button with nothing but an icon does, in words beside the pointer that rests on it.

use std::time::Duration;

use gpui_kit::{
    AppContext as _, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Render, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, base::TestSupportExt as _, div, px,
};

use crate::theme::{self, Words as _, key, u};

/// So long the pointer rests before they come: who only passes by sees none.
pub const REST: Duration = Duration::from_millis(300);

struct Words {
    text: SharedString,
    key: Option<&'static str>,
}

impl Render for Words {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::colors(cx);
        let card = div()
            .id("hint")
            .role(Role::Tooltip)
            .aria_label(self.text.clone())
            .row()
            .gap(u(8.))
            .px(u(9.))
            .h(u(28.))
            .rounded(px(7.))
            .border_1()
            .border_color(p.line)
            .bg(p.raise)
            .shadow(p.shadow())
            .font_family(theme::TEXT)
            .text(12.5)
            .line_height(u(17.))
            .text_color(p.ink)
            .whitespace_nowrap()
            .child(self.text.clone())
            .children(self.key.map(|k| key(k, &p)))
            .test_support();
        // Clear of the pointer, which would lie on the first letters.
        div().pt(u(18.)).pb(u(6.)).px(u(4.)).child(card)
    }
}

pub trait Hint {
    /// Its name, seen when the pointer rests on it. `key`: the one that does the same now, if there is one.
    fn hint(self, text: impl Into<SharedString>, key: Option<&'static str>) -> Self;
}

impl Hint for Stateful<Div> {
    fn hint(self, text: impl Into<SharedString>, key: Option<&'static str>) -> Self {
        let text = text.into();
        self.aria_label(text.clone())
            .tooltip(move |_, cx| cx.new(|_| Words { text: text.clone(), key }).into())
            .tooltip_show_delay(REST)
    }
}
