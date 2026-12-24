//! One request to the web that Workroom makes itself, outside every sandbox, for an agent's `web_search` and
//! `read_web_page` (`workroom/src/engine/web.rs`), and for the tools of a service the person added
//! (`workroom/src/engine/services.rs`). An agent chose the address, and this program can reach what the agent
//! cannot: this machine's own services and the network it is on. So what is reached is held here, by the check the
//! session's proxy has for a listed name ([`is_inner`], [`is_this_machine`]) and more ([`is_public`]):
//!
//! - Only `http` on port 80 and `https` on port 443, with no name or password in the address ([`WebAddress`]).
//! - A name is looked up once. When any address it has is not public, nothing is reached. The connection is made to
//!   the very addresses that were looked at: the name is not looked up again, so an answer that changes between the
//!   look and the connection (DNS rebinding) changes nothing.
//! - A redirect is followed only within the site that was asked for, which is what the person allowed: the same host,
//!   with or without `www.`, and never from https to http ([`WebAddress::same_site`]). One that leads elsewhere is
//!   not followed, and not looked up: the answer names it ([`WebAnswer::leads_to`]).
//! - Each redirect that is followed is a new address and meets all of it again; at most [`MAX_REDIRECTS`] are.
//! - An answer is given [`WebAsk::time`] in all, redirects included, and at most [`MAX_ANSWER`] bytes of it are read.
//! - A request says nothing of the person or the machine: no cookie, no address it came from, no key.
//! - TLS is checked as for a place with a key ([`tls_config`]).
//!
//! The addresses that need not be public are those the person typed in the settings: their own SearXNG server
//! ([`Reach::Own`]), and a service whose tools agents use ([`Reach::Listed`]). No redirect of one is followed, so it
//! cannot send Workroom to another inner place.

use super::*;
use crate::keyed::chunk_size;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Instant;

/// How long reading a page may take in all: the look-up, each redirect, and reading the answer.
pub const WEB_TIME: Duration = Duration::from_secs(25);
/// How many redirects are followed.
pub const MAX_REDIRECTS: usize = 5;
/// The most of an answer's body that is read.
pub const MAX_ANSWER: usize = 3 << 20;
/// The longest head of an answer, and the longest address.
const MAX_ANSWER_HEAD: usize = 64 << 10;
const MAX_ADDRESS: usize = 2000;
/// How long one address of a name is given to take a connection, so that a dead one leaves time for the next.
const CONNECT_TIME: Duration = Duration::from_secs(8);

/// An `http` or `https` address, read into its parts. What is read here is what is connected to and asked for:
/// nothing reads the text a second time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebAddress {
    https: bool,
    /// The host in lower case; an IPv6 address without its brackets.
    host: String,
    port: u16,
    /// The path and query, starting with `/`, in visible ASCII.
    target: String,
}

impl std::fmt::Display for WebAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scheme = if self.https { "https" } else { "http" };
        write!(f, "{scheme}://{}{}", self.authority(), self.target)
    }
}

