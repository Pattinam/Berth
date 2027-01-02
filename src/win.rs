//! What is different on Windows: the icon in the tray, what berth itself uses, and where things are.

use std::{
    cell::RefCell,
    mem::size_of,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::Duration,
};

use async_channel::Sender;
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, WPARAM},
    System::{
        Console::{ATTACH_PARENT_PROCESS, AttachConsole},
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        },
        LibraryLoader::GetModuleHandleW,
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{GetCurrentProcess, GetProcessHandleCount, GetProcessTimes},
    },
    UI::{
        Shell::{
            NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT,
            NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
        },
        WindowsAndMessaging::{
            ASFW_ANY, AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
            DestroyMenu, DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics, HICON, IDI_APPLICATION,
            IMAGE_ICON, LR_DEFAULTCOLOR, LoadIconW, LoadImageW, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, PostMessageW,
            PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SMTO_ABORTIFHUNG,
            SendMessageTimeoutW, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx,
            WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_NULL, WNDCLASSW,
        },
    },
};

use crate::{
    home::Asked,
    own::{Look, spent},
};

/// Where Podman's installers put it, for a berth that was started before its user signed in anew.
pub fn folders() -> Vec<PathBuf> {
    let of = |var: &str, rest: &str| std::env::var_os(var).map(|d| PathBuf::from(d).join(rest));
    [of("ProgramFiles", r"RedHat\Podman"), of("LOCALAPPDATA", r"Programs\Podman")].into_iter().flatten().collect()
}

/// A program with windows has no console. What it says is seen all the same where it was started from one.
pub fn speak() {
    // SAFETY: it takes a number and gives one.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// Only the program that the user has just started may bring a window to the front. It hands that on.
pub fn let_forward() {
    // SAFETY: as above.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().filter(|c| *c != 0).chain([0]).collect()
}

// ---- the icon in the tray ------------------------------------------------------------------------

const CLICKED: u32 = WM_APP + 1;
const CHANGED: u32 = WM_APP + 2;
const OPEN: usize = 1;
const QUIT: usize = 2;

/// The icon, as long as it is held.
pub struct Stand {
    lines: Arc<Mutex<Vec<String>>>,
    window: Option<isize>,
}

impl Stand {
    /// What it says from now on.
    pub fn try_send(&self, lines: Vec<String>) -> Result<(), ()> {
        *self.lines.lock().unwrap_or_else(PoisonError::into_inner) = lines;
        let window = self.window.ok_or(())?;
        // SAFETY: a window that is gone is an error, and nothing else.
        unsafe { PostMessageW(window as HWND, CHANGED, 0, 0) };
        Ok(())
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        if let Some(window) = self.window {
            // Waited for, but not long: an icon whose program has ended stays until the pointer comes by.
            // SAFETY: as above.
            unsafe { SendMessageTimeoutW(window as HWND, WM_CLOSE, 0, 0, SMTO_ABORTIFHUNG, 500, null_mut()) };
        }
    }
}

struct Item {
    lines: Arc<Mutex<Vec<String>>>,
    to: Sender<Asked>,
    icon: HICON,
    /// What Windows says to all when its panel has come back.
    panel_came: u32,
}

thread_local! {
    /// The one icon of this thread, for the function that Windows calls.
    static ITEM: RefCell<Option<Item>> = const { RefCell::new(None) };
}

/// Puts the icon up, on a thread of its own with a window that is never seen: Windows tells it of each click.
pub fn put_up(_: String, lines: Vec<String>, to: Sender<Asked>) -> Stand {
    let lines = Arc::new(Mutex::new(lines));
    let (tell, told) = mpsc::channel();
    let (of, asks) = (lines.clone(), to.clone());
    let work = move || stand(of, asks, &tell);
    let started = thread::Builder::new().name("berth-tray".into()).spawn(work);
    let window = started.ok().and_then(|_| told.recv().ok());
    if window.is_none() {
        let _ = to.try_send(Asked::Panel(false));
    }
    Stand { lines, window }
}

fn stand(lines: Arc<Mutex<Vec<String>>>, to: Sender<Asked>, tell: &mpsc::Sender<isize>) {
    let class = wide("berth-tray");
    // SAFETY: all names end with a zero and live until the calls are over; the window is used on this thread only.
    unsafe {
        let program = GetModuleHandleW(null());
        // A second icon of the same program finds the class made already, which is as good.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(hear),
            hInstance: program,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        });
        let (w, h) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        // The program's own, which build.rs puts in as the first.
        let mut icon = LoadImageW(program, 1 as _, IMAGE_ICON, w, h, LR_DEFAULTCOLOR);
        if icon.is_null() {
            icon = LoadIconW(null_mut(), IDI_APPLICATION);
        }
        let panel_came = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        ITEM.set(Some(Item { lines, to, icon, panel_came }));
        // Not one for messages alone: those are not told that the panel came back.
        let none = null_mut();
        let window = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, none, none, program, null());
        if window.is_null() {
            return;
        }
        let _ = tell.send(window as isize);
        add(window);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    }
}

