//! A connection to the person's model server, from this machine, outside any sandbox: plain, or over TLS, with the
//! certificate checked as the proxy checks a key's place (`proxy::tls_config`: this computer's authorities, and those of
//! `WORKROOM_EXTRA_ROOTS`). Nothing switches that check off.
//!
//! Why there is none is told apart ([`NoConn`]), since each has its own mending: nothing listens there, the computer is
//! not to be reached, nobody knows its name, or its certificate is not one to trust ([`BadCert`]).

use super::*;
use rustls::{CertificateError, Error as TlsError};

/// Why there is no connection to a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoConn {
    /// Nothing listens at its address.
    Refused,
    /// It did not take the connection in time, or its network was not to be reached.
    Slow,
    /// No address is known for its name.
    NoName,
    /// It took the connection and said nothing in time.
    Silent,
    /// It took the connection and ended it with no word, as a tunnel does whose other end is gone.
    Ended,
    /// A key was to go there unencrypted, and no address of its name is one it may go to (`proxy::plain_may_reach`).
    NotPrivate,
    /// It is spoken to over TLS, and what is there speaks none.
    NoTls,
    /// Its certificate does not hold.
    Cert(BadCert),
}

/// What is the matter with a server's certificate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BadCert {
    /// No authority this computer trusts has signed it: one it made itself, or a company's own.
    Unknown,
    /// It is for another name than the one the server was asked under, an address often.
    OtherName,
    /// It is over, or does not begin yet.
    Time,
    /// It could not be checked: this computer has no list of authorities.
    NoList,
    /// It could not be checked: the file of more authorities (`keys::extra_roots`) can't be used.
    BadFile,
    Other,
}

/// A connection that is up. A read or a write lasts at most as long as was last said for it, over TLS too: there one read
/// takes several of the connection's own, until a whole piece is there.
pub(super) struct Conn {
    tcp: TcpStream,
    tls: Option<Box<rustls::ClientConnection>>,
    read_time: Duration,
    write_time: Duration,
}

impl Conn {
    pub(super) fn set_read_time(&mut self, time: Duration) {
        self.read_time = time;
    }

    pub(super) fn set_write_time(&mut self, time: Duration) {
        self.write_time = time;
    }
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut tcp = Until(&self.tcp, Instant::now() + self.read_time);
        match &mut self.tls {
            None => tcp.read(buf),
            Some(tls) => rustls::Stream::new(&mut **tls, &mut tcp).read(buf),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut tcp = Until(&self.tcp, Instant::now() + self.write_time);
        match &mut self.tls {
            None => tcp.write(buf),
            Some(tls) => rustls::Stream::new(&mut **tls, &mut tcp).write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let mut tcp = Until(&self.tcp, Instant::now() + self.write_time);
        match &mut self.tls {
            None => tcp.flush(),
            Some(tls) => rustls::Stream::new(&mut **tls, &mut tcp).flush(),
        }
    }
}

/// A socket whose every read and write ends at `until`, so that a server that sends its answer byte by byte holds nobody
/// longer.
struct Until<'a>(&'a TcpStream, Instant);

impl Until<'_> {
    fn left(&self) -> std::io::Result<Option<Duration>> {
        match self.1.saturating_duration_since(Instant::now()) {
            Duration::ZERO => Err(std::io::ErrorKind::TimedOut.into()),
            left => Ok(Some(left)),
        }
    }
}

impl Read for Until<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.set_read_timeout(self.left()?)?;
        self.0.read(buf)
    }
}

impl Write for Until<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.set_write_timeout(self.left()?)?;
        self.0.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// A connection to the server, made before `until`. One that a password goes over in plain HTTP is made to the loopback
/// alone: a name that says "this computer" can be given another address.
pub(super) fn connect(
    server: &ModelServer,
    password: Option<&Password>,
    until: Instant,
) -> Result<Conn, NoConn> {
    let tcp = reach(server, password, until)?;
    let tls = match server.scheme {
        Scheme::Http => None,
        Scheme::Https => Some(Box::new(greet(&tcp, &server.host, until)?)),
    };
    Ok(Conn {
        tcp,
        tls,
        read_time: SERVER_TIME,
        write_time: SERVER_TIME,
    })
}