impl WebAddress {
    /// Read an address, or say why it is refused.
    pub fn parse(text: &str) -> Result<WebAddress, String> {
        let text = text.trim();
        if text.len() > MAX_ADDRESS {
            return Err(format!("an address is at most {MAX_ADDRESS} characters"));
        }
        if text.chars().any(char::is_control) {
            return Err("an address is one line".into());
        }
        let (scheme, rest) = text
            .split_once("://")
            .ok_or("give a whole address, such as https://example.com/page")?;
        let https = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return Err("only http and https addresses are read".into()),
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, rest) = rest.split_at(end);
        if authority.contains('@') {
            return Err("an address with a name or password in it is refused".into());
        }
        let (host, port) = match authority.strip_prefix('[') {
            Some(inner) => {
                let (ip, port) = inner
                    .split_once(']')
                    .ok_or("the address has no host that can be read")?;
                let ip: Ipv6Addr = ip.parse().map_err(|_| "that is not an IPv6 address")?;
                (ip.to_string(), port.strip_prefix(':').or(Some(port)))
            }
            None => match authority.split_once(':') {
                Some((host, port)) => (host.to_ascii_lowercase(), Some(port)),
                None => (authority.to_ascii_lowercase(), None),
            },
        };
        let host = host.strip_suffix('.').unwrap_or(&host).to_string();
        let v6 = authority.starts_with('[');
        let named = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
        if !v6 && (host.is_empty() || host.len() > 253 || !host.chars().all(named)) {
            return Err(
                "the host is not a plain name (write one in another script in its xn-- form)"
                    .into(),
            );
        }
        let port = match port {
            None | Some("") => usual_port(https),
            Some(p) if p.bytes().all(|b| b.is_ascii_digit()) => p
                .parse::<u16>()
                .ok()
                .filter(|p| *p != 0)
                .ok_or("the port is a number from 1 to 65535")?,
            Some(_) => return Err("the port is a number from 1 to 65535".into()),
        };
        let target = rest.split('#').next().unwrap_or_default();
        let slash = if target.starts_with('/') { "" } else { "/" };
        Ok(WebAddress {
            https,
            host,
            port,
            target: format!("{slash}{}", visible(target)),
        })
    }

    /// The host, with the port when it is not the scheme's own: what `Host` says.
    pub fn authority(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == usual_port(self.https) {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }

    pub fn is_https(&self) -> bool {
        self.https
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Is `to` on the same site: this host, with or without `www.` in front?
    pub fn same_site(&self, to: &WebAddress) -> bool {
        let with_www = |a: &str, b: &str| a.strip_prefix("www.") == Some(b);
        self.host == to.host || with_www(&self.host, &to.host) || with_www(&to.host, &self.host)
    }

    /// Has it a query (`?...`)?
    pub fn has_query(&self) -> bool {
        self.target.contains('?')
    }

    /// The address with `more` put after its path, which ends without a `/`.
    pub fn under(&self, more: &str) -> WebAddress {
        WebAddress {
            target: format!("{}{}", self.target.trim_end_matches('/'), visible(more)),
            ..self.clone()
        }
    }

    /// The address a link or a redirect on this one's page leads to.
    pub fn join(&self, link: &str) -> Result<WebAddress, String> {
        let link = link.trim();
        let scheme = link.find([':', '/', '?', '#']).filter(|i| {
            link[*i..].starts_with(':') && link.starts_with(|c: char| c.is_ascii_alphabetic())
        });
        if scheme.is_some() {
            return WebAddress::parse(link);
        }
        if link.starts_with("//") {
            let scheme = if self.https { "https:" } else { "http:" };
            return WebAddress::parse(&format!("{scheme}{link}"));
        }
        let link = link.split('#').next().unwrap_or_default();
        let path = self.target.split('?').next().unwrap_or("/");
        let target = if link.is_empty() {
            self.target.clone()
        } else if link.starts_with('/') {
            link.to_string()
        } else if link.starts_with('?') {
            format!("{path}{link}")
        } else {
            let folder = &path[..=path.rfind('/').unwrap_or(0)];
            format!("{folder}{link}")
        };
        if target.len() > MAX_ADDRESS || target.chars().any(char::is_control) {
            return Err("the address it leads to is too long, or not one line".into());
        }
        Ok(WebAddress {
            target: visible(&no_dots(&target)),
            ..self.clone()
        })
    }

    /// Why an address that is not the person's own is refused by what it says alone, before any name is looked up:
    /// its port, or a host that is an address and not a public one.
    pub fn refused(&self) -> Result<(), String> {
        if self.port != usual_port(self.https) {
            return Err(format!(
                "refused: {} names port {}; only http on port 80 and https on port 443 are read",
                self.authority(),
                self.port
            ));
        }
        let local = self.host == "localhost" || self.host.ends_with(".localhost");
        if local || self.host.parse().is_ok_and(|ip| !is_public(ip)) {
            return Err(not_public(&self.host));
        }
        Ok(())
    }
}

fn usual_port(https: bool) -> u16 {
    if https {
        443
    } else {
        80
    }
}

fn not_public(host: &str) -> String {
    format!(
        "refused: {host} is not a public address of the internet. This machine, the network it is on and reserved \
         addresses are never read"
    )
}

/// `text` as it goes in a request line: every byte that is not visible ASCII, and `"`, `<` and `>`, as `%XX`.
fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_graphic() && !matches!(b, b'"' | b'<' | b'>') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A path and query with the `.` and `..` parts of the path worked out.
fn no_dots(target: &str) -> String {
    let (path, query) = match target.find('?') {
        Some(at) => target.split_at(at),
        None => (target, ""),
    };
    let mut out: Vec<&str> = Vec::new();
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        match *part {
            "." | ".." => {
                if *part == ".." {
                    out.pop();
                }
                if last {
                    out.push("");
                }
            }
            part => out.push(part),
        }
    }
    format!("/{}{query}", out.join("/"))
}