/// What Windows is told of the icon.
fn about(window: HWND) -> NOTIFYICONDATAW {
    // SAFETY: a structure of numbers and handles, for which zero is a value.
    let mut it: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    it.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    it.hWnd = window;
    it.uID = 1;
    it.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    it.uCallbackMessage = CLICKED;
    ITEM.with_borrow(|item| {
        let Some(item) = item else { return };
        it.hIcon = item.icon;
        let lines = item.lines.lock().unwrap_or_else(PoisonError::into_inner);
        let text = tip(&lines, it.szTip.len());
        it.szTip[..text.len()].copy_from_slice(&text);
    });
    it
}

/// `Berth`, and a line for each computer, as far as they have room. It ends with a zero.
fn tip(lines: &[String], room: usize) -> Vec<u16> {
    let mut text = wide(&format!("Berth\n{}", lines.join("\n")));
    if text.len() > room {
        text.truncate(room - 1);
        // Not one half of a letter that takes two.
        if text.last().is_some_and(|c| (0xd800..0xdc00).contains(c)) {
            text.pop();
        }
        text.push(0);
    }
    text
}

/// In a menu `&` marks the key for a line, and two of them are one that is seen.
fn label(text: &str) -> Vec<u16> {
    wide(&text.replace('&', "&&"))
}

fn ask(what: Asked) {
    ITEM.with_borrow(|item| {
        if let Some(item) = item {
            // It fails only when berth is ending.
            let _ = item.to.try_send(what);
        }
    });
}

fn add(window: HWND) {
    let mut it = about(window);
    // SAFETY: the structure tells its own size.
    let there = unsafe { Shell_NotifyIconW(NIM_ADD, &it) } != 0;
    if there {
        it.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: as above.
        unsafe { Shell_NotifyIconW(NIM_SETVERSION, &it) };
    }
    // Without a panel it stands by until there is one.
    ask(Asked::Panel(there));
}

fn menu(window: HWND, x: i32, y: i32) {
    let lines = ITEM.with_borrow(|item| {
        item.as_ref().map(|i| i.lines.lock().unwrap_or_else(PoisonError::into_inner).clone()).unwrap_or_default()
    });
    // SAFETY: the texts end with a zero, and Windows copies them. The menu is taken away again.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, OPEN, wide("Open Berth").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        for l in &lines {
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, label(l).as_ptr());
        }
        if !lines.is_empty() {
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
        }
        AppendMenuW(menu, MF_STRING, QUIT, wide("Quit").as_ptr());
        // Without both of these the menu stays when the user clicks somewhere else.
        SetForegroundWindow(window);
        let chosen = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, x, y, window, null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        chosen
    };
    match chosen as usize {
        OPEN => ask(Asked::Show(None)),
        QUIT => ask(Asked::Quit),
        _ => {}
    }
}

