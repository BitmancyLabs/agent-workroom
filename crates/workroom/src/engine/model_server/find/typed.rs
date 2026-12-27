//! The model server at an address as a person types it: a computer's name or IP address and a port, and nothing else
//! they would have to know.
//!
//! - Whether the server speaks `http://` or `https://` is found out: with neither in the address it is asked in plain
//!   HTTP, as model servers speak unless they are told otherwise, and over TLS where that is no model server's answer.
//! - With no port either, the usual ones are asked ([`PLACES`], and 443 over TLS), all at once and without the key: any
//!   program may be there. The key goes to the one of them that wants one, and to none where several do.
//! - The key given with the address goes nowhere it could be read on the way (`agent::server::password_may_go`): such a
//!   server is asked without it. One that then wants a key is told of, with why it was not sent, and on a private network
//!   the person can say that it may be (`unencrypted` in the answer, `key_unencrypted` in the next question).
//! - Where nothing is found, the words say what is wrong and what to look at.

use std::net::ToSocketAddrs;

use agent::server::{address_typed, password_may_go, Typed};

use super::super::try_it::unencrypted;
use super::*;

/// What came of asking at one place.
struct Asked {
    server: ModelServer,
    found: Result<Found, Nope>,
    /// Why the key was kept back, if one was given.
    kept_back: Option<String>,
}

impl Asked {
    /// Whether it is a model server that wants a key, or another one.
    fn wants_key(&self) -> bool {
        self.found.as_ref().is_ok_and(|found| found.password)
    }

    fn in_plain_on_a_private_network(&self) -> bool {
        let at = (self.server.host.as_str(), self.server.port);
        self.server.scheme == Scheme::Http
            && at
                .to_socket_addrs()
                .is_ok_and(|mut all| all.all(|a| proxy::on_private_network(a.ip())))
    }

    /// Why its key was kept back, of a model server that wants one.
    fn wants_kept_back(&self) -> Option<&String> {
        self.kept_back.as_ref().filter(|_| self.wants_key())
    }
}

impl Engine {
    /// The model servers at the address in a form: `servers` as [`Engine::find_model_servers`] gives them, and `said`
    /// for the person where there is none or its key was not sent. The key is `password`, or the one kept for
    /// `account`.
    pub(super) fn find_typed(&self, address: &str, body: &Value) -> R<Value> {
        let typed = address_typed(address).map_err(bad_input)?;
        let asked = match (typed.scheme, typed.port) {
            (None, None) => self.ask_usual_ports(&typed, body)?,
            (None, Some(port)) => vec![self.ask_either(&typed, port, body)?],
            _ => {
                let server = server_at(&typed.base_url())?;
                vec![self.ask_at(&typed, server.scheme, server.port, body)?]
            }
        };
        let locked = asked.iter().filter(|one| one.wants_key()).count();
        // The person may let their key go to it unencrypted, and is asked with what that means.
        let plain = !unencrypted(body)
            && asked
                .iter()
                .any(|one| one.wants_kept_back().is_some() && one.in_plain_on_a_private_network());
        let said = match asked.iter().find_map(Asked::wants_kept_back) {
            Some(_) if plain => Some(format!(
                "This server asks for a key, and yours was not sent: nothing is encrypted on the way to {}, so others \
                 on the network could read it.",
                typed.host
            )),
            Some(why) => Some(why.clone()),
            None if locked > 1 && key_given(body) => Some(format!(
                "More than one server on {0} wants a key, so yours was sent to none of them. Give the port of yours \
                 too, such as {0}:8000.",
                typed.host
            )),
            None if asked.iter().any(|one| one.found.is_ok()) => None,
            None => Some(why_none(&typed, &asked)),
        };
        let servers: Vec<Value> = asked
            .into_iter()
            .filter_map(|one| one.found.ok().map(|found| told(&one.server, found)))
            .collect();
        Ok(json!({"servers": servers, "said": said, "unencrypted": plain}))
    }

    /// An address in full: how its server is spoken to, and at which port, is asked of it without a key where the person
    /// did not say. One that `was` spoken to over TLS stays so, whatever answers now: only `http://` typed in front takes
    /// that away. With a `key` to be sent there, one that does not answer is not guessed.
    pub(in crate::engine) fn found_out(&self, typed: &Typed, was: &str, key: bool) -> R<String> {
        let same = |was: &ModelServer| {
            was.scheme == Scheme::Https
                && was.host == typed.host
                && typed.port.is_none_or(|port| port == was.port)
        };
        if let (None, Some(was)) = (typed.scheme, server_at(was).ok().filter(same)) {
            return Ok(was.base_url());
        }
        match (typed.scheme, typed.port) {
            (None, None) => {
                let asked = self.ask_usual_ports(typed, &Value::Null)?;
                let mut found = asked.iter().filter(|one| one.found.is_ok());
                match (found.next(), found.next()) {
                    (Some(one), None) => Ok(one.server.base_url()),
                    (None, _) => Err(bad_input(why_none(typed, &asked))),
                    _ => Err(bad_input(format!(
                        "More than one server answers on {0}. Give the port of yours too, such as {0}:8000.",
                        typed.host
                    ))),
                }
            }
            (None, Some(port)) => {
                let Asked { server, found, .. } = self.ask_either(typed, port, &Value::Null)?;
                let (Err(Nope::NoConn(why)), Scheme::Http) = (found, server.scheme) else {
                    return Ok(server.base_url());
                };
                if key && password_may_go(server.scheme, &server.host, false).is_err() {
                    return Err(bad_input(format!(
                        "{} If it speaks https, you can give the address with https:// in front.",
                        why.said(&server)
                    )));
                }
                Ok(server.base_url())
            }
            _ => Ok(typed.base_url()),
        }
    }

