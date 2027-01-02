//! berth: Podman's containers by project, on this computer and others.
// Windows would open a console beside the window.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod act;
mod app;
mod away;
mod bar;
mod build_image;
mod build_sheet;
mod chrome;
mod deck;
mod demo;
mod doing;
mod drawer;
mod fetch;
mod finder;
mod hint;
mod home;
mod logs;
#[cfg(target_os = "macos")]
mod mac;
mod machine;
mod motion;
mod own;
mod podman;
mod prefs;
mod project;
mod projects;
mod pull;
mod quadlet;
mod run_image;
mod run_sheet;
mod settings;
mod sheet;
mod shelf;
mod side;
mod single;
mod stores;
#[cfg(test)]
mod tests;
mod theme;
#[cfg(target_os = "linux")]
mod tray;
mod units;
#[cfg(not(target_os = "linux"))]
mod vm;
#[cfg(windows)]
mod win;
mod wire;
mod words;

use gpui_kit::{AppContext as _, QuitMode};

use app::Berth;

fn main() {
    let version = std::env::args().any(|a| a == "--version");
    #[cfg(windows)]
    if version || std::env::var_os("BERTH_TIMES").is_some() {
        win::speak();
    }
    if version {
        println!("berth {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let demo = std::env::args().any(|a| a == "--demo");
    #[cfg(target_os = "macos")]
    vm::find_programs(mac::FOLDERS.map(Into::into));
    #[cfg(windows)]
    vm::find_programs(win::folders());
    let begun = *own::BEGUN.get_or_init(std::time::Instant::now);
    // The demo is a berth of its own, beside the real one.
    let name = if demo { "berth-demo" } else { "berth" };
    let leave = std::env::var("XDG_ACTIVATION_TOKEN").ok().filter(|t| !t.is_empty());
    let door = match single::start(name, leave.as_deref()) {
        single::Start::First(door) => Some(door),
        single::Start::Second => return,
        single::Start::Alone => None,
    };
    // `BERTH_TIMES=1 berth` tells how long it took to be there.
    let times = std::env::var_os("BERTH_TIMES").is_some();
    // It goes on without a window when it is in the tray.
    #[cfg(target_os = "linux")]
    let program = own::with_few_workers(gpui_kit::application);
    #[cfg(not(target_os = "linux"))]
    let program = gpui_kit::application();
    let program = program.with_assets(theme::Assets).with_quit_mode(QuitMode::Explicit);
    // A click on it in the Dock.
    #[cfg(target_os = "macos")]
    program.on_reopen(|cx| home::show(None, cx));
    program.run(move |cx| {
        let files = if demo { prefs::Files::none() } else { prefs::Files::own() };
        let (chosen, _) = files.prefs();
        let seen = files.seen().window;
        theme::init(cx);
        theme::apply(cx, &chosen, false);
        app::keys(cx);
        #[cfg(target_os = "macos")]
        mac::menu(cx);
        let new = move |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
            let view = cx.new(|cx| Berth::new(files, demo, window, cx));
            if demo {
                view.update(cx, |b, cx| {
                    b.demo_pace = std::time::Duration::from_millis(900);
                    b.demo(45, cx);
                    Berth::demo_goes_on(cx).detach();
                });
            }
            view.update(cx, |b, _| b.read_itself());
            if times {
                eprintln!("window made after {:?}", begun.elapsed());
                window.on_next_frame(move |window, _| {
                    eprintln!("first picture after {:?}", begun.elapsed());
                    window.on_next_frame(move |_, _| eprintln!("second picture after {:?}", begun.elapsed()));
                });
            }
            view
        };
        let (to, asked) = async_channel::unbounded();
        if let Some(door) = door {
            let to = to.clone();
            door.open(move |leave| {
                let _ = to.try_send(home::Asked::Show(leave));
            });
        }
        home::begin(name, seen, new, (to, asked), cx);
        cx.activate(true);
    });
}