/// Is this an address of the public internet, by the address alone? Beyond [`is_inner`]: not a private one (a home or
/// company network), not a carrier's shared one, not a reserved, test or documentation one. An IPv6 address must be
/// in the one block given out for the internet (2000::/3), which leaves out every local kind there is or will be;
/// one that carries an IPv4 address (NAT64, 6to4) is as public as that address, and Teredo is refused.
pub fn is_public(ip: IpAddr) -> bool {
    if is_inner(ip) {
        return false;
    }
    match ip.to_canonical() {
        IpAddr::V4(a) => {
            let [x, y, z, _] = a.octets();
            !(a.is_private()
                || a.is_documentation()
                // Shared by a carrier's customers (100.64.0.0/10), which some private networks (Tailscale) use too.
                || (x == 100 && (64..128).contains(&y))
                // Protocol assignments, the old 6to4 relay, benchmarks, and what is kept for later.
                || (x == 192 && y == 0 && z == 0)
                || (x == 192 && y == 88 && z == 99)
                || (x == 198 && (y == 18 || y == 19))
                || x >= 240)
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            let carried = |hi: u16, lo: u16| {
                is_public(IpAddr::V4(Ipv4Addr::from(
                    (u32::from(hi) << 16) | u32::from(lo),
                )))
            };
            if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                return carried(s[6], s[7]);
            }
            if s[0] == 0x2002 {
                return carried(s[1], s[2]);
            }
            (s[0] & 0xe000) == 0x2000
                // Protocol assignments (2001::/23, Teredo among them) and documentation (2001:db8::/32, 3fff::/20).
                && !(s[0] == 0x2001 && (s[1] < 0x200 || s[1] == 0xdb8))
                && !(s[0] == 0x3fff && s[1] < 0x1000)
        }
    }
}

/// Do two IPv6 addresses lie in one block of the size a home is given (/56)? The machines of a home network often
/// have addresses of the public internet on IPv6, and only the router's filter keeps the outside from them: this
/// machine is behind it.
fn one_home(a: Ipv6Addr, b: Ipv6Addr) -> bool {
    a.octets()[..7] == b.octets()[..7]
}

/// The address this machine would reach `to` from. Nothing is sent: a UDP socket that is given its far side only
/// picks a way there.
fn reached_from(to: SocketAddr) -> Option<IpAddr> {
    let any: IpAddr = if to.is_ipv4() {
        Ipv4Addr::UNSPECIFIED.into()
    } else {
        Ipv6Addr::UNSPECIFIED.into()
    };
    let socket = std::net::UdpSocket::bind((any, 0)).ok()?;
    socket.connect(to).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// May the web be read at `at`? Public by the address ([`is_public`]), not one of this machine's own (`mine`), and
/// not on this machine's own network by the address it is reached from (`from`).
pub(super) fn may_reach(at: IpAddr, mine: bool, from: Option<IpAddr>) -> bool {
    let near = match (at, from) {
        (IpAddr::V6(to), Some(IpAddr::V6(from))) => one_home(to, from),
        _ => false,
    };
    is_public(at) && !mine && !near
}

/// Which addresses a request may go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The public internet, at the usual ports: an agent chose the address.
    Public,
    /// Wherever it leads, at any port: the person typed it as a server of their own.
    Own,
    /// As a place on a sandbox's network list: the person typed it, so it may be on their network and at any port,
    /// but a name that leads to this machine or a link-local address is refused; the address itself has to be typed.
    Listed,
}

