//! Just enough HTTP/1.1 for Podman's socket.
//!
//! [`get`] and [`ask`] read. Whatever changes something on a computer goes through [`tell`], [`give`] or
//! [`post`], and only `act.rs`, `stores.rs`, `pull.rs` and `run_image.rs` call them.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    os::{
        fd::{AsRawFd, RawFd},
        unix::net::UnixStream,
    },
    path::Path,
    time::Duration,
};

/// An answer whose body is read as it comes. Podman's streams end only when they are closed.
pub struct Answer {
    from: BufReader<UnixStream>,
    body: Body,
}

#[derive(Clone)]
enum Body {
    /// So much of the chunk is left; the next header follows it.
    Chunked {
        left: usize,
        first: bool,
        done: bool,
    },
    Sized {
        left: usize,
    },
    UntilClosed,
}

/// Closes a stream from another thread, which wakes the one that reads it.
#[derive(Debug)]
pub struct Closer(UnixStream);

impl Closer {
    pub fn close(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

fn bad(what: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.into())
}

/// A connection and what closes it. Asking and listening are apart, for Podman sends nothing back
/// for its events until there is one.
pub struct Asked {
    stream: UnixStream,
}

/// Sends the question. `patience`: how long one read may wait; none for a stream.
pub fn ask(socket: &Path, path: &str, patience: Option<Duration>) -> io::Result<Asked> {
    send(socket, "GET", path, "", patience)
}

/// Has Podman do something that it reports on as it goes.
pub fn post(socket: &Path, path: &str, patience: Duration) -> io::Result<Asked> {
    send(socket, "POST", path, "", Some(patience))
}

fn send(socket: &Path, how: &str, path: &str, give: &str, patience: Option<Duration>) -> io::Result<Asked> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(patience)?;
    write!(
        stream,
        "{how} {path} HTTP/1.1\r\nHost: podman\r\nAccept: */*\r\nContent-Type: application/json\r\nContent-Length: \
         {}\r\nConnection: close\r\n\r\n{give}",
        give.len()
    )?;
    Ok(Asked { stream })
}

impl Asked {
    pub fn closer(&self) -> io::Result<Closer> {
        Ok(Closer(self.stream.try_clone()?))
    }

    pub fn answer(self) -> io::Result<Answer> {
        let mut from = BufReader::with_capacity(32 * 1024, self.stream);
        let (status, body) = head(&mut from)?;
        let mut answer = Answer { from, body };
        if !is_yes(status) {
            let mut text = String::new();
            let _ = answer.by_ref().take(4096).read_to_string(&mut text);
            return Err(no(status, &text));
        }
        Ok(answer)
    }

    /// For one who listens to many of them at once.
    pub fn piecemeal(self) -> io::Result<Pieces> {
        self.stream.set_nonblocking(true)?;
        Ok(Pieces { from: self.stream, raw: Vec::new(), head: None })
    }
}

/// What comes before the body: how it went, and how the body is sent.
fn head(from: &mut impl BufRead) -> io::Result<(u16, Body)> {
    let mut line = String::new();
    from.read_line(&mut line)?;
    let status: u16 = line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| bad("the socket did not answer like Podman"))?;
    let (mut chunked, mut length) = (false, None);
    loop {
        line.clear();
        if from.read_line(&mut line)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some((name, value)) = l.split_once(':') {
            if name.eq_ignore_ascii_case("transfer-encoding") {
                chunked = value.trim().eq_ignore_ascii_case("chunked");
            } else if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().ok();
            }
        }
    }
    let body = match (chunked, length) {
        // Done, or there was nothing to do: neither has a body.
        _ if matches!(status, 204 | 304) => Body::Sized { left: 0 },
        (true, _) => Body::Chunked { left: 0, first: true, done: false },
        (_, Some(left)) => Body::Sized { left },
        _ => Body::UntilClosed,
    };
    Ok((status, body))
}

fn is_yes(status: u16) -> bool {
    matches!(status, 200..300 | 304)
}

/// Podman's no, in its own words.
fn no(status: u16, text: &str) -> io::Error {
    let said = serde_json::from_str::<serde_json::Value>(text)
        .ok()
        // The message tells the whole of it, and the cause only its kind.
        .and_then(|v| v["message"].as_str().or(v["cause"].as_str()).map(str::to_owned));
    io::Error::other(said.unwrap_or_else(|| format!("Podman said {status}")))
}