fn reach(
    server: &ModelServer,
    password: Option<&Password>,
    until: Instant,
) -> Result<TcpStream, NoConn> {
    let addrs = (server.host.as_str(), server.port)
        .to_socket_addrs()
        .map_err(|_| NoConn::NoName)?;
    let may = |addr: &std::net::SocketAddr| {
        server.scheme == Scheme::Https
            || password.is_none_or(|p| proxy::plain_may_reach(addr.ip(), p.unencrypted))
    };
    let mut addrs = addrs.filter(may).peekable();
    if addrs.peek().is_none() {
        return Err(NoConn::NotPrivate);
    }
    let mut why = NoConn::Slow;
    for (i, addr) in addrs.enumerate() {
        let wait = until.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            return Err(NoConn::Slow);
        }
        match TcpStream::connect_timeout(&addr, wait) {
            Ok(conn) => return Ok(conn),
            // Refused only when every address of the name refuses.
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                if i == 0 {
                    why = NoConn::Refused;
                }
            }
            Err(_) => why = NoConn::Slow,
        }
    }
    Err(why)
}

/// The TLS greeting, to its end: the server's certificate holds for `host`. Where nothing can be checked, for want of
/// authorities, it is begun all the same, trusting nobody, since a server that is off or speaks no TLS is to be told apart
/// there too; it never ends in a connection then.
fn greet(tcp: &TcpStream, host: &str, until: Instant) -> Result<rustls::ClientConnection, NoConn> {
    let more = keys::extra_roots();
    if let Ok((config, _)) = proxy::tls_config(more.as_deref()) {
        return greet_with(config, tcp, host, until);
    }
    // A file that can be used is a list, so with one named it is the file that is wrong.
    let unchecked = NoConn::Cert(match more {
        Some(_) => BadCert::BadFile,
        None => BadCert::NoList,
    });
    let config = trusting_nobody().ok_or(unchecked)?;
    Err(match greet_with(config, tcp, host, until) {
        Ok(_) | Err(NoConn::Cert(_)) => unchecked,
        Err(why) => why,
    })
}

/// With no authority in it, so that every certificate is refused.
fn trusting_nobody() -> Option<Arc<rustls::ClientConfig>> {
    #[allow(deprecated)] // the provider the proxy uses too (`proxy::tls_config`)
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
    Some(Arc::new(config))
}

fn greet_with(
    config: Arc<rustls::ClientConfig>,
    tcp: &TcpStream,
    host: &str,
    until: Instant,
) -> Result<rustls::ClientConnection, NoConn> {
    let name = rustls::pki_types::ServerName::try_from(host.to_string())
        .map_err(|_| NoConn::Cert(BadCert::OtherName))?;
    let mut tls = rustls::ClientConnection::new(config, name).map_err(|_| NoConn::NoTls)?;
    while tls.is_handshaking() {
        if let Err(e) = tls.complete_io(&mut Until(tcp, until)) {
            use std::io::ErrorKind as Kind;
            return Err(match e.kind() {
                Kind::Interrupted => continue,
                Kind::TimedOut | Kind::WouldBlock => NoConn::Silent,
                Kind::UnexpectedEof
                | Kind::ConnectionReset
                | Kind::ConnectionAborted
                | Kind::BrokenPipe => NoConn::Ended,
                _ => why_no_tls(&e),
            });
        }
    }
    Ok(tls)
}

fn why_no_tls(e: &std::io::Error) -> NoConn {
    use CertificateError as C;
    match e.get_ref().and_then(|e| e.downcast_ref::<TlsError>()) {
        Some(TlsError::InvalidCertificate(why)) => NoConn::Cert(match why {
            // A server that signs its own is at once its own authority, and used as neither.
            C::UnknownIssuer | C::BadSignature => BadCert::Unknown,
            C::NotValidForName | C::NotValidForNameContext { .. } => BadCert::OtherName,
            C::Expired
            | C::ExpiredContext { .. }
            | C::NotValidYet
            | C::NotValidYetContext { .. } => BadCert::Time,
            // webpki's word for a certificate that is its own authority.
            other if format!("{other:?}").contains("CaUsedAsEndEntity") => BadCert::Unknown,
            _ => BadCert::Other,
        }),
        _ => NoConn::NoTls,
    }
}