    /// Ask in plain HTTP, and over TLS where something else than a model server answers so.
    fn ask_either(&self, typed: &Typed, port: u16, body: &Value) -> R<Asked> {
        if port == 443 {
            return self.ask_at(typed, Scheme::Https, port, body);
        }
        let plain = self.ask_at(typed, Scheme::Http, port, body)?;
        use NoConn::{Ended, NoTls, Silent, Slow};
        if !matches!(
            plain.found,
            Err(Nope::NoHttp | Nope::Other(_) | Nope::NoConn(Ended | Silent))
        ) {
            return Ok(plain);
        }
        let over_tls = self.ask_at(typed, Scheme::Https, port, body)?;
        Ok(match over_tls.found {
            Err(Nope::NoConn(NoTls | Slow | Ended | Silent)) => plain,
            _ => over_tls,
        })
    }

    fn ask_at(&self, typed: &Typed, scheme: Scheme, port: u16, body: &Value) -> R<Asked> {
        let server = server_at(&format!("{}://{}:{port}", scheme.word(), typed.host))?;
        self.may_be_asked(&server)?;
        let mut kept_back = password_may_go(scheme, &server.host, unencrypted(body))
            .err()
            .filter(|_| key_given(body));
        let password = match kept_back {
            Some(_) => None,
            None => match self.password_for(&server, body) {
                Ok(password) => password,
                Err(no) if typed_in(body, "password") => return Err(no),
                // The key kept for an account is for another place: this one is asked without it.
                Err(no) => {
                    kept_back = Some(no.text);
                    None
                }
            },
        };
        let found = look_in(&server, password.as_ref(), SERVER_TIME);
        Ok(Asked {
            server,
            found,
            kept_back,
        })
    }

    fn ask_usual_ports(&self, typed: &Typed, body: &Value) -> R<Vec<Asked>> {
        let plain = usual_ports().into_iter().map(|port| (Scheme::Http, port));
        let places: Vec<_> = plain
            .chain([(Scheme::Https, 443)])
            .filter(|(_, port)| !self.is_this_page(&typed.host, *port))
            .collect();
        let mut all: Vec<Asked> = std::thread::scope(|scope| {
            let asked: Vec<_> = places
                .into_iter()
                .map(|(scheme, port)| {
                    scope.spawn(move || self.ask_at(typed, scheme, port, &Value::Null))
                })
                .collect();
            asked
                .into_iter()
                .filter_map(|one| one.join().ok())
                .collect::<R<_>>()
        })?;
        let mut locked = all.iter_mut().filter(|one| one.wants_key());
        if let (Some(one), None) = (locked.next(), locked.next()) {
            *one = self.ask_at(typed, one.server.scheme, one.server.port, body)?;
        }
        Ok(all)
    }
}

/// Whether a form came with a key: one typed there, or the one kept for its account.
fn key_given(body: &Value) -> bool {
    typed_in(body, "password") || typed_in(body, "account")
}

fn typed_in(body: &Value, key: &str) -> bool {
    body[key].as_str().is_some_and(|v| !v.trim().is_empty())
}

/// The ports asked at an address that names none.
fn usual_ports() -> Vec<u16> {
    match test_hook!("WORKROOM_TEST_MODEL_PORTS") {
        Some(_) => ports(),
        None => PLACES.to_vec(),
    }
}

fn server_at(base_url: &str) -> R<ModelServer> {
    ModelServer::parse(base_url, "any").map_err(bad_input)
}

/// Why no model server was found at an address, for the person who typed it.
fn why_none(typed: &Typed, asked: &[Asked]) -> String {
    let no = |one: &Asked| one.found.as_ref().err().copied();
    if let [one] = asked {
        return no(one).map_or_else(String::new, |why| why.said(&one.server));
    }
    let host = &typed.host;
    // A server is there, and only its certificate stands in the way.
    let cert = |one: &Asked| match no(one)? {
        Nope::NoConn(why @ NoConn::Cert(_)) => Some(why.said(&one.server)),
        _ => None,
    };
    if let Some(said) = asked.iter().find_map(cert) {
        return said;
    }
    let all = |why: NoConn| asked.iter().all(|one| no(one) == Some(Nope::NoConn(why)));
    if let Some(one) = asked.first().filter(|_| all(NoConn::NoName)) {
        return NoConn::NoName.said(&one.server);
    }
    if all(NoConn::Slow) {
        return format!(
            "{host} doesn't answer. Check the address, that the computer is on, and that its firewall lets the \
             server's port through. If you know the port, give it too, such as {host}:8000."
        );
    }
    format!(
        "No model server was found on {host} at the usual ports. Give the port too, such as {host}:8000: the program \
         that serves the model names it when it starts."
    )
}

impl Nope {
    fn said(self, server: &ModelServer) -> String {
        let place = server.place();
        match self {
            Nope::NoConn(why) => why.said(server),
            Nope::NoHttp => format!(
                "Something answers at {place}, but not the way a model server does. Check the port."
            ),
            Nope::Other(300..=399) => format!(
                "{place} sends on to another address. If the server has an https:// address, give that one."
            ),
            Nope::Other(500..=599) => format!(
                "{place} answers with an error of its own. The server may be starting: look at what it says, then try \
                 again."
            ),
            Nope::Other(_) => format!(
                "Something answers at {place}, but it gives no list of models, as a model server does (at /v1/models). \
                 Check the port."
            ),
        }
    }
}