fn size_of_chunk(line: &str) -> io::Result<usize> {
    let size = line.trim_end().split(';').next().unwrap_or("");
    usize::from_str_radix(size, 16).map_err(|_| bad("a broken chunk"))
}

/// An answer that is taken as far as it has come, without waiting for the rest.
pub struct Pieces {
    from: UnixStream,
    /// What came and is not yet understood: part of the head, or of a chunk's.
    raw: Vec<u8>,
    head: Option<(u16, Body)>,
}

impl AsRawFd for Pieces {
    fn as_raw_fd(&self) -> RawFd {
        self.from.as_raw_fd()
    }
}

impl Pieces {
    /// Whether Podman said yes. Until then an error of [`more`](Self::more) is its no, or that it cannot be reached.
    pub fn accepted(&self) -> bool {
        self.head.as_ref().is_some_and(|(status, _)| is_yes(*status))
    }

    /// Reads once, and puts what there is of the body into `out`. False: that was all.
    pub fn more(&mut self, out: &mut Vec<u8>) -> io::Result<bool> {
        let mut buf = [0; 16 * 1024];
        let n = match self.from.read(&mut buf) {
            Ok(n) => n,
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => return Ok(true),
            Err(e) => return Err(e),
        };
        self.raw.extend_from_slice(&buf[..n]);
        if self.head.is_none() {
            match self.raw.windows(4).position(|w| w == b"\r\n\r\n") {
                Some(end) => {
                    self.head = Some(head(&mut &self.raw[..end + 4])?);
                    self.raw.drain(..end + 4);
                }
                None if n == 0 || self.raw.len() > MOST => return Err(bad("the socket did not answer like Podman")),
                None => return Ok(true),
            }
        }
        let Some((status, body)) = &mut self.head else { return Ok(true) };
        if !is_yes(*status) {
            // Its words are short, and come at once: they are looked at when they are whole.
            let (mut words, mut left) = (Vec::new(), self.raw.clone());
            let whole = body.clone().cut(&mut left, &mut words)?;
            if whole || n == 0 || self.raw.len() > MOST {
                return Err(no(*status, &String::from_utf8_lossy(&words)));
            }
            return Ok(true);
        }
        if body.cut(&mut self.raw, out)? {
            return Ok(false);
        }
        match (n, body) {
            (0, Body::UntilClosed) => Ok(false),
            (0, _) => Err(io::ErrorKind::UnexpectedEof.into()),
            _ => Ok(true),
        }
    }
}

/// More than any head of Podman's.
const MOST: usize = 64 * 1024;

impl Body {
    /// Moves what belongs to the body from `raw` to `out`. True: that was the last of it.
    fn cut(&mut self, raw: &mut Vec<u8>, out: &mut Vec<u8>) -> io::Result<bool> {
        match self {
            Body::UntilClosed => {
                out.append(raw);
                Ok(false)
            }
            Body::Sized { left } => {
                let n = raw.len().min(*left);
                out.extend(raw.drain(..n));
                *left -= n;
                Ok(*left == 0)
            }
            Body::Chunked { left, first, done } => {
                let mut at = 0;
                while !*done {
                    if *left == 0 {
                        // The line that ends the last chunk, and the one with the size of the next.
                        let from = if *first { at } else { at + 2 };
                        let Some(end) = raw.get(from..).and_then(|r| r.iter().position(|b| *b == b'\n')) else { break };
                        *left = size_of_chunk(&String::from_utf8_lossy(&raw[from..from + end]))?;
                        *first = false;
                        *done = *left == 0;
                        at = from + end + 1;
                    } else {
                        let n = (raw.len() - at).min(*left);
                        if n == 0 {
                            break;
                        }
                        out.extend_from_slice(&raw[at..at + n]);
                        *left -= n;
                        at += n;
                    }
                }
                raw.drain(..at);
                if raw.len() > MOST && !*done { Err(bad("a broken chunk")) } else { Ok(*done) }
            }
        }
    }
}

/// The whole of a short answer.
pub fn get(socket: &Path, path: &str) -> io::Result<Vec<u8>> {
    let mut all = Vec::new();
    ask(socket, path, Some(Duration::from_secs(20)))?.answer()?.read_to_end(&mut all)?;
    Ok(all)
}

/// Has Podman do something, and gives what it answers. `how` is POST or DELETE.
pub fn tell(socket: &Path, how: &str, path: &str, patience: Duration) -> io::Result<Vec<u8>> {
    let mut all = Vec::new();
    send(socket, how, path, "", Some(patience))?.answer()?.read_to_end(&mut all)?;
    Ok(all)
}