/// What Windows tells the window.
unsafe extern "system" fn hear(window: HWND, what: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match what {
        CLICKED => match (l & 0xffff) as u32 {
            // By the mouse, and by the keyboard.
            NIN_SELECT | NIN_KEYSELECT => ask(Asked::Turn(None)),
            WM_CONTEXTMENU => menu(window, (w & 0xffff) as i16 as i32, (w >> 16 & 0xffff) as i16 as i32),
            _ => {}
        },
        // SAFETY: the structure tells its own size.
        CHANGED => drop(unsafe { Shell_NotifyIconW(NIM_MODIFY, &about(window)) }),
        // SAFETY: as above, and the window is this thread's.
        WM_CLOSE => unsafe {
            Shell_NotifyIconW(NIM_DELETE, &about(window));
            DestroyWindow(window);
        },
        // SAFETY: it ends this thread's own loop.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ if ITEM.with_borrow(|i| i.as_ref().is_some_and(|i| i.panel_came != 0 && i.panel_came == what)) => add(window),
        // SAFETY: what was given is handed on as it came.
        _ => return unsafe { DefWindowProcW(window, what, w, l) },
    }
    0
}

/// windows-sys has no name for it.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

// ---- what berth itself uses ----------------------------------------------------------------------

/// The processor time of all threads.
pub fn time() -> Option<Duration> {
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut begun, mut ended, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: the system writes into the four, which live until then.
    let good = unsafe { GetProcessTimes(GetCurrentProcess(), &mut begun, &mut ended, &mut kernel, &mut user) };
    // In steps of 100 ns.
    let of = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) * 100;
    (good != 0).then(|| Duration::from_nanos(of(kernel) + of(user)))
}

fn threads() -> Option<usize> {
    // SAFETY: the structure tells its own size, and the list is closed again.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if all == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..std::mem::zeroed() };
        let mut more = Process32FirstW(all, &mut one) != 0;
        let mut found = None;
        while more && found.is_none() {
            found = (one.th32ProcessID == std::process::id()).then_some(one.cntThreads as usize);
            more = Process32NextW(all, &mut one) != 0;
        }
        CloseHandle(all);
        found
    }
}

/// As the Task Manager tells it. What the graphics card does is not read.
pub fn look() -> Option<Look> {
    // SAFETY: a structure of numbers, whose size the system is told.
    let mut memory: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut files = 0;
    // SAFETY: the system writes into the two, which live until then.
    let good = unsafe {
        GetProcessHandleCount(GetCurrentProcess(), &mut files);
        GetProcessMemoryInfo(GetCurrentProcess(), &mut memory, size)
    };
    (good != 0).then_some(())?;
    Some(Look {
        at: jiff::Timestamp::now().as_millisecond(),
        cpu: spent()?,
        memory: memory.WorkingSetSize as u64,
        most: memory.PeakWorkingSetSize as u64,
        threads: threads().unwrap_or(0),
        files: files as usize,
        ..Look::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn berth_knows_what_it_uses() {
        let look = look().unwrap();
        assert!(look.memory > 1 << 20 && look.most >= look.memory && look.threads > 1 && look.files > 1, "{look:?}");
    }

    #[test]
    fn what_the_icon_says_has_room() {
        let said = |lines: &[&str], room| {
            let all = tip(&lines.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>(), room);
            assert!(all.len() <= room && all.last() == Some(&0));
            String::from_utf16(&all[..all.len() - 1]).unwrap()
        };
        assert_eq!(said(&["This laptop: 7/11", "attic: 5/5"], 128), "Berth\nThis laptop: 7/11\nattic: 5/5");
        assert_eq!(said(&["abcdef"], 9), "Berth\nab");
        // A sign that takes two is left out, and not halved.
        assert_eq!(said(&["a🚢"], 9), "Berth\na");
    }

    #[test]
    fn the_icon_comes_and_goes() {
        let (to, _asked) = async_channel::unbounded();
        let icon = put_up("berth".into(), vec!["This laptop: 1/1".into()], to);
        assert!(icon.window.is_some());
        icon.try_send(vec!["R&D: 2/2".into()]).unwrap();
        drop(icon);
    }
}