/// A request, as [`Web::ask`] makes it.
pub struct WebAsk<'a> {
    pub address: &'a WebAddress,
    /// A body to POST, of JSON unless a header of `headers` says another `Content-Type`; none is a GET.
    pub post: Option<&'a [u8]>,
    /// Headers besides the few every request has: `Accept`, a protocol's own.
    pub headers: &'a [(&'a str, &'a str)],
    pub reach: Reach,
    /// How many redirects are followed, within the site of `address`. With none, a redirect is an answer like another.
    pub redirects: usize,
    /// How long it may take in all: the look-up, each redirect, and reading the answer.
    pub time: Duration,
    /// Told what was read of the body, first when that is nothing yet: true when no more is needed (a stream that is
    /// left open after its answer, or an answer whose status is all there is to know).
    pub enough: &'a dyn Fn(&[u8]) -> bool,
    /// Asked about once a second while there is nothing to read: false when nobody wants the answer any more. The
    /// connection is then closed, which tells the far side so.
    pub wanted: &'a dyn Fn() -> bool,
}

/// An answer, read whole or up to [`MAX_ANSWER`].
#[derive(Debug, Clone)]
pub struct WebAnswer {
    /// Where the answer came from, after the redirects.
    pub address: WebAddress,
    pub status: u16,
    /// The headers, names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// There was more than was read.
    pub cut: bool,
    /// It is a redirect to another site, which was not followed: where it leads.
    pub leads_to: Option<WebAddress>,
}

impl WebAnswer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

#[cfg(any(test, debug_assertions))]
type LookUp = Arc<dyn Fn(&str) -> Option<Vec<IpAddr>> + Send + Sync>;

/// Test servers in place of the internet, for the tests alone: what a name's addresses are, and where a connection
/// to one of them goes instead. The checks run on the address the name is said to have, as in real use. A release
/// build has none of this.
#[cfg(any(test, debug_assertions))]
#[derive(Clone)]
pub struct StandIns {
    /// The addresses of a name; none for one that is looked up as usual.
    pub look_up: LookUp,
    pub dial: Arc<dyn Fn(IpAddr) -> Option<SocketAddr> + Send + Sync>,
}

#[cfg(any(test, debug_assertions))]
impl StandIns {
    /// `NAME=ADDRESS=WHERE,...`: NAME has ADDRESS, and a connection to ADDRESS goes to WHERE (`127.0.0.1:PORT`).
    pub fn parse(text: &str) -> Option<StandIns> {
        let mut all: Vec<(String, IpAddr, SocketAddr)> = Vec::new();
        for item in text.split(',').filter(|s| !s.is_empty()) {
            let mut parts = item.split('=');
            all.push((
                parts.next()?.to_string(),
                parts.next()?.parse().ok()?,
                parts.next()?.parse().ok()?,
            ));
        }
        let (names, dials) = (all.clone(), all);
        Some(StandIns {
            look_up: Arc::new(move |host| {
                let found: Vec<IpAddr> = names
                    .iter()
                    .filter(|(name, ..)| name == host)
                    .map(|(_, ip, _)| *ip)
                    .collect();
                (!found.is_empty()).then_some(found)
            }),
            dial: Arc::new(move |ip| dials.iter().find(|(_, a, _)| *a == ip).map(|x| x.2)),
        })
    }
}

