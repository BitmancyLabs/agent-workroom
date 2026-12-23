//! The names people and files give things, and what each may be made of: a leaf that the settings file's checks and the
//! parts it names (organizations, named agents, workflows, webhooks) all read, so that none of them needs another for it.

/// The built-in organization: the settings folder itself.
pub const DEFAULT_ORG: &str = "default";

/// The id of a thing kept as a file or folder named by it (a named agent, an organization, a goal): lower-case letters,
/// digits and dashes, 40 at most.
pub fn file_id_ok(id: &str) -> bool {
    let rule = agent::slug::SlugRule {
        max: 40,
        letter_first: false,
        trailing_dash: true,
        underscore: false,
    };
    agent::slug::slug_ok(id, rule)
}

/// The most characters a word has.
const MAX_WORD: usize = 40;

/// A fixed word of a workflow: a step's id, an outcome, a workflow's own id. A lower-case letter, then
/// lower-case letters, digits and dashes.
pub fn word_ok(word: &str) -> bool {
    let rule = agent::slug::SlugRule {
        max: MAX_WORD,
        letter_first: true,
        trailing_dash: true,
        underscore: false,
    };
    agent::slug::slug_ok(word, rule)
}

/// Is this a JSON pointer (RFC 6901) a hook may name for its items' titles?
pub fn pointer_ok(pointer: &str) -> bool {
    pointer.starts_with('/') && pointer.len() <= 200 && !pointer.chars().any(char::is_control)
}
