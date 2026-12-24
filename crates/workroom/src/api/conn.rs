//! One connection to the page: plain TCP, or TLS over it when Workroom serves HTTPS (`crate::https`). Both are read
//! and written the same way; the times a request is given are set on the TCP connection under it either way.

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

/// The first byte of a TLS handshake (a record of type "handshake"). No HTTP request starts with it.
const TLS_HANDSHAKE: u8 = 0x16;

pub(super) struct Conn {
    tcp: TcpStream,
    tls: Option<Box<rustls::ServerConnection>>,
}

impl Conn {
    pub(super) fn plain(tcp: TcpStream) -> Conn {
        Conn { tcp, tls: None }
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
        match tcp.peek(&mut first) {
            Ok(1) if first[0] == TLS_HANDSHAKE => {
                match rustls::ServerConnection::new(config.clone()) {
                    Ok(tls) => Conn {
                        tcp,
                        tls: Some(Box::new(tls)),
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

    pub(super) fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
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

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match &mut self.tls {
            Some(tls) => rustls::Stream::new(tls.as_mut(), &mut self.tcp).read(buf),
            None => self.tcp.read(buf),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match &mut self.tls {
            Some(tls) => rustls::Stream::new(tls.as_mut(), &mut self.tcp).write(buf),
            None => self.tcp.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.tls {
            Some(tls) => rustls::Stream::new(tls.as_mut(), &mut self.tcp).flush(),
            None => self.tcp.flush(),
        }
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.end_tls();
    }
}