/// What makes the requests: how TLS is checked.
pub struct Web {
    tls: Result<Arc<rustls::ClientConfig>, String>,
    #[cfg(any(test, debug_assertions))]
    stand_ins: Option<StandIns>,
}

/// How often a connection that waits looks whether its answer is still wanted.
const LOOK: Duration = Duration::from_secs(1);

/// A connection whose every read and write ends at `until`, or when its answer is no longer `wanted`.
struct Timed<'a> {
    tcp: TcpStream,
    until: Instant,
    wanted: &'a dyn Fn() -> bool,
}

impl Timed<'_> {
    fn left(&self) -> std::io::Result<Duration> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        Ok(left)
    }
}

impl Read for Timed<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            self.tcp.set_read_timeout(Some(self.left()?.min(LOOK)))?;
            match self.tcp.read(buf) {
                // Nothing came for a while: on, while there is time left and somebody waits.
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    if !(self.wanted)() {
                        return Err(std::io::Error::other("nobody waits for it any more"));
                    }
                }
                read => return read,
            }
        }
    }
}

impl Write for Timed<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.tcp.set_write_timeout(Some(self.left()?))?;
        self.tcp.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.tcp.flush()
    }
}

/// A connection up to the request: plain, or TLS.
trait Conn: Read + Write {}
impl<T: Read + Write> Conn for T {}

impl Web {
    /// `tls` is how TLS is spoken ([`crate::tls_config`]), or why it cannot be: then https is refused with those
    /// words, and plain http, which needs no certificate authorities, still works.
    pub fn new(tls: Result<Arc<rustls::ClientConfig>, String>) -> Web {
        Web {
            tls,
            #[cfg(any(test, debug_assertions))]
            stand_ins: None,
        }
    }

    /// With test servers in place of some names ([`StandIns`]).
    #[cfg(any(test, debug_assertions))]
    pub fn with_stand_ins(mut self, stand_ins: Option<StandIns>) -> Web {
        self.stand_ins = stand_ins;
        self
    }

    /// Make a request and follow its redirects within its site, each address held to the rules at the top. Err says why in words for
    /// the agent and the person; one that begins with "refused" was not sent.
    pub fn ask(&self, ask: &WebAsk) -> Result<WebAnswer, String> {
        if ask.reach != Reach::Public && ask.redirects > 0 {
            return Err("no redirect of an address the person typed is followed".into());
        }
        let until = Instant::now() + ask.time;
        let mut at = ask.address.clone();
        let mut followed = 0;
        loop {
            let answer = self.once(&at, ask, until)?;
            let to = answer
                .header("location")
                .filter(|_| ask.redirects > 0 && matches!(answer.status, 301..=303 | 307 | 308));
            let Some(to) = to else {
                return Ok(answer);
            };
            let to = at.join(to).map_err(|why| {
                format!("refused: {at} sends on to an address that is not read: {why}")
            })?;
            to.refused()?;
            if !ask.address.same_site(&to) || (at.https && !to.https) {
                return Ok(WebAnswer {
                    body: Vec::new(),
                    leads_to: Some(to),
                    ..answer
                });
            }
            if followed == ask.redirects {
                return Err(format!(
                    "{} was sent on more than {} times, so it was given up",
                    ask.address, ask.redirects
                ));
            }
            followed += 1;
            at = to;
        }
    }

