//! Where an agent's web searches go, as the settings say it: the service, and the address of the person's own server.
//! The searching itself is Workroom's (`web/`).

use proxy::WebAddress;

/// Where searches go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Service {
    Exa,
    Parallel,
    /// The person's own server, at this address.
    Searxng(WebAddress),
    /// The program of this account of the person's, with its own web search.
    Account(String),
}

impl Service {
    /// The service and the place its searches go to, as the person is told: `Exa (mcp.exa.ai)`.
    pub fn said(&self) -> String {
        match self {
            Service::Exa => "Exa (mcp.exa.ai)".into(),
            Service::Parallel => "Parallel (mcp.parallel.ai)".into(),
            Service::Searxng(at) => format!("your own SearXNG server ({})", at.authority()),
            Service::Account(id) => format!("your account {id} (its own web search)"),
        }
    }

    /// As [`Service::said`], calling an account by the name `name` gives it when different from its id.
    pub fn said_named(&self, name: &str) -> String {
        match self {
            Service::Account(id) if !name.trim().is_empty() && name != id => {
                format!("your account {name} ({id}, its own web search)")
            }
            _ => self.said(),
        }
    }
}

/// The address of the person's own SearXNG server, as they typed it. It may be on this machine or their network.
pub fn own_address(text: &str) -> Result<WebAddress, String> {
    let at = WebAddress::parse(text)?;
    if at.has_query() {
        return Err("give the server's address alone, without a ? and what follows it".into());
    }
    Ok(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_persons_own_address_is_a_server_and_nothing_more() {
        let at = own_address("http://100.64.0.4:8888/searx/").unwrap();
        assert_eq!(
            at.under("/search?q=x").to_string(),
            "http://100.64.0.4:8888/searx/search?q=x"
        );
        assert_eq!(
            Service::Searxng(at).said(),
            "your own SearXNG server (100.64.0.4:8888)"
        );
        for bad in ["searx.local", "http://me:pw@searx.local/", "http://a/?q=1"] {
            assert!(own_address(bad).is_err(), "{bad}");
        }
    }
}
