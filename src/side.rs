//! The list of projects.

use gpui_kit::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _, px,
};

use crate::{
    app::{Berth, Link, Pane},
    bar::glyph,
    theme::{Palette, Words as _, u},
    words,
};

impl Berth {
    pub fn side(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let site = self.site();
        let now_here = self.pane == Pane::Projects;
        let mut rows: Vec<AnyElement> = Vec::new();
        for q in &site.projects {
            let on = site.project.as_deref() == Some(q.name.as_str());
            let colour = p.project(self.seen.colours.get(&q.name).copied().unwrap_or(0));
            let used = site.used(q);
            let (hover, name) = (p.hover(), q.name.clone());
            rows.push(
                div()
                    .id(SharedString::from(format!("project-{name}")))
                    .role(Role::ListItem)
                    .aria_label(format!("{name}, {} of {} running", q.up(), q.boxes.len()))
                    .aria_selected(on)
                    .flex_shrink_0()
                    .col()
                    .px(u(12.))
                    .py(u(10.))
                    .rounded(px(8.))
                    .when(on, |d| d.bg(p.sel))
                    .when(!on, |d| d.hover(move |s| s.bg(hover)))
                    // Which list the keys move in.
                    .border_1()
                    .border_color(if on && now_here { p.ghost } else { gpui_kit::transparent_black() })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.pane = Pane::Projects;
                        this.choose_project(&name, cx);
                    }))
                    .child(
                        div()
                            .row()
                            .gap(u(8.))
                            .child(
                                div()
                                    .rest()
                                    .truncate()
                                    .text(15.)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(q.name.clone()),
                            )
                            .child(div().flex_shrink_0().text_color(p.soft).child(match (q.live(), used) {
                                (false, _) => "stopped".into(),
                                (true, 0) => String::new(),
                                (true, m) => words::memory(m),
                            })),
                    )
                    .child(div().truncate().text(12.5).text_color(p.faint).child(q.about.clone()))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(u(3.))
                            .mt(u(7.))
                            .children(q.boxes.iter().map(|c| glyph(site.state(c), colour, p))),
                    )
                    .into_any_element(),
            );
        }
        if self.prefs.empty && !site.empty.is_empty() {
            rows.push(
                div()
                    .px(u(13.))
                    .pt(u(14.))
                    .pb(u(4.))
                    .text(12.5)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.soft)
                    .child("Nothing created yet")
                    .into_any_element(),
            );
            for e in &site.empty {
                // Known only if berth has seen it with containers.
                let known = self.folder_of(self.at, e).is_some();
                let (name, hover, i) = (e.clone(), p.sel, self.at);
                rows.push(
                    div()
                        .px(u(13.))
                        .py(u(2.))
                        .min_h(u(27.))
                        .row()
                        .gap(u(8.))
                        .text_color(p.soft)
                        .child(div().rest().truncate().child(e.clone()))
                        .when(known, |d| {
                            d.child(
                                div()
                                    .id(SharedString::from(format!("compose-{e}")))
                                    .role(Role::Button)
                                    .aria_label(format!("Start {e}"))
                                    .flex_shrink_0()
                                    .px(u(8.))
                                    .py(u(2.))
                                    .rounded(px(6.))
                                    .hover(move |s| s.bg(hover))
                                    .font_weight(FontWeight::MEDIUM)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.compose_up(i, &name, cx);
                                    }))
                                    .child("Start"),
                            )
                        })
                        .into_any_element(),
                );
            }
        }
        let lost = match &site.link {
            Link::Lost(why) => Some(why.clone()),
            _ => None,
        };
        div()
            .w(u(276.))
            .flex_shrink_0()
            .col()
            .bg(p.panel)
            .rounded(px(12.))
            .overflow_hidden()
            .when_some(lost, |d, why| {
                d.child(
                    div()
                        .m(u(8.))
                        .mb_0()
                        .p(u(12.))
                        .rounded(px(8.))
                        .bg(p.sel)
                        .col()
                        .gap(u(3.))
                        .child(div().text_color(p.warn).font_weight(FontWeight::SEMIBOLD).child("Not connected"))
                        .child(div().text_color(p.soft).child(format!("{why}. berth keeps trying."))),
                )
            })
            .child(
                div()
                    .id("projects")
                    .flex_1()
                    .min_h_0()
                    .col()
                    .p(u(8.))
                    .overflow_y_scroll()
                    .track_scroll(&self.side_scroll)
                    .children(rows),
            )
            .into_any_element()
    }
}
