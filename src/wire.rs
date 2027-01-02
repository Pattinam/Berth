//! The connection to Podman, and to another Berth: a Unix socket, and on Windows a named pipe.
//!
//! Both are named by a path, can be closed from another thread, and can be listened to many at once on one thread.

#[cfg(unix)]
pub use unix::{Closer, Ears, Hold, Listener, Wire, ears};
#[cfg(windows)]
pub use windows::{Closer, Ears, Hold, Listener, Wire, ears};

/// Two ends of one connection.
#[cfg(test)]
pub fn pair() -> std::io::Result<(Wire, Wire)> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NTH: AtomicU32 = AtomicU32::new(0);
    let name = format!("berth-pair-{}-{}", std::process::id(), NTH.fetch_add(1, Ordering::Relaxed));
    let path = std::env::temp_dir().join(name);
    let listener = Listener::bind(&path)?;
    let ours = Wire::connect(&path)?;
    let theirs = listener.accept()?;
    let _ = std::fs::remove_file(&path);
    Ok((ours, theirs))
}

#[cfg(unix)]
mod unix {
    use std::{
        io::{self, Read, Write},
        net::Shutdown,
        os::{
            fd::AsRawFd as _,
            unix::net::{UnixListener, UnixStream},
        },
        path::Path,
        time::Duration,
    };

    pub struct Wire(UnixStream);

    /// Closes a connection from another thread, which wakes the one that reads it.
    #[derive(Debug)]
    pub struct Closer(UnixStream);

    impl Closer {
        pub fn close(&self) {
            let _ = self.0.shutdown(Shutdown::Both);
        }
    }

    impl Wire {
        pub fn connect(path: &Path) -> io::Result<Self> {
            UnixStream::connect(path).map(Wire)
        }

        /// How long one read may wait; none: as long as it takes.
        pub fn set_patience(&mut self, patience: Option<Duration>) -> io::Result<()> {
            self.0.set_read_timeout(patience)
        }

        pub fn closer(&self) -> io::Result<Closer> {
            self.0.try_clone().map(Closer)
        }
    }

    impl Read for Wire {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl Write for Wire {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }

    pub struct Listener(UnixListener);

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            UnixListener::bind(path).map(Listener)
        }

        pub fn accept(&self) -> io::Result<Wire> {
            self.0.accept().map(|(s, _)| Wire(s))
        }
    }

    /// Listens to many at once.
    pub struct Ears(UnixStream);

    /// While somebody holds this, the ears listen.
    pub struct Hold(#[allow(dead_code)] UnixStream);

    pub fn ears() -> io::Result<(Hold, Ears)> {
        UnixStream::pair().map(|(a, b)| (Hold(a), Ears(b)))
    }

    impl Ears {
        /// From now on a read of it does not wait, but says `WouldBlock`.
        pub fn take(&self, wire: &mut Wire) -> io::Result<()> {
            wire.0.set_nonblocking(true)
        }

        /// Waits until there is something, and says for each whether it may have it. None: nobody holds on any more.
        pub fn wait<'a>(&self, all: impl Iterator<Item = &'a Wire>) -> Option<Vec<bool>> {
            let fds = std::iter::once(self.0.as_raw_fd()).chain(all.map(|w| w.0.as_raw_fd()));
            let mut fds: Vec<_> = fds.map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
            // SAFETY: the list is as long as it says, and what it names is borrowed and so open.
            while unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) } < 0 {
                if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                    return None;
                }
            }
            (fds[0].revents == 0).then(|| fds[1..].iter().map(|f| f.revents != 0).collect())
        }
    }
}

#[cfg(windows)]
mod windows {
    //! Everything asked of a pipe is asked "overlapped": the answer comes later, and an event tells of it. Only so can
    //! a wait have an end, and another thread close what is being read.

    use std::{
        cell::Cell,
        io::{self, Read, Write},
        os::windows::{
            ffi::OsStrExt as _,
            io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle},
        },
        path::Path,
        ptr::{null, null_mut},
        sync::{
            Arc, Mutex, PoisonError,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };

    use windows_sys::Win32::{
        Foundation::{
            ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_OPERATION_ABORTED, ERROR_PIPE_BUSY,
            ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
            INVALID_HANDLE_VALUE, STATUS_PENDING, WAIT_OBJECT_0,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
            ReadFile, SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT, WriteFile,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
                PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, WaitNamedPipeW,
            },
            Threading::{CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject},
        },
    };

    const SIZE: u32 = 64 * 1024;
    /// How long a pipe is waited for while it has all hands full.
    const BUSY: Duration = Duration::from_secs(5);

    /// An event that stays set until it is reset.
    #[derive(Debug)]
    struct Event(OwnedHandle);

    impl Event {
        fn new() -> io::Result<Self> {
            // SAFETY: it has no name and no attributes. The handle is a new one, and ours alone.
            unsafe { owned(CreateEventW(null(), 1, 0, null())) }.map(Event)
        }

        fn raw(&self) -> HANDLE {
            self.0.as_raw_handle()
        }

        fn set(&self) {
            // SAFETY: the handle is open as long as `self`.
            unsafe { SetEvent(self.raw()) };
        }

        fn is_set(&self) -> bool {
            // SAFETY: as above.
            unsafe { WaitForSingleObject(self.raw(), 0) == WAIT_OBJECT_0 }
        }
    }

    /// SAFETY: `handle` is new, and nobody else closes it.
    unsafe fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    /// The name of the pipe for a path: a pipe has its own already, and any other path is made into one.
    fn name(path: &Path) -> Vec<u16> {
        let text = path.to_string_lossy();
        let pipe = text.starts_with(r"\\.\pipe\") || text.starts_with("//./pipe/");
        let text = if pipe { text.into() } else { format!(r"\\.\pipe\{}", text.replace(['\\', '/', ':'], "-")) };
        std::ffi::OsStr::new(&text).encode_wide().chain([0]).collect()
    }

    /// Starts something, and waits until it is done, `over` is set or the time is up.
    fn finish(
        pipe: &OwnedHandle,
        over: Option<&Event>,
        patience: Option<Duration>,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32,
    ) -> io::Result<usize> {
        let done = Event::new()?;
        let pipe = pipe.as_raw_handle();
        // SAFETY: a structure of numbers and a handle, for which zero is a value.
        let mut o: OVERLAPPED = unsafe { std::mem::zeroed() };
        o.hEvent = done.raw();
        let o = &raw mut o;
        if start(pipe, o) == 0 {
            // SAFETY: it only reads what the call before it has left.
            match unsafe { GetLastError() } {
                ERROR_IO_PENDING => {}
                e => return Err(io::Error::from_raw_os_error(e as i32)),
            }
        }
        let both = [done.raw(), over.map_or(null_mut(), Event::raw)];
        let n = if over.is_some() { 2 } else { 1 };
        let ms = patience.map_or(INFINITE, |p| p.as_millis().clamp(1, INFINITE as u128 - 1) as u32);
        let mut moved = 0;
        // SAFETY: the events are open. Whatever comes, the last call waits until the system has let go of `o` and of
        // the bytes that were given to `start`, so neither is used after this returns.
        let good = unsafe {
            if WaitForMultipleObjects(n, both.as_ptr(), 0, ms) != WAIT_OBJECT_0 {
                CancelIoEx(pipe, o);
            }
            GetOverlappedResult(pipe, o, &mut moved, 1)
        };
        if good != 0 {
            return Ok(moved as usize);
        }
        let why = io::Error::last_os_error();
        if why.raw_os_error() != Some(ERROR_OPERATION_ABORTED as i32) {
            return Err(why);
        }
        let closed = over.is_some_and(Event::is_set);
        Err(if closed { io::ErrorKind::ConnectionAborted } else { io::ErrorKind::TimedOut }.into())
    }

    /// That the other end is gone is the end, and no error.
    fn ended(why: io::Error) -> io::Result<usize> {
        let code = why.raw_os_error().unwrap_or(0) as u32;
        let gone = matches!(code, ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA);
        if gone || why.kind() == io::ErrorKind::ConnectionAborted { Ok(0) } else { Err(why) }
    }

    pub struct Wire {
        // Before the pipe, for it has to be given up while that is open.
        ahead: Option<Ahead>,
        pipe: Arc<OwnedHandle>,
        over: Arc<Event>,
        patience: Option<Duration>,
    }

    /// Closes a connection from another thread, which wakes the one that reads it.
    #[derive(Debug)]
    pub struct Closer(Arc<Event>);

    impl Closer {
        pub fn close(&self) {
            self.0.set();
        }
    }

    impl Wire {
        fn new(pipe: OwnedHandle) -> io::Result<Self> {
            Ok(Wire { ahead: None, pipe: Arc::new(pipe), over: Arc::new(Event::new()?), patience: None })
        }

        pub fn connect(path: &Path) -> io::Result<Self> {
            let name = name(path);
            let until = Instant::now() + BUSY;
            // The other end may not act in our name: it need not even know who we are.
            let how = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS;
            loop {
                // SAFETY: the name ends with a zero, and the handle is a new one.
                let pipe = unsafe {
                    let both = GENERIC_READ | GENERIC_WRITE;
                    owned(CreateFileW(name.as_ptr(), both, 0, null(), OPEN_EXISTING, how, null_mut()))
                };
                match pipe {
                    Ok(pipe) => return Wire::new(pipe),
                    Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && Instant::now() < until => {
                        // SAFETY: as above.
                        unsafe { WaitNamedPipeW(name.as_ptr(), 100) };
                    }
                    Err(e) => return Err(e),
                }
            }
        }

        /// How long one read may wait; none: as long as it takes.
        pub fn set_patience(&mut self, patience: Option<Duration>) -> io::Result<()> {
            self.patience = patience;
            Ok(())
        }

        pub fn closer(&self) -> io::Result<Closer> {
            Ok(Closer(self.over.clone()))
        }
    }

    impl Read for Wire {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if let Some(ahead) = &mut self.ahead {
                return ahead.read(buf).or_else(ended);
            }
            let (to, size) = (buf.as_mut_ptr(), buf.len().min(SIZE as usize) as u32);
            // SAFETY: `finish` does not return before the system has let go of `buf`.
            let start = |pipe, o| unsafe { ReadFile(pipe, to, size, null_mut(), o) };
            finish(&self.pipe, Some(&self.over), self.patience, start).or_else(ended)
        }
    }

    impl Write for Wire {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let (from, size) = (buf.as_ptr(), buf.len().min(SIZE as usize) as u32);
            // SAFETY: as for reading.
            finish(&self.pipe, Some(&self.over), None, |pipe, o| unsafe { WriteFile(pipe, from, size, null_mut(), o) })
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    pub struct Listener {
        name: Vec<u16>,
        /// The end that the next one comes to.
        next: Mutex<OwnedHandle>,
    }

    /// Only the user, the system and its administrators may write into it: that is what Windows does unasked.
    fn stand(name: &[u16], first: bool) -> io::Result<OwnedHandle> {
        let how = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
        let kind = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: the name ends with a zero, and the handle is a new one.
        unsafe { owned(CreateNamedPipeW(name.as_ptr(), how, kind, PIPE_UNLIMITED_INSTANCES, SIZE, SIZE, 0, null())) }
    }

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            let name = name(path);
            let next = Mutex::new(stand(&name, true)?);
            Ok(Listener { name, next })
        }

        pub fn accept(&self) -> io::Result<Wire> {
            let mut next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
            // SAFETY: `finish` keeps what the system writes to until it is done.
            let come = finish(&next, None, None, |pipe, o| unsafe { ConnectNamedPipe(pipe, o) });
            match come {
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) => {}
                // It came and went before it was let in: its end is read like any other.
                Err(e) if e.raw_os_error() == Some(ERROR_NO_DATA as i32) => {}
                other => drop(other?),
            }
            let come = std::mem::replace(&mut *next, stand(&self.name, false)?);
            Wire::new(come)
        }
    }

    /// Listens to many at once. All of them ring the same bell.
    pub struct Ears(Arc<Bell>);

    /// While somebody holds this, the ears listen.
    pub struct Hold(Arc<Bell>);

    struct Bell {
        rings: Event,
        over: AtomicBool,
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            self.0.over.store(true, Ordering::SeqCst);
            self.0.rings.set();
        }
    }

    pub fn ears() -> io::Result<(Hold, Ears)> {
        let bell = Arc::new(Bell { rings: Event::new()?, over: AtomicBool::new(false) });
        Ok((Hold(bell.clone()), Ears(bell)))
    }

    impl Ears {
        /// From now on a read of it does not wait, but says `WouldBlock`.
        pub fn take(&self, wire: &mut Wire) -> io::Result<()> {
            wire.ahead = Some(Ahead::new(wire.pipe.clone(), self.0.clone()));
            Ok(())
        }

        /// Waits until there is something, and says for each whether it may have it. None: nobody holds on any more.
        pub fn wait<'a>(&self, all: impl Iterator<Item = &'a Wire>) -> Option<Vec<bool>> {
            let all: Vec<&Wire> = all.collect();
            loop {
                // First the bell is stilled and then everybody asked, so nobody can come in between unheard. A read
                // that begins stills it too, but none begins in here.
                // SAFETY: the event is open as long as `self`.
                unsafe { ResetEvent(self.0.rings.raw()) };
                if self.0.over.load(Ordering::SeqCst) {
                    return None;
                }
                let ready: Vec<bool> = all.iter().map(|w| w.ahead.as_ref().is_none_or(Ahead::ready)).collect();
                if ready.contains(&true) {
                    return Some(ready);
                }
                // SAFETY: as above.
                if unsafe { WaitForSingleObject(self.0.rings.raw(), INFINITE) } != WAIT_OBJECT_0 {
                    return None;
                }
            }
        }
    }

    const PIECE: usize = 16 * 1024;

    /// What the system writes into while a read is on its way.
    struct Room {
        o: OVERLAPPED,
        bytes: [u8; PIECE],
    }

    /// A read that is on its way while nobody waits for it.
    struct Ahead {
        pipe: Arc<OwnedHandle>,
        bell: Arc<Bell>,
        /// From a `Box`, and only reached by this pointer: the system writes there too.
        room: *mut Room,
        going: Cell<bool>,
    }

    // SAFETY: the room is this one's alone, and the system does not mind which thread asks.
    unsafe impl Send for Ahead {}

    impl Ahead {
        fn new(pipe: Arc<OwnedHandle>, bell: Arc<Bell>) -> Self {
            // SAFETY: a structure of numbers and a handle, for which zero is a value.
            let o: OVERLAPPED = unsafe { std::mem::zeroed() };
            let room = Box::into_raw(Box::new(Room { o, bytes: [0; PIECE] }));
            Ahead { pipe, bell, room, going: Cell::new(false) }
        }

        /// Whether the read has ended, or none is on its way, so that it is worth asking.
        fn ready(&self) -> bool {
            // SAFETY: the room is there as long as `self`. The system changes this number last, from another thread.
            !self.going.get()
                || unsafe { (&raw const (*self.room).o.Internal).read_volatile() } as i32 != STATUS_PENDING
        }

        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let pipe = self.pipe.as_raw_handle();
            if !self.going.get() {
                let size = buf.len().min(PIECE) as u32;
                // SAFETY: nothing is on its way, so the room is ours; and it stays until `drop` has seen the end.
                let begun = unsafe {
                    (&raw mut (*self.room).o).write(std::mem::zeroed());
                    (*self.room).o.hEvent = self.bell.rings.raw();
                    let to = (&raw mut (*self.room).bytes).cast::<u8>();
                    ReadFile(pipe, to, size, null_mut(), &raw mut (*self.room).o)
                };
                if begun == 0 {
                    // SAFETY: it only reads what the call before it has left.
                    match unsafe { GetLastError() } {
                        ERROR_IO_PENDING => {}
                        e => return Err(io::Error::from_raw_os_error(e as i32)),
                    }
                }
                self.going.set(true);
            }
            if !self.ready() {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            self.going.set(false);
            let mut n = 0;
            // SAFETY: the read has ended, so the system has let go of the room.
            unsafe {
                if GetOverlappedResult(pipe, &raw const (*self.room).o, &mut n, 0) == 0 {
                    return Err(io::Error::last_os_error());
                }
                let n = (n as usize).min(buf.len());
                buf[..n].copy_from_slice(&(&(*self.room).bytes)[..n]);
                Ok(n)
            }
        }
    }

    impl Drop for Ahead {
        fn drop(&mut self) {
            let pipe = self.pipe.as_raw_handle();
            // SAFETY: the room goes only when the system has let go of it. The bell is not waited for, as others ring
            // it too; a read that was called off ends at once.
            unsafe {
                if self.going.get() {
                    CancelIoEx(pipe, &raw const (*self.room).o);
                    while !self.ready() {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
                drop(Box::from_raw(self.room));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{ErrorKind, Read as _, Write as _},
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };

    use super::*;

    #[test]
    fn what_is_said_at_one_end_is_heard_at_the_other() {
        let (mut ours, mut theirs) = pair().unwrap();
        ours.write_all(b"hello").unwrap();
        let mut five = [0; 5];
        theirs.read_exact(&mut five).unwrap();
        assert_eq!(&five, b"hello");
        // The last words are heard though the other end is gone, and then the end.
        theirs.write_all(b"bye").unwrap();
        drop(theirs);
        let mut rest = Vec::new();
        ours.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"bye");
    }

    #[test]
    fn a_read_ends_when_its_time_is_up_and_when_another_closes_it() {
        let (mut ours, _theirs) = pair().unwrap();
        ours.set_patience(Some(Duration::from_millis(50))).unwrap();
        let why = ours.read(&mut [0; 8]).unwrap_err().kind();
        assert!(matches!(why, ErrorKind::TimedOut | ErrorKind::WouldBlock), "{why:?}");
        ours.set_patience(None).unwrap();
        let closer = ours.closer().unwrap();
        let (tell, told) = mpsc::channel();
        thread::spawn(move || tell.send(ours.read(&mut [0; 8]).unwrap()).unwrap());
        thread::sleep(Duration::from_millis(50));
        closer.close();
        assert_eq!(told.recv_timeout(Duration::from_secs(5)), Ok(0));
    }

    /// More than the 64 that Windows waits for by one call.
    #[test]
    fn one_hears_many_until_nobody_holds_on() {
        let (hold, ears) = ears().unwrap();
        let (mut ours, mut theirs): (Vec<_>, Vec<_>) = (0..100).map(|_| pair().unwrap()).unzip();
        ours.iter_mut().for_each(|w| ears.take(w).unwrap());
        let (tell, told) = mpsc::channel();
        let all = thread::spawn(move || {
            let mut buf = [0; 64];
            while let Some(ready) = ears.wait(ours.iter()) {
                for (i, w) in ours.iter_mut().enumerate().filter(|(i, _)| ready[*i]) {
                    match w.read(&mut buf) {
                        Ok(n) => tell.send((i, buf[..n].to_vec())).unwrap(),
                        Err(e) => assert_eq!(e.kind(), ErrorKind::WouldBlock),
                    }
                }
            }
        });
        for round in 0..20u8 {
            for i in [99, 0, 70, 3] {
                theirs[i].write_all(&[round]).unwrap();
            }
            let mut heard: Vec<_> = (0..4).map(|_| told.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
            heard.sort();
            assert_eq!(heard, [0, 3, 70, 99].map(|i| (i, vec![round])));
        }
        let begun = Instant::now();
        drop(hold);
        all.join().unwrap();
        assert!(begun.elapsed() < Duration::from_secs(1));
    }
}