impl NoConn {
    /// For the person who typed this address: what is wrong, and what to look at.
    pub(super) fn said(self, server: &ModelServer) -> String {
        let (host, port, place) = (&server.host, server.port, server.place());
        match self {
            NoConn::Refused if agent::server::this_computer(host) => {
                format!("Nothing answers at {place}. Is the server running, and is {port} its port?")
            }
            NoConn::Refused => format!(
                "The computer {host} answers, but nothing takes connections at port {port}. Check the port, and that \
                 the server is running. Many model servers listen to their own computer alone until they are told \
                 otherwise: vLLM and llama.cpp with --host 0.0.0.0, Ollama with OLLAMA_HOST=0.0.0.0, LM Studio with \
                 “Serve on Local Network”."
            ),
            NoConn::Slow => format!(
                "{place} doesn't answer. Check the address and the port, that the computer is on, and that its firewall \
                 lets port {port} through."
            ),
            NoConn::NoName => format!(
                "No computer named {host} was found. Check the name, or give the computer's IP address."
            ),
            NoConn::Silent => format!(
                "{place} takes a connection but doesn't answer. The server may be starting, or have much to do: try \
                 again in a while."
            ),
            NoConn::Ended => {
                let or = match server.scheme {
                    Scheme::Http => "",
                    Scheme::Https => " If it speaks no https, give the address with http:// in front.",
                };
                format!(
                    "{place} takes a connection and ends it with no answer. Is the server behind it running, and is \
                     {port} its port?{or}"
                )
            }
            NoConn::NotPrivate => format!(
                "The key was not sent to {host}: it is not on a private network, and nothing is encrypted on the way there. \
                 Use the server's https:// address."
            ),
            NoConn::NoTls => format!(
                "{place} answers, but not over https://. Try the address with http:// in front, or with nothing."
            ),
            NoConn::Cert(BadCert::Unknown) => format!(
                "The certificate of {place} is not signed by an authority this computer trusts, so Workroom can't be \
                 sure that it is your server. If your company or you made it, add its authority to the certificates \
                 of the computer Workroom runs on, then try again."
            ),
            NoConn::Cert(BadCert::OtherName) => format!(
                "The certificate of {place} is for another name than {host}. Give the address with the name the \
                 certificate is for."
            ),
            NoConn::Cert(BadCert::Time) => format!(
                "The certificate of {place} has run out, or is not valid yet. Renew it on the server, and check the \
                 clocks of both computers."
            ),
            NoConn::Cert(BadCert::NoList) => format!(
                "Workroom can't check the certificate of {place}: the computer it runs on has no list of certificate \
                 authorities. Install the package ca-certificates there, then try again."
            ),
            NoConn::Cert(BadCert::BadFile) => format!(
                "Workroom can't check the certificate of {place}: the file of certificates that {0} names can't be \
                 used. Correct the file, or start Workroom without {0}, then try again.",
                keys::EXTRA_ROOTS
            ),
            NoConn::Cert(BadCert::Other) => {
                format!("The certificate of {place} can't be used. Look at how https is set up on the server.")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{nobodys_port, serve};
    use super::*;

    /// Set in the program a test starts: that test alone, in a process of its own.
    const OF_ITS_OWN: &str = "CONN_TEST_OF_ITS_OWN";

    /// Whether this is the test itself. If not, it has now run, in a process of its own that trusts an authority made for
    /// it: a computer may have none, as a sandbox does.
    fn with_an_authority(test: &str) -> bool {
        let made = rcgen::generate_simple_self_signed(vec!["authority.example".to_string()]);
        with_only(test, keys::EXTRA_ROOTS, &made.unwrap().cert.pem())
    }

    /// The same, where `named` alone, of all that names a file of authorities, names one, with this in it.
    fn with_only(test: &str, named: &str, pem: &str) -> bool {
        if std::env::var_os(OF_ITS_OWN).is_some() {
            return true;
        }
        let dir = testdir::TestDir::new("wr", test);
        let roots = dir.join("roots.pem");
        std::fs::write(&roots, pem).unwrap();
        let ran = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--nocapture"])
            .arg(format!("engine::model_server::conn::tests::{test}"))
            .env(OF_ITS_OWN, "1")
            .env_remove("SSL_CERT_DIR")
            .env_remove("SSL_CERT_FILE")
            .env_remove(keys::EXTRA_ROOTS)
            .env(named, &roots)
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&ran.stdout);
        let said = String::from_utf8_lossy(&ran.stderr);
        assert!(ran.status.success(), "{out}{said}");
        assert!(
            out.contains("1 passed"),
            "this test has another name now: {out}"
        );
        false
    }

    fn no_conn(base_url: &str) -> (NoConn, String) {
        let server = ModelServer::parse(base_url, "m").unwrap();
        let why = connect(&server, None, Instant::now() + SERVER_TIME)
            .err()
            .unwrap();
        (why, why.said(&server))
    }

    /// The person's yes to send a key unencrypted is for a private network: another address isn't even connected to.
    #[test]
    fn a_key_in_plain_is_not_taken_to_an_address_of_the_internet() {
        let server = ModelServer::parse("http://192.0.2.7:8000", "m").unwrap();
        for unencrypted in [true, false] {
            let word = "made-up".to_string();
            let begun = Instant::now();
            let key = Password { word, unencrypted };
            let why = connect(&server, Some(&key), begun + SERVER_TIME).err();
            assert_eq!(why, Some(NoConn::NotPrivate));
            assert!(begun.elapsed() < Duration::from_secs(1));
        }
        assert!(NoConn::NotPrivate
            .said(&server)
            .contains("not on a private network"));
    }

    #[allow(deprecated)] // the provider the proxy uses too (`proxy::tls_config`)
    fn greeter(made: &rcgen::CertifiedKey<rcgen::KeyPair>) -> Arc<rustls::ServerConfig> {
        let key = rustls::pki_types::PrivateKeyDer::try_from(made.signing_key.serialize_der());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![made.cert.der().clone()], key.unwrap())
            .unwrap();
        Arc::new(config)
    }

    /// A stand-in that greets over TLS with a certificate for these names that it made itself.
    fn own_certificate(names: &[&str]) -> u16 {
        let made = rcgen::generate_simple_self_signed(
            names.iter().map(|n| n.to_string()).collect::<Vec<_>>(),
        )
        .unwrap();
        let config = greeter(&made);
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = door.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut conn in door.incoming().flatten() {
                let mut tls = rustls::ServerConnection::new(config.clone()).unwrap();
                while tls.is_handshaking() && tls.complete_io(&mut conn).is_ok() {}
            }
        });
        port
    }

    #[test]
    fn why_there_is_no_connection_is_told_apart() {
        if !with_an_authority("why_there_is_no_connection_is_told_apart") {
            return;
        }
        let (_held, port) = nobodys_port();
        let (why, said) = no_conn(&format!("http://127.0.0.1:{port}"));
        assert_eq!(why, NoConn::Refused);
        assert!(
            said.contains(&format!("is {port} its port?")) && !said.contains("0.0.0.0"),
            "{said}"
        );
        // One of another computer may listen to its own computer alone.
        let far = ModelServer::parse("http://192.0.2.7:8000", "m").unwrap();
        assert!(NoConn::Refused.said(&far).contains("--host 0.0.0.0"));
        let (why, said) = no_conn("http://no-such-computer.invalid:8000");
        assert_eq!(why, NoConn::NoName);
        assert!(
            said.contains("No computer named no-such-computer.invalid"),
            "{said}"
        );
        let plain = serve(Some(
            "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n",
        ));
        let (why, said) = no_conn(&format!("https://127.0.0.1:{}", plain.port));
        assert_eq!(why, NoConn::NoTls);
        assert!(said.contains("not over https://"), "{said}");
    }

    /// A certificate is never let pass: one that a server made itself is said to be that.
    #[test]
    fn a_certificate_that_nobody_vouches_for_is_refused() {
        if !with_an_authority("a_certificate_that_nobody_vouches_for_is_refused") {
            return;
        }
        for names in [&["localhost"][..], &["elsewhere.example.org"]] {
            let port = own_certificate(names);
            let (why, said) = no_conn(&format!("https://localhost:{port}"));
            assert_eq!(why, NoConn::Cert(BadCert::Unknown), "{names:?}: {said}");
            assert!(
                said.contains("not signed by an authority this computer trusts"),
                "{said}"
            );
        }
    }

    /// With no authorities to check against it is said to be this computer's lack, not the certificate's, and what is
    /// wrong with the server is told as ever.
    #[test]
    fn a_computer_with_no_list_of_authorities_is_said_to_have_none() {
        // The list named here is taken for the computer's own, and there is nothing in it.
        if !with_only(
            "a_computer_with_no_list_of_authorities_is_said_to_have_none",
            "SSL_CERT_FILE",
            "",
        ) {
            return;
        }
        let port = own_certificate(&["localhost"]);
        let server = ModelServer::parse(&format!("https://localhost:{port}"), "m").unwrap();
        let (why, said) = no_conn(&format!("https://localhost:{port}"));
        assert_eq!(why, NoConn::Cert(BadCert::NoList), "{said}");
        assert!(
            said.contains("Install the package ca-certificates"),
            "{said}"
        );
        assert_eq!(stands(&server), Stands::Answers);
        let plain = serve(Some(
            "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n",
        ));
        let (why, _) = no_conn(&format!("https://127.0.0.1:{}", plain.port));
        assert_eq!(why, NoConn::NoTls);
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = door.local_addr().unwrap().port();
        std::thread::spawn(move || door.incoming().for_each(drop));
        let gone = ModelServer::parse(&format!("https://127.0.0.1:{port}"), "m").unwrap();
        assert_eq!(stands(&gone), Stands::Off);
    }

    #[test]
    fn a_file_of_authorities_that_cannot_be_used_is_said_to_be_what_is_wrong() {
        if !with_only(
            "a_file_of_authorities_that_cannot_be_used_is_said_to_be_what_is_wrong",
            keys::EXTRA_ROOTS,
            "",
        ) {
            return;
        }
        let port = own_certificate(&["localhost"]);
        let (why, said) = no_conn(&format!("https://localhost:{port}"));
        assert_eq!(why, NoConn::Cert(BadCert::BadFile), "{said}");
        assert!(
            said.contains(keys::EXTRA_ROOTS) && !said.contains("Install"),
            "{said}"
        );
    }

    /// A server that takes the connection and says nothing holds nobody longer than the time there is.
    #[test]
    fn a_greeting_that_never_ends_is_given_up() {
        if !with_an_authority("a_greeting_that_never_ends_is_given_up") {
            return;
        }
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = silent.local_addr().unwrap().port();
        let server = ModelServer::parse(&format!("https://127.0.0.1:{port}"), "m").unwrap();
        let begun = Instant::now();
        let why = connect(&server, None, begun + Duration::from_millis(300)).err();
        assert_eq!(why, Some(NoConn::Silent));
        assert!(begun.elapsed() < SERVER_TIME);
    }

    #[test]
    fn a_tunnel_with_nothing_at_its_other_end_is_off() {
        if !with_an_authority("a_tunnel_with_nothing_at_its_other_end_is_off") {
            return;
        }
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = door.local_addr().unwrap().port();
        std::thread::spawn(move || door.incoming().for_each(drop));
        for scheme in ["http", "https"] {
            let server = ModelServer::parse(&format!("{scheme}://127.0.0.1:{port}"), "m").unwrap();
            assert_eq!(stands(&server), Stands::Off, "{scheme}");
        }
        assert_eq!(
            no_conn(&format!("https://127.0.0.1:{port}")).0,
            NoConn::Ended
        );
    }

    /// Over TLS a piece of an answer that comes byte by byte is no reason to wait longer than was said.
    #[test]
    fn an_answer_byte_by_byte_over_tls_is_given_up_in_time() {
        let made = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
        let (config, mut roots) = (greeter(&made), rustls::RootCertStore::empty());
        roots.add(made.cert.der().clone()).unwrap();
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let tcp = TcpStream::connect(door.local_addr().unwrap()).unwrap();
        let (mut far, _) = door.accept().unwrap();
        std::thread::spawn(move || {
            let mut tls = rustls::ServerConnection::new(config).unwrap();
            while tls.is_handshaking() && tls.complete_io(&mut far).is_ok() {}
            tls.writer().write_all(&[b'x'; 200]).unwrap();
            let mut sealed = Vec::new();
            tls.write_tls(&mut sealed).unwrap();
            for byte in sealed {
                if far.write_all(&[byte]).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        });
        #[allow(deprecated)] // the provider the proxy uses too (`proxy::tls_config`)
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let trusts = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let mut tls =
            rustls::ClientConnection::new(Arc::new(trusts), "localhost".try_into().unwrap())
                .unwrap();
        while tls.is_handshaking() {
            tls.complete_io(&mut &tcp).unwrap();
        }
        let mut conn = Conn {
            tcp,
            tls: Some(Box::new(tls)),
            read_time: Duration::from_millis(300),
            write_time: SERVER_TIME,
        };
        let begun = Instant::now();
        let mut answer = [0; 300];
        use std::io::ErrorKind::{TimedOut, WouldBlock};
        let why = conn.read(&mut answer).unwrap_err().kind();
        assert!(matches!(why, TimedOut | WouldBlock), "{why:?}");
        assert!(begun.elapsed() < Duration::from_secs(3));
        // What had come by then counts: read on, it is whole.
        conn.set_read_time(Duration::from_secs(60));
        assert_eq!(conn.read(&mut answer).unwrap(), 200);
    }
}
