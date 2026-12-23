//! "Before you start" as the engine asks for it: how it reads with the settings this program runs with, whether the
//! person accepted that, and their acceptance. The text itself, and what an earlier acceptance covers, is `consent/`.

use super::*;

impl Engine {
    /// "Before you start", as it reads with the settings this program runs with, and whether it is accepted.
    pub fn consent_view(&self) -> R<Value> {
        let last = self.consent_word().map_err(|e| no(500, e))?;
        Ok(crate::consent::status_of(last.as_ref(), &self.facts()))
    }

    /// The record's last word about consent. The record is read again only when it changed since the last reading:
    /// it is asked before every start of an agent, and it can be changed from a terminal while this program runs.
    fn consent_word(&self) -> Result<Option<crate::consent::Last>, String> {
        let file = crate::paths::record_file(&self.home);
        let mut cached = lock(&self.consent_word);
        let seen = Seen::of(std::slice::from_ref(&file));
        if let Some((was, last)) = cached.as_ref() {
            if *was == seen {
                return Ok(last.clone());
            }
        }
        let last = crate::consent::last_word(&file)?;
        *cached = Some((seen, last.clone()));
        Ok(last)
    }

    /// Accept the text the page showed. `hash` is that text's: a text that changed meanwhile is not accepted.
    pub fn accept_consent(&self, hash: &str) -> R<Value> {
        let facts = self.facts();
        if hash != crate::consent::hash(&facts) {
            return Err(no(
                409,
                "\"Before you start\" changed since this page showed it. Read it again.",
            ));
        }
        self.rec(
            "person",
            "consent.accept",
            "consent",
            crate::consent::accept_detail(&facts, "page"),
        )
        .map_err(|e| {
            no(
                500,
                format!("the acceptance could not be written to the record: {e}"),
            )
        })?;
        self.consent_view()
    }

    /// No agent starts before "Before you start" is accepted as it reads now.
    pub(crate) fn require_consent(&self) -> R<()> {
        match self.consent_word() {
            Ok(last) if crate::consent::accepts(last.as_ref(), &self.facts()) => Ok(()),
            Ok(_) => Err(no(409, crate::consent::REFUSAL)),
            Err(e) => Err(no(500, e)),
        }
    }

    pub(crate) fn facts(&self) -> crate::consent::Facts {
        crate::consent::Facts::of_agents(&self.agents(), &self.home)
    }
}
