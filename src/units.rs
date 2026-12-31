//! The units of systemd in the window: beside what Podman lists, open beside the list, and in a sheet
//! where one is changed.

use std::collections::{HashMap, HashSet};

use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    base::TestSupportExt as _,
    component::input::{Textarea, TextareaState},
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    act::What,
    app::{Berth, Page, Pane, Site, Tab, Wire},
    chrome,
    doing::Of,
    finder::Go,
    motion::{self, Spot},
    podman::{Container, State, secret},
    quadlet::{self, Unit},
    theme::{MONO, Palette, Words as _, button, key, keys, u},
};

/// A unit's file while it is changed.
pub struct Edit {
    /// Its computer.
    key: String,
    unit: Unit,
    pub text: Entity<TextareaState>,
    /// What was written, while there is no window to write in.
    kept: Option<String>,
    /// Why it was not kept.
    pub trouble: Option<String>,
    saving: bool,
    /// Esc was pressed once with something unsaved.
    warned: bool,
}

const VEIL: &str = "••••••••";

/// A line as it is shown: without the values that are nobody's business. `on` is whether it goes on from a
/// line of the environment.
fn veiled(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    // By words, where a word in quotes may have spaces in it.
    while !rest.is_empty() {
        let start = rest.len() - rest.trim_start().len();
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let mut quote = None;
        let end = rest
            .char_indices()
            .find(|(_, c)| match quote {
                Some(q) if *c == q => {
                    quote = None;
                    false
                }
                Some(_) => false,
                None if matches!(c, '"' | '\'') => {
                    quote = Some(*c);
                    false
                }
                None => c.is_whitespace(),
            })
            .map_or(rest.len(), |(i, _)| i);
        let word = &rest[..end];
        // `Environment=TOKEN=x`, `"TOKEN=x y"` and `--token=x` all have the name before some equals sign.
        let hide = word.match_indices('=').find(|(i, _)| {
            let name = word[..*i].rsplit(['=', '"', '\'']).next().unwrap_or("");
            // A key of the unit itself is no secret: `PublishPort=`, `AutoUpdate=`.
            let of_unit = !word[..*i].contains(['=', '"', '\'', '-']) && name.starts_with(char::is_uppercase);
            let plain = name.chars().any(char::is_lowercase);
            let is_name = name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
            is_name && !(of_unit && plain) && secret(name, word[i + 1..].trim_matches(['"', '\'']))
        });
        match hide {
            Some((i, _)) => {
                out.push_str(&word[..=i]);
                out.push_str(VEIL);
            }
            None => out.push_str(word),
        }
        rest = &rest[end..];
    }
    out
}

impl Site {
    /// The unit that a container belongs to, if its file is known. For one that is made by a pattern or by a
    /// service of another kind there is none, and Podman does what is asked.
    pub fn unit_of(&self, c: &Container) -> Option<&Unit> {
        let name = c.unit.as_ref()?;
        self.units.iter().find(|u| u.service == *name)
    }

    /// The id that a container has now. One of systemd's is another container each time it runs.
    pub fn now_called(&self, id: &str) -> String {
        let mut id = id;
        while let Some(new) = self.moved.get(id) {
            id = new;
        }
        id.to_owned()
    }

    /// What of the old containers goes on in the new, by their units.
    pub fn carry_over(&mut self, all: &[Container]) {
        let there: HashSet<&str> = all.iter().map(|c| c.id.as_str()).collect();
        let old: Vec<(String, String)> = self
            .projects
            .iter()
            .flat_map(|p| &p.boxes)
            .filter(|c| !there.contains(c.id.as_str()))
            .filter_map(|c| Some((c.unit.clone()?, c.id.clone())))
            .collect();
        for (unit, id) in old {
            let Some(new) = all.iter().find(|c| c.unit.as_ref() == Some(&unit)).map(|c| c.id.clone()) else { continue };
            if let Some(u) = self.uses.remove(&id) {
                self.uses.insert(new.clone(), u);
            }
            if let Some(d) = self.doing.remove(&id) {
                self.doing.insert(new.clone(), d);
            }
            if self.row.as_ref() == Some(&id) {
                self.row = Some(new.clone());
            }
            self.moved.remove(&new);
            self.moved.insert(id, new);
        }
    }