/// Gives Podman something to work with, as JSON.
pub fn give(socket: &Path, path: &str, what: &str, patience: Duration) -> io::Result<Vec<u8>> {
    let mut all = Vec::new();
    send(socket, "POST", path, what, Some(patience))?.answer()?.read_to_end(&mut all)?;
    Ok(all)
}

/// A name as part of an address.
pub fn part(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

impl Read for Answer {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        match &mut self.body {
            Body::UntilClosed => self.from.read(buf),
            Body::Sized { left: 0 } => Ok(0),
            Body::Sized { left } => {
                let want = buf.len().min(*left);
                let n = self.from.read(&mut buf[..want])?;
                if n == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                *left -= n;
                Ok(n)
            }
            Body::Chunked { done: true, .. } => Ok(0),
            Body::Chunked { left, first, done } => {
                if *left == 0 {
                    let mut line = String::new();
                    if !*first {
                        self.from.read_line(&mut line)?;
                        line.clear();
                    }
                    *first = false;
                    if self.from.read_line(&mut line)? == 0 {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    *left = size_of_chunk(&line)?;
                    if *left == 0 {
                        *done = true;
                        return Ok(0);
                    }
                }
                let want = buf.len().min(*left);
                let n = self.from.read(&mut buf[..want])?;
                if n == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                *left -= n;
                Ok(n)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is read when the other end says `said`: the same, whether one waits for it or takes it in pieces.
    fn hear(said: &'static [u8]) -> io::Result<Vec<u8>> {
        let (waited, taken) = (wait(said), take(said));
        match (&waited, &taken) {
            (Ok(a), Ok(b)) => assert_eq!(a, b),
            (Err(a), Err(b)) if a.kind() == io::ErrorKind::Other => assert_eq!(a.to_string(), b.to_string()),
            (Err(_), Err(_)) => {}
            _ => panic!("{waited:?}, but in pieces {taken:?}"),
        }
        waited
    }

    fn take(said: &'static [u8]) -> io::Result<Vec<u8>> {
        let (ours, mut theirs) = UnixStream::pair()?;
        let (mut pieces, mut all) = (Asked { stream: ours }.piecemeal()?, Vec::new());
        assert!(pieces.more(&mut all)?, "nothing has come, and nothing is over");
        for part in said.chunks(3) {
            theirs.write_all(part)?;
            if !pieces.more(&mut all)? {
                return Ok(all);
            }
        }
        drop(theirs);
        assert!(!pieces.more(&mut all)?);
        Ok(all)
    }

    fn wait(said: &'static [u8]) -> io::Result<Vec<u8>> {
        let (ours, mut theirs) = UnixStream::pair()?;
        std::thread::spawn(move || {
            // In crumbs, as a slow line brings it.
            for part in said.chunks(3) {
                let _ = theirs.write_all(part);
            }
        });
        let mut all = Vec::new();
        Asked { stream: ours }.answer()?.read_to_end(&mut all)?;
        Ok(all)
    }

    #[test]
    fn reads_every_kind_of_body() {
        let chunked =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\nb;x=1\r\n containers\r\n0\r\n\r\n";
        assert_eq!(hear(chunked).unwrap(), b"hello containers");
        assert_eq!(hear(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n[]more").unwrap(), b"[]");
        assert_eq!(hear(b"HTTP/1.1 200 OK\r\n\r\nto the end").unwrap(), b"to the end");
    }

    #[test]
    fn a_broken_answer_is_an_error_and_not_a_short_list() {
        assert!(hear(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nhalf").is_err());
        assert!(hear(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhalf").is_err());
        assert!(hear(b"SSH-2.0-OpenSSH\r\n").is_err());
        assert!(hear(b"").is_err());
    }

    #[test]
    fn podmans_own_words_are_kept_when_it_refuses() {
        let e =
            hear(b"HTTP/1.1 404 Not Found\r\nContent-Length: 40\r\n\r\n{\"cause\":\"no such container\",\"r\":404   }")
                .unwrap_err();
        assert_eq!(e.to_string(), "no such container");
    }

    #[test]
    fn what_is_done_already_is_no_error() {
        assert_eq!(hear(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap(), b"");
        assert_eq!(hear(b"HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n").unwrap(), b"");
    }

    #[test]
    fn a_name_cannot_leave_its_place_in_the_address() {
        assert_eq!(part("a/../b?x=1 é"), "a%2F..%2Fb%3Fx%3D1%20%C3%A9");
    }
}
