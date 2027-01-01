//! One connection to the page: plain TCP, or TLS over it when Workroom serves HTTPS (`crate::https`). Both are read
//! and written the same way; the times a request is given are set on the TCP connection under it either way.

use std::cell::Cell;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The first byte of a TLS handshake (a record of type "handshake"). No HTTP request starts with it.
const TLS_HANDSHAKE: u8 = 0x16;

pub(super) struct Conn {
    tcp: TcpStream,
    tls: Option<Box<rustls::ServerConnection>>,
    /// How long one read may take, whole.
    wait: Cell<Option<Duration>>,
    /// A read over TLS took too long. A handshake that is not through by then is given up.
    late: bool,
}

/// The TCP connection under TLS while one read or write goes on. That may read it many times (each record comes in
/// pieces, and the handshake is many), and all of them together take no longer than the one read may.
struct Until<'a> {
    tcp: &'a mut TcpStream,
    end: Option<Instant>,
    late: &'a mut bool,
}

impl Read for Until<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(end) = self.end {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                *self.late = true;
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.tcp.set_read_timeout(Some(left))?;
        }
        let got = self.tcp.read(buf);
        *self.late |= matches!(&got, Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut));
        got
    }
}

impl Write for Until<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tcp.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

/// Do `read` on `tcp`, and again when it was interrupted: Linux ends a read that has a time limit so when the program
/// was stopped for a moment and went on. All of them together take no longer than `wait`, the limit `tcp` has now.
/// Afterwards `tcp` may have a shorter one: whoever reads a request sets it before each read.
pub(super) fn uninterrupted<T>(
    tcp: &TcpStream,
    wait: Option<Duration>,
    mut read: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let end = wait.map(|t| Instant::now() + t);
    let mut got = read();
    while matches!(&got, Err(e) if e.kind() == io::ErrorKind::Interrupted) {
        if let Some(end) = end {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            tcp.set_read_timeout(Some(left))?;
        }
        got = read();
    }
    got
}

impl Conn {
    pub(super) fn plain(tcp: TcpStream) -> Conn {
        Conn {
            tcp,
            tls: None,
            wait: Cell::new(None),
            late: false,
        }
    }

    /// The connection as the browser speaks on it: TLS when its first byte starts a handshake and HTTPS is served,
    /// else plain. The first byte is waited for at most `wait`; it is looked at, not taken.
    pub(super) fn open(
        tcp: TcpStream,
        https: Option<&Arc<rustls::ServerConfig>>,
        wait: Duration,
    ) -> Conn {
        let Some(config) = https else {
            return Conn::plain(tcp);
        };
        let _ = tcp.set_read_timeout(Some(wait));
        let mut first = [0u8; 1];
        match uninterrupted(&tcp, Some(wait), || tcp.peek(&mut first)) {
            Ok(1) if first[0] == TLS_HANDSHAKE => {
                match rustls::ServerConnection::new(config.clone()) {
                    Ok(tls) => Conn {
                        tcp,
                        tls: Some(Box::new(tls)),
                        wait: Cell::new(Some(wait)),
                        late: false,
                    },
                    Err(_) => Conn::plain(tcp),
                }
            }
            _ => Conn::plain(tcp),
        }
    }

    /// Did the browser come over TLS?
    pub(super) fn secure(&self) -> bool {
        self.tls.is_some()
    }

    /// How long a read may take from here on, whole, also over TLS.
    pub(super) fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        self.wait.set(t);
        self.tcp.set_read_timeout(t)
    }

    pub(super) fn set_write_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        self.tcp.set_write_timeout(t)
    }

    pub(super) fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.tcp.peer_addr()
    }

    /// Has the other end closed the connection while its request is being carried out? A browser does when the page no
    /// longer wants the answer. Over TLS it says so in a record of its own first, and says nothing else there while it
    /// waits, so anything that came counts. It is looked at, not taken.
    pub(super) fn gone(&self) -> bool {
        use io::ErrorKind::{Interrupted, TimedOut, WouldBlock};
        let was = self.tcp.read_timeout().ok().flatten();
        let _ = self.tcp.set_read_timeout(Some(Duration::from_millis(1)));
        let seen = self.tcp.peek(&mut [0u8; 1]);
        let _ = self.tcp.set_read_timeout(was);
        match seen {
            Ok(n) => n == 0 || self.secure(),
            Err(e) => !matches!(e.kind(), WouldBlock | TimedOut | Interrupted),
        }
    }

    /// Say that nothing more is written: the other end reads to the end of the answer, and can still be read from.
    pub(super) fn end_writing(&mut self) {
        self.end_tls();
        let _ = self.tcp.shutdown(Shutdown::Write);
    }

    /// End TLS with its closing alert, so the browser knows the answer is whole. Said once, however often it is asked.
    fn end_tls(&mut self) {
        if let Some(tls) = &mut self.tls {
            tls.send_close_notify();
            while tls.wants_write() {
                if tls.write_tls(&mut self.tcp).is_err() {
                    break;
                }
            }
        }
    }
}

impl Conn {
    /// Read or write over TLS, where this is TLS.
    fn over_tls<T>(
        &mut self,
        act: impl FnOnce(&mut rustls::Stream<rustls::ServerConnection, Until>) -> io::Result<T>,
    ) -> Option<io::Result<T>> {
        let tls = self.tls.as_mut()?;
        if self.late && tls.is_handshaking() {
            return Some(Err(io::ErrorKind::TimedOut.into()));
        }
        let mut tcp = Until {
            end: self.wait.get().map(|t| Instant::now() + t),
            tcp: &mut self.tcp,
            late: &mut self.late,
        };
        Some(act(&mut rustls::Stream::new(tls.as_mut(), &mut tcp)))
    }
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.over_tls(|s| s.read(buf)) {
            Some(got) => got,
            None => uninterrupted(&self.tcp, self.wait.get(), || (&self.tcp).read(buf)),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.over_tls(|s| s.write(buf)) {
            Some(wrote) => wrote,
            None => self.tcp.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.over_tls(|s| s.flush()) {
            Some(done) => done,
            None => self.tcp.flush(),
        }
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.end_tls();
    }
}