    /// The volumes that units name, by the ids of their containers: also of those that do not run.
    pub fn unit_volumes(&self) -> HashMap<String, Vec<String>> {
        let boxes = self.projects.iter().flat_map(|p| &p.boxes);
        boxes.filter_map(|c| Some((c.id.clone(), quadlet::volumes(self.unit_of(c)?, &self.units)))).collect()
    }
}

impl Berth {
    /// Reads the units of a computer. One reading at a time; what changed meanwhile is read after it.
    pub fn read_units(&mut self, i: usize) {
        let s = &mut self.sites[i];
        if self.still {
            s.units = self.demo_units.get(&s.key).cloned().unwrap_or_else(|| crate::demo::units(&s.key));
            return;
        }
        if std::mem::replace(&mut s.units_reading, true) {
            s.units_again = true;
            return;
        }
        let (wire, key) = (self.wire.clone(), s.key.clone());
        std::thread::spawn(move || {
            let got = quadlet::read(&key).ok();
            let _ = wire.try_send(Wire::Units(key, got));
        });
    }

    pub fn units_came(&mut self, key: &str, got: Option<Vec<Unit>>) {
        let Some(i) = self.sites.iter().position(|s| s.key == key) else { return };
        let s = &mut self.sites[i];
        s.units_reading = false;
        let again = std::mem::take(&mut s.units_again);
        // A computer without systemd has none; one that did not answer keeps what is known.
        if let Some(new) = got
            && new != s.units
        {
            s.units = new;
            self.arrange(i);
        }
        if again {
            self.read_units(i);
        }
    }

    /// The unit of the chosen container.
    pub fn chosen_unit(&self) -> Option<&Unit> {
        let s = self.site();
        s.unit_of(&s.current()?.boxes[self.row()?])
    }

    /// The tab that is on: a container without a unit has none for it.
    pub fn tab_on(&self) -> Tab {
        if self.tab == Tab::Unit && self.chosen_unit().is_none() { Tab::Settings } else { self.tab }
    }

    pub fn next_tab(&mut self, cx: &mut Context<Self>) {
        self.tab = match self.tab_on() {
            Tab::Logs => Tab::Settings,
            Tab::Settings if self.chosen_unit().is_some() => Tab::Unit,
            _ => Tab::Logs,
        };
        self.open_scroll.scroll_to_bottom();
        self.drawer_scroll.set_offset(Default::default());
        cx.notify();
    }

    // ---- open beside the list -------------------------------------------------------------------