    /// The addresses of a name, looked up once, within the time left. A look-up cannot be stopped, so it runs on a
    /// thread of its own that nobody waits for once the time is over.
    fn look_up(&self, at: &WebAddress, until: Instant) -> Result<Vec<SocketAddr>, String> {
        #[cfg(any(test, debug_assertions))]
        if let Some(found) = self.stand_ins.as_ref().and_then(|s| (s.look_up)(&at.host)) {
            return Ok(found
                .into_iter()
                .map(|ip| SocketAddr::new(ip, at.port))
                .collect());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let place = (at.host.clone(), at.port);
        std::thread::spawn(move || {
            let found = place.to_socket_addrs().map(|a| a.collect::<Vec<_>>());
            let _ = tx.send(found);
        });
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Ok(found)) if !found.is_empty() => Ok(found),
            _ => Err(format!(
                "{} could not be found (no address for it)",
                at.host
            )),
        }
    }

    /// A connection to `at`: its name looked up once, every address it has looked at, and one of those very
    /// addresses connected to.
    fn connect(&self, at: &WebAddress, ask: &WebAsk, until: Instant) -> Result<TcpStream, String> {
        if ask.reach == Reach::Public {
            at.refused()?;
        }
        let mut found = self.look_up(at, until)?;
        let held = |a: &SocketAddr| !may_reach(a.ip(), is_this_machine(a.ip()), reached_from(*a));
        match ask.reach {
            Reach::Public if found.iter().any(held) => return Err(not_public(&at.host)),
            Reach::Listed => found = usable(&at.host, at.port, &found)?,
            Reach::Public | Reach::Own => {}
        }
        let many = found.len();
        for (i, a) in found.into_iter().enumerate() {
            #[cfg(any(test, debug_assertions))]
            let a = self
                .stand_ins
                .as_ref()
                .and_then(|s| (s.dial)(a.ip()))
                .unwrap_or(a);
            let wait = until
                .saturating_duration_since(Instant::now())
                .min(CONNECT_TIME)
                // Of a short time, a dead address takes a third at most when there is another to try.
                .min(if i + 1 < many { ask.time / 3 } else { ask.time });
            if wait.is_zero() {
                break;
            }
            if let Ok(tcp) = TcpStream::connect_timeout(&a, wait) {
                return Ok(tcp);
            }
        }
        Err(format!("{} could not be reached", at.authority()))
    }

    /// One request and its answer, no redirect followed.
    fn once(&self, at: &WebAddress, ask: &WebAsk, until: Instant) -> Result<WebAnswer, String> {
        let place = at.authority();
        let failed = |e: std::io::Error| match e.kind() {
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
                format!("{place} took too long to answer")
            }
            _ => format!("{place} gave no answer that can be read: {e}"),
        };
        let tcp = self.connect(at, ask, until)?;
        let timed = Timed {
            tcp,
            until,
            wanted: ask.wanted,
        };
        let mut conn: Box<dyn Conn + '_> = if at.https {
            let name = rustls::pki_types::ServerName::try_from(at.host.clone())
                .map_err(|e| format!("no TLS connection to {place}: {e}"))?;
            let tls = rustls::ClientConnection::new(self.tls.clone()?, name)
                .map_err(|e| format!("no TLS connection to {place}: {e}"))?;
            Box::new(rustls::StreamOwned::new(tls, timed))
        } else {
            Box::new(timed)
        };
        let mut head = format!(
            "{} {} HTTP/1.1\r\nHost: {place}\r\nUser-Agent: Mozilla/5.0 (compatible; Workroom)\r\n\
             Accept-Encoding: identity\r\nConnection: close\r\n",
            if ask.post.is_some() { "POST" } else { "GET" },
            at.target
        );
        for (name, value) in ask.headers {
            if value.chars().any(char::is_control) {
                return Err(format!("{name}: not a header's value"));
            }
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        if let Some(body) = ask.post {
            let said = |(name, _): &(&str, &str)| name.eq_ignore_ascii_case("content-type");
            if !ask.headers.iter().any(said) {
                head.push_str("Content-Type: application/json\r\n");
            }
            head.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        head.push_str("\r\n");
        let mut bytes = head.into_bytes();
        bytes.extend_from_slice(ask.post.unwrap_or_default());
        conn.write_all(&bytes)
            .and_then(|()| conn.flush())
            .map_err(failed)?;
        let mut from = BufReader::new(conn);
        let (status, headers) = answer_head(&mut from).map_err(failed)?;
        let mut answer = WebAnswer {
            address: at.clone(),
            status,
            headers,
            body: Vec::new(),
            cut: false,
            leads_to: None,
        };
        if (ask.enough)(&[]) {
            return Ok(answer);
        }
        match read_answer(&mut from, &mut answer, ask.enough) {
            // A refusal is an answer by its status, though the rest of its words never came.
            Err(_) if status >= 400 => answer.cut = true,
            read => read.map_err(failed)?,
        }
        Ok(answer)
    }
}

