//! The icon in the desktop's tray.

use std::{cell::Cell, thread};

use async_channel::{Receiver, Sender};
use ksni::{Category, Icon, MenuItem, ToolTip, Tray, TrayMethods as _, menu::StandardItem};

use crate::home::Asked;

/// berth's mark, `n` dots wide: as `assets/desktop/berth.svg`. It has no ground of its own, so that it stands on
/// the panel's, dark or light, and its quay is seen on both.
fn mark(n: i32) -> Icon {
    const PARTS: [([f32; 4], [f32; 3]); 5] = [
        ([0., 0., 7., 5.], [208., 134., 32.]),
        ([8.5, 0., 7., 5.], [38., 150., 122.]),
        ([0., 6.5, 15.5, 5.], [52., 125., 208.]),
        ([17., 6.5, 7., 5.], [164., 98., 174.]),
        ([0., 13.5, 24., 2.], [134., 146., 153.]),
    ];
    let one = n as f32 / 24.;
    // It stands on whole dots, or its edges would be soft.
    let top = ((n as f32 - 15.5 * one) / 2.).round();
    let mut data = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let within = |at: i32, from: f32, long: f32| {
                let (from, to) = ((from * one).round(), ((from + long) * one).round());
                ((at + 1) as f32).min(to) - (at as f32).max(from)
            };
            let part = PARTS.iter().find(|([left, down, wide, high], _)| {
                within(x, *left, *wide) > 0. && within(y - top as i32, *down, *high) > 0.
            });
            // Alpha, red, green, blue.
            data.extend(part.map_or([0; 4], |(_, [r, g, b])| [255, *r as u8, *g as u8, *b as u8]));
        }
    }
    Icon { width: n, height: n, data }
}

struct Item {
    id: String,
    /// What it says of each computer.
    lines: Vec<String>,
    to: Sender<Asked>,
    /// Whether `Asked::Panel` was sent already.
    told: Cell<bool>,
}

impl Item {
    fn ask(&self, what: Asked) {
        // It fails only when berth is ending.
        let _ = self.to.try_send(what);
    }

    fn panel(&self, there: bool) {
        self.told.set(true);
        self.ask(Asked::Panel(there));
    }
}

/// In a menu of this protocol `_` marks the key for a line, and two of them are one that is seen.
fn label(text: &str) -> String {
    text.replace('_', "__")
}

impl Tray for Item {
    fn id(&self) -> String {
        self.id.clone()
    }

    fn title(&self) -> String {
        "Berth".into()
    }

    fn category(&self) -> Category {
        Category::ApplicationStatus
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        [16, 22, 24, 32, 48, 64].map(mark).into()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip { title: "Berth".into(), description: self.lines.join(", "), ..Default::default() }
    }

    fn activate(&mut self, _: i32, _: i32, leave: Option<String>) {
        self.ask(Asked::Turn(leave));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let open = StandardItem {
            label: "Open Berth".into(),
            activate: Box::new(|this: &mut Self, leave| this.ask(Asked::Show(leave))),
            ..Default::default()
        };
        let quit = StandardItem {
            label: "Quit".into(),
            shortcut: vec![vec!["Control".into(), "Q".into()]],
            activate: Box::new(|this: &mut Self, _| this.ask(Asked::Quit)),
            ..Default::default()
        };
        let mut all = vec![open.into(), MenuItem::Separator];
        if !self.lines.is_empty() {
            all.extend(
                self.lines
                    .iter()
                    .map(|l| StandardItem { label: label(l), enabled: false, ..Default::default() }.into()),
            );
            all.push(MenuItem::Separator);
        }
        all.push(quit.into());
        all
    }

    fn tray_available(&self) {
        self.panel(true);
    }

    fn tray_unavailable(&self, _: ksni::Error) -> bool {
        self.panel(false);
        // It stays registered, and comes back with the panel.
        true
    }
}

/// Puts the icon up. What is sent replaces its lines, and it goes when the sender does. All of it happens on a
/// thread of its own, for the window must never wait for D-Bus.
pub fn put_up(id: String, lines: Vec<String>, to: Sender<Asked>) -> Sender<Vec<String>> {
    let (tell, told) = async_channel::unbounded();
    let item = Item { id, lines, to: to.clone(), told: Cell::new(false) };
    let work = move || {
        // All there is to the icon happens on this one thread: ksni's own way would start another.
        match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(here) => here.block_on(stand(item, told)),
            Err(_) => item.panel(false),
        }
    };
    let started = thread::Builder::new().name("berth-tray".into()).spawn(work);
    if let Err(e) = started {
        eprintln!("Berth could not put its icon into the tray: {e}");
        let _ = to.try_send(Asked::Panel(false));
    }
    tell
}

/// The icon, as long as somebody may send new lines.
async fn stand(item: Item, lines: Receiver<Vec<String>>) {
    let to = item.to.clone();
    // berth may start before the panel does: then the icon waits for it.
    let handle = match item.assume_sni_available(true).spawn().await {
        Ok(handle) => handle,
        Err(e) => {
            eprintln!("Berth could not put its icon into the tray: {e}");
            let _ = to.try_send(Asked::Panel(false));
            return;
        }
    };
    // ksni says only when a panel is missing or changes. If it has said nothing, there is one. It cannot say
    // anything while this runs, so the last word is always the true one.
    let first = handle.update(|item| {
        if !item.told.get() {
            item.panel(true);
        }
    });
    first.await;
    while let Ok(new) = lines.recv().await {
        handle.update(|item| item.lines = new).await;
    }
    handle.shutdown().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_says_what_it_knows_of_the_computers() {
        let (to, _asked) = async_channel::unbounded();
        let mut item = Item { id: "berth".into(), lines: Vec::new(), to, told: Cell::new(false) };
        let said = |item: &Item| -> Vec<_> {
            item.menu()
                .iter()
                .map(|m| match m {
                    MenuItem::Standard(s) => (s.label.clone(), s.enabled),
                    _ => ("---".into(), true),
                })
                .collect()
        };
        let line = |text: &str, on| (text.to_owned(), on);
        assert_eq!(said(&item), [line("Open Berth", true), line("---", true), line("Quit", true)]);
        item.lines = vec!["my_server: 2/3".into()];
        assert_eq!(
            said(&item)[1..4],
            [line("---", true), line("my__server: 2/3", false), line("---", true)],
            "the line between is the protocol's `_`, twice"
        );
        assert_eq!(item.tool_tip().description, "my_server: 2/3");
    }

    #[test]
    fn the_mark_is_whole_in_every_size() {
        for n in [16, 22, 24, 32, 48, 64] {
            let icon = mark(n);
            assert_eq!(icon.data.len(), (n * n * 4) as usize);
            let mut colours: Vec<_> = icon.data.chunks(4).filter(|p| p[0] > 0).map(|p| p[1..].to_vec()).collect();
            colours.sort();
            colours.dedup();
            assert_eq!(colours.len(), 5, "four boxes and the quay at {n}");
            // The boxes stand apart: between the rows there is a line of nothing.
            let row = |y: i32| (0..n).all(|x| icon.data[((y * n + x) * 4) as usize] == 0);
            assert!((1..n).filter(|y| row(*y) && !row(*y - 1)).count() >= 3, "{n}");
        }
    }
}
