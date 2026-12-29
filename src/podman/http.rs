//! Just enough HTTP/1.1 for Podman's socket.
//!
//! [`get`] and [`ask`] read. Whatever changes something on a computer goes through [`tell`], [`give`] or
//! [`post`], and only `act.rs`, `stores.rs`, `pull.rs` and `run_image.rs` call them.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::Duration,
};

/// An answer whose body is read as it comes. Podman's streams end only when they are closed.
pub struct Answer {
    from: BufReader<UnixStream>,
    body: Body,
}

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
        let mut answer = Answer { from, body };
        if !matches!(status, 200..300 | 304) {
            let mut text = String::new();
            let _ = answer.by_ref().take(4096).read_to_string(&mut text);
            let said = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                // The message tells the whole of it, and the cause only its kind.
                .and_then(|v| v["message"].as_str().or(v["cause"].as_str()).map(str::to_owned));
            return Err(io::Error::other(said.unwrap_or_else(|| format!("Podman said {status}"))));
        }
        Ok(answer)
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
                    let size = line.trim_end().split(';').next().unwrap_or("");
                    *left = usize::from_str_radix(size, 16).map_err(|_| bad("a broken chunk"))?;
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

    /// What is read when the other end says `said`.
    fn hear(said: &'static [u8]) -> io::Result<Vec<u8>> {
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
