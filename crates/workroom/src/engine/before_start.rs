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

    /// No agent starts before "Before you start" is accepted as it reads now. A refusal is remembered for the clock's
    /// next look (`consent_again`).
    pub(crate) fn require_consent(&self) -> R<()> {
        let refused = match self.consent_word() {
            Ok(last) if crate::consent::accepts(last.as_ref(), &self.facts()) => return Ok(()),
            Ok(_) => no(409, crate::consent::REFUSAL),
            Err(e) => no(500, e),
        };
        self.consent_refused.store(true, Ordering::SeqCst);
        Err(refused)
    }

    /// Whether it is accepted now and was refused to anybody since this was last asked: what waited for it goes on.
    /// The mark is taken before it is asked, so a refusal meanwhile counts for the next look.
    pub(super) fn consent_again(&self) -> bool {
        self.consent_refused.swap(false, Ordering::SeqCst) && self.require_consent().is_ok()
    }

    /// What a start had taken waits again. Where this refused it (`why`), a look since then missed it: one more is due.
    pub(super) fn consent_look_again(&self, why: &str) {
        let refused = why.contains(crate::consent::REFUSAL);
        self.consent_refused.fetch_or(refused, Ordering::SeqCst);
    }

    pub(crate) fn facts(&self) -> crate::consent::Facts {
        crate::consent::Facts::of_agents(&self.agents(), &self.home)
    }
}
