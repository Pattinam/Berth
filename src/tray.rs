//! The icon in the desktop's tray, by D-Bus (StatusNotifierItem): KDE has a place for it, GNOME
//! with its AppIndicator extension, Waybar and others.
//!
//! All that speaks to the bus does so on a thread of its own, so the window never waits for it.
//! After BoltTorrent 2.9.2 (`tray/linux.rs`), Copyright 2026 Piwqust, GPL-3.0-or-later.

use std::sync::mpsc;

use async_channel::Sender;
use ksni::{
    Category, Icon, MenuItem, OfflineReason, ToolTip,
    blocking::TrayMethods as _,
    menu::{MenuItem as Item, StandardItem},
};

use crate::home::Asked;

struct Sign {
    id: String,
    to: Sender<Asked>,
    /// What each computer does, in words.
    lines: Vec<String>,
}

impl ksni::Tray for Sign {
    fn id(&self) -> String {
        self.id.clone()
    }

    fn category(&self) -> Category {
        Category::ApplicationStatus
    }

    fn title(&self) -> String {
        "Berth".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        [16, 22, 24, 32, 48, 64].map(mark).into()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip { title: "Berth".into(), description: self.lines.join(", "), ..ToolTip::default() }
    }

    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.to.try_send(Asked::Turn(ksni::current_xdg_activation_token()));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: &str, enabled, activate: fn(&mut Sign)| {
            Item::Standard(StandardItem {
                // An underline would be a key; no computer's name has one.
                label: label.replace('_', "__"),
                enabled,
                activate: Box::new(activate),
                ..StandardItem::default()
            })
        };
        let mut all = vec![item("Open Berth", true, Sign::show), Item::Separator];
        if !self.lines.is_empty() {
            all.extend(self.lines.iter().map(|l| item(l, false, |_| {})));
            all.push(Item::Separator);
        }
        let mut quit = item("Quit", true, |this| {
            let _ = this.to.try_send(Asked::Quit);
        });
        if let Item::Standard(q) = &mut quit {
            q.shortcut = vec![vec!["Control".into(), "q".into()]];
        }
        all.push(quit);
        all
    }

    fn watcher_online(&self) {
        let _ = self.to.try_send(Asked::Panel(true));
    }

    fn watcher_offline(&self, _: OfflineReason) -> bool {
        let _ = self.to.try_send(Asked::Panel(false));
        // The panel may only be starting anew.
        true
    }
}

impl Sign {
    /// With the panel's leave to bring the window to the front.
    fn show(&mut self) {
        let _ = self.to.try_send(Asked::Show(ksni::current_xdg_activation_token()));
    }
}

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

/// Puts the icon up. What is sent to it are its lines; it goes when the sender does.
pub fn put_up(id: String, lines: Vec<String>, to: Sender<Asked>) -> mpsc::Sender<Vec<String>> {
    let (tell, told) = mpsc::channel::<Vec<String>>();
    let work = move || {
        // Nobody says that a panel is there, only that there is none, and that before this returns.
        let _ = to.try_send(Asked::Panel(true));
        let sign = Sign { id, to: to.clone(), lines };
        let Ok(handle) = sign.assume_sni_available(true).spawn() else {
            let _ = to.try_send(Asked::Panel(false));
            return;
        };
        while let Ok(lines) = told.recv() {
            handle.update(|s| s.lines = lines);
        }
        handle.shutdown().wait();
    };
    std::thread::Builder::new().name("berth-tray".into()).spawn(work).expect("a thread");
    tell
}

#[cfg(test)]
mod tests {
    use super::*;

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