    pub fn unit_of_box(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let site = self.site();
        let Some(unit) = self.chosen_unit() else { return div().into_any_element() };
        let c = self.row().and_then(|r| site.current()?.boxes.get(r));
        let shown = !self.reveal.is_empty();
        let mut notes: Vec<(String, bool)> = Vec::new();
        notes.push((
            if unit.by_itself() { "systemd starts it by itself" } else { "systemd starts it only when it is told to" }
                .into(),
            false,
        ));
        if unit.more > 0 {
            let n = unit.more;
            let more = if n == 1 { "1 more file changes".to_owned() } else { format!("{n} more files change") };
            notes.push((format!("{more} it: {}.d", unit.file), false));
        }
        if !unit.known {
            notes.push(("systemd has not read this file. Change and save it here, and it does".into(), true));
        } else if unit.old {
            notes.push((
                "systemd has read an older version of this file. Save it here, and it reads it anew".into(),
                true,
            ));
        } else if c.is_some_and(|c| c.up() && c.started > 0 && c.started < unit.changed) {
            notes.push(("It runs as an older version of this file says. Restart it to use this one".into(), true));
        }
        let lines = unit.text.lines().map(|l| {
            let title = l.trim_start().starts_with('[');
            let remark = l.trim_start().starts_with(['#', ';']);
            let text = if shown { l.to_owned() } else { veiled(l) };
            div()
                .min_h(u(20.))
                .when(title, |d| d.font_weight(FontWeight::BOLD))
                .text_color(if remark { p.faint } else { p.ink })
                .child(SharedString::from(text))
        });
        div()
            .id("unit-of")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.drawer_scroll)
            .px(u(22.))
            .pb(u(18.))
            .child(div().text_color(p.soft).child(site.tilde(&unit.path)))
            .children(
                notes
                    .into_iter()
                    .map(|(t, mind)| div().text(12.5).text_color(if mind { p.warn } else { p.faint }).child(t)),
            )
            .child(div().mt(u(10.)).font_family(MONO).text(12.).line_height(u(20.)).children(lines))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui_kit::MouseDownEvent, window, cx| {
                    if e.click_count == 2 {
                        this.edit_unit(window, cx);
                    }
                }),
            )
            .into_any_element()
    }

    // ---- changing one ---------------------------------------------------------------------------

    /// E: the file of the chosen container's unit, to be changed.
    pub fn edit_unit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Projects || self.sheet() || self.finder.is_some() || self.ask.is_some() {
            return;
        }
        let Some(unit) = self.chosen_unit().cloned() else {
            let s = self.site();
            let name = self.row().and_then(|r| Some(s.shorts[s.at()?][r].clone()));
            if let Some(n) = name.filter(|_| self.pane == Pane::Boxes) {
                self.say(format!("{n} has no unit file"), "It does not belong to systemd.".into(), false, None, cx);
            }
            return;
        };
        self.open_unit(self.site().key.clone(), unit, None, window, cx);
    }

    fn open_unit(
        &mut self,
        key: String,
        unit: Unit,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = text.unwrap_or_else(|| unit.text.clone());
        let text = cx.new(|cx| TextareaState::new(window, cx).default_value(now));
        text.update(cx, |t, cx| t.focus(window, cx));
        self.edit = Some(Edit { key, unit, text, kept: None, trouble: None, saving: false, warned: false });
        cx.notify();
    }

    /// Before the window goes: what was written is not lost with it.
    pub fn keep_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = &mut self.edit {
            e.kept = Some(e.text.read(cx).value().to_string());
        }
    }

    pub fn edit_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = self.edit.take() {
            self.open_unit(e.key, e.unit, e.kept, window, cx);
        }
    }

    fn changed_in(e: &Edit, cx: &Context<Self>) -> bool {
        e.text.read(cx).value().as_ref() != e.unit.text
    }

    /// Esc: what is written goes only when it is pressed twice.
    pub fn leave_unit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = &self.edit else { return };
        if e.saving {
            return;
        }
        let changed = Self::changed_in(e, cx);
        let Some(e) = &mut self.edit else { return };
        if changed && !std::mem::replace(&mut e.warned, true) {
            e.trouble = Some("It is not saved. Esc once more leaves the file as it was".into());
        } else {
            self.edit = None;
            self.rest(window, cx);
        }
        cx.notify();
    }

    pub fn save_unit(&mut self, cx: &mut Context<Self>) {
        let Some(e) = &mut self.edit else { return };
        if e.saving || !e.unit.own {
            return;
        }
        let mut text = e.text.read(cx).value().to_string();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        (e.saving, e.trouble, e.warned) = (true, None, false);
        let (wire, key, unit) = (self.wire.clone(), e.key.clone(), e.unit.clone());
        cx.notify();
        if self.still {
            let done = self.demo_save(&key, &unit, &text);
            return self.hear(vec![Wire::Saved(key, unit.path, done)], cx);
        }
        std::thread::spawn(move || {
            let done = quadlet::save(&key, &unit, &text).map_err(|e| e.to_string());
            let _ = wire.try_send(Wire::Saved(key, unit.path, done));
        });
    }

    pub fn saved(&mut self, key: &str, path: &str, done: Result<Option<String>, String>, cx: &mut Context<Self>) {
        let Some(e) = self.edit.as_mut().filter(|e| e.key == key && e.unit.path == path) else { return };
        e.saving = false;
        let warning = match done {
            Err(why) => {
                e.trouble = Some(why);
                return cx.notify();
            }
            Ok(w) => w,
        };
        let (service, file) = (e.unit.service.clone(), e.unit.file.clone());
        self.edit = None;
        self.unwritten = true;
        let Some(i) = self.sites.iter().position(|s| s.key == key) else { return };
        self.read_units(i);
        self.arrange(i);
        let s = &self.sites[i];
        let of = s.projects.iter().flat_map(|p| &p.boxes).find(|c| c.unit.as_ref() == Some(&service));
        let (more, offer) = match of {
            Some(c) => {
                let name = s.short(&c.id).unwrap_or_default();
                let (what, more) = if c.up() {
                    (What::Restart, format!("{name} runs as before until it is started again"))
                } else {
                    (What::Start, String::new())
                };
                (more, Some((format!("{} {name}", what.name()).into(), Go::Do(i, what, Of::Box(c.id.clone())))))
            }
            None => ("It counts when what uses it is started again".to_owned(), None),
        };
        self.say(format!("Saved {file}"), warning.unwrap_or(more), false, offer, cx);
    }

    pub fn edit_layer(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if std::mem::take(&mut self.unwritten) {
            self.rest(window, cx);
        }
        let v = self.edit_shown.tick(self.edit.is_some(), motion::DIALOG_IN, motion::DIALOG_OUT, window, cx)?;
        let round = chrome::corners(window);
        let smoke = div()
            .id("unit-smoke")
            .cover()
            .middle()
            .bg(p.smoke.opacity(p.smoke.a * v))
            .rounded_tl(round.top_left)
            .rounded_tr(round.top_right)
            .rounded_bl(round.bottom_left)
            .rounded_br(round.bottom_right);
        let Some(e) = &self.edit else { return Some(smoke.into_any_element()) };
        let site = self.sites.iter().find(|s| s.key == e.key)?;
        let changed = Self::changed_in(e, cx);
        // The files that belong to it can be opened from here, as long as nothing is lost by it.
        let spot = Spot::default();
        let ground = motion::glider("unit-files", &spot, p.sel, px(6.), window, cx);
        let files = std::iter::once(&e.unit).chain(e.unit.names(&site.units)).enumerate().map(|(k, of)| {
            let (on, hover, to) = (k == 0, p.sel, of.clone());
            div()
                .id(SharedString::from(format!("unit-{}", of.file)))
                .role(Role::Button)
                .aria_label(of.file.clone())
                .aria_selected(on)
                .flex_shrink_0()
                .px(u(10.))
                .py(u(4.))
                .rounded(px(6.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if on {
                    p.ink
                } else if changed {
                    p.faint
                } else {
                    p.soft
                })
                .when(on, |d| d.relative().child(spot.mark()))
                .when(!on && !changed, |d| {
                    d.hover(move |s| s.bg(hover)).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let key = this.edit.as_ref().map(|e| e.key.clone()).unwrap_or_default();
                        this.open_unit(key, to.clone(), None, window, cx);
                    }))
                })
                .child(of.file.clone())
                .test_support()
        });
        let far = if site.here() { String::new() } else { format!(" on {}", site.name()) };
        let foot = match (&e.trouble, e.saving, e.unit.own) {
            (Some(t), ..) => (t.clone(), true),
            (_, true, _) => ("Quadlet checks it".into(), false),
            (_, _, false) => ("Only an administrator can change this file".into(), false),
            _ => (format!("{}{far}", site.tilde(&e.unit.path)), false),
        };
        let card = div()
            .id("unit-sheet")
            .role(Role::Dialog)
            .aria_label(format!("Unit file {}", e.unit.file))
            .occlude()
            .w(u(760.))
            .max_w(gpui_kit::relative(0.94))
            .h(gpui_kit::relative(0.8))
            .max_h(u(680.))
            .col()
            .rounded(px(14.))
            .border_1()
            .border_color(p.line)
            .bg(p.raise)
            .shadow(p.shadow())
            .child(
                div()
                    .flex_shrink_0()
                    .h(u(52.))
                    .row()
                    .px(u(14.))
                    .child(div().relative().row().gap(u(4.)).child(ground).children(files)),
            )
            .child(
                div().flex_1().min_h_0().border_t_1().border_b_1().border_color(p.line).child(
                    Textarea::new(&e.text)
                        .aria_label("Unit file")
                        .appearance(false)
                        .bordered(false)
                        .readonly(!e.unit.own || e.saving)
                        .h(gpui_kit::relative(1.))
                        .px(u(18.))
                        .py(u(12.))
                        .font_family(MONO)
                        .text(12.5)
                        .line_height(u(21.)),
                ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .min_h(u(58.))
                    .row()
                    .gap(u(8.))
                    .pl(u(22.))
                    .pr(u(14.))
                    .py(u(10.))
                    .child(
                        div()
                            .id("unit-word")
                            .role(Role::Status)
                            .aria_label(foot.0.clone())
                            .rest()
                            .text(12.5)
                            .text_color(if foot.1 { p.warn } else { p.soft })
                            .when(foot.1, |d| d.font_weight(FontWeight::MEDIUM))
                            .child(foot.0)
                            .test_support(),
                    )
                    .child(
                        button("unit-no", None, Some("Close".into()), false, p)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.leave_unit(window, cx)))
                            .child(key("Esc", p))
                            .test_support(),
                    )
                    .when(e.unit.own, |d| {
                        d.child(
                            button("unit-yes", Some("check"), Some("Save".into()), true, p)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_unit(cx)))
                                .child(div().opacity(0.7).text(11.5).child(keys("Ctrl S")))
                                .test_support(),
                        )
                    }),
            );
        Some(
            smoke
                .occlude()
                .child(
                    motion::rise_by(card, v, motion::RISE)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
                .into_any_element(),
        )
    }

    /// What is asked of systemd for these containers, by their ids.
    pub fn under(&self, i: usize, ids: &[String]) -> crate::act::Under {
        let s = &self.sites[i];
        let boxes = s.projects.iter().flat_map(|p| &p.boxes).filter(|c| ids.contains(&c.id));
        let units = boxes.filter_map(|c| Some((c.id.clone(), s.unit_of(c)?.service.clone()))).collect();
        crate::act::Under { computer: s.key.clone(), units }
    }
}

/// Whether a container is one that only its unit tells of.
pub fn only_unit(c: &Container) -> bool {
    c.state != State::Running && quadlet::unit_in(&c.id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_in_a_unit_are_veiled_and_nothing_else() {
        for (line, shown) in [
            ("Environment=API_TOKEN=abc COLOUR=green", "Environment=API_TOKEN=•••••••• COLOUR=green"),
            ("Environment=\"DB_PASSWORD=a b c\" \"X=1 2\"", "Environment=\"DB_PASSWORD=•••••••• \"X=1 2\""),
            ("  SESSION_SECRET=x \\", "  SESSION_SECRET=•••••••• \\"),
            ("Environment=URL=postgres://me:pw@db/x", "Environment=URL=••••••••"),
            ("Exec=serve --admin-password=abc --port=80", "Exec=serve --admin-password=•••••••• --port=80"),
            ("PublishPort=127.0.0.1:80:80", "PublishPort=127.0.0.1:80:80"),
            ("Secret=db-key,type=env", "Secret=db-key,type=env"),
            ("Image=docker.io/library/key:1", "Image=docker.io/library/key:1"),
            ("[Container]", "[Container]"),
            ("", ""),
        ] {
            assert_eq!(veiled(line), shown);
        }
    }
}