fn unreadable(why: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, why.to_string())
}

/// The status and headers of an answer; an interim one (100, 103) is passed over.
fn answer_head(from: &mut impl BufRead) -> std::io::Result<(u16, Vec<(String, String)>)> {
    let mut left = MAX_ANSWER_HEAD;
    let mut line = |from: &mut dyn BufRead| -> std::io::Result<String> {
        let mut line = Vec::new();
        let n = from.take(left as u64).read_until(b'\n', &mut line)?;
        left -= n;
        if !line.ends_with(b"\n") {
            return Err(unreadable("its head ended early or is too long"));
        }
        Ok(String::from_utf8_lossy(&line).trim_end().to_string())
    };
    loop {
        let first = line(from)?;
        let status = first
            .strip_prefix("HTTP/1.")
            .and_then(|l| l.split(' ').nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| unreadable("it is not HTTP"))?;
        let mut headers = Vec::new();
        loop {
            let one = line(from)?;
            if one.is_empty() {
                break;
            }
            if let Some((name, value)) = one.split_once(':') {
                headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
            }
        }
        if !(100..200).contains(&status) {
            return Ok((status, headers));
        }
    }
}

/// Read the body into `answer`, by its chunks, its length or to the end, until `enough` says so or [`MAX_ANSWER`].
fn read_answer(
    from: &mut impl BufRead,
    answer: &mut WebAnswer,
    enough: &dyn Fn(&[u8]) -> bool,
) -> std::io::Result<()> {
    if matches!(answer.status, 204 | 304) {
        return Ok(());
    }
    let chunked = answer
        .header("transfer-encoding")
        .is_some_and(|t| t.to_ascii_lowercase().contains("chunked"));
    if !chunked {
        let length = answer
            .header("content-length")
            .and_then(|n| n.parse::<u64>().ok());
        read_some(from, answer, length, enough)?;
        return Ok(());
    }
    loop {
        let mut line = Vec::new();
        from.take(MAX_CHUNK_LINE as u64)
            .read_until(b'\n', &mut line)?;
        let size = chunk_size(line.trim_ascii())?;
        if size == 0 || !read_some(from, answer, Some(size), enough)? {
            return Ok(());
        }
        // The line that ends a chunk.
        from.take(2).read_until(b'\n', &mut line)?;
    }
}

/// Read `length` bytes of the body, or to the end when it is not said. False when no more is to be read.
fn read_some(
    from: &mut impl Read,
    answer: &mut WebAnswer,
    length: Option<u64>,
    enough: &dyn Fn(&[u8]) -> bool,
) -> std::io::Result<bool> {
    let mut left = length.unwrap_or(u64::MAX);
    let mut buf = [0u8; 16384];
    while left > 0 {
        let room = MAX_ANSWER - answer.body.len();
        if room == 0 {
            answer.cut = true;
            return Ok(false);
        }
        let want = room
            .min(buf.len())
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        let n = match from.read(&mut buf[..want]) {
            Ok(n) => n,
            // The far side closed without TLS's goodbye, which many do: the end, where no length says otherwise.
            Err(e) if length.is_none() && e.kind() == std::io::ErrorKind::UnexpectedEof => 0,
            Err(e) => return Err(e),
        };
        if n == 0 {
            if length.is_some() {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            return Ok(false);
        }
        answer.body.extend_from_slice(&buf[..n]);
        left -= n as u64;
        if enough(&answer.body) {
            return Ok(false);
        }
    }
    Ok(true)
}
