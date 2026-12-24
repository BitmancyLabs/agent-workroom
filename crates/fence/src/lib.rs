//! The fence an agent runs behind: start a session, run a command in it, pass files in and out, stop it, and say what
//! the fence is. The interface is [`session::Session`]. Behind it: the bubblewrap backend (`bwrap`; a fenced program is
//! started through the `workroom-fence run` command), no fence at all, which needs the person's choice handed in (`none`), files in
//! and out (`copy`), emptying a folder an agent has written in (`remove`), a sandbox's scratch folder (`scratch`), the environment a child starts with (`env`),
//! the system calls it may make (`seccomp`),
//! and the system calls all of them need (`sys`).

// Two functions, `sys::close_others_on_exec` and `sys::hold_to`, are allowed an `unsafe` block and say why; nothing else
// may have one.
#![deny(unsafe_code)]

pub mod bwrap;
pub mod copy;
pub mod env;
pub mod none;
pub mod pause;
pub mod remove;
pub mod scratch;
pub mod seccomp;
pub mod session;
pub mod sys;

/// Which boundary a session runs behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Bwrap,
    None,
}

impl Backend {
    /// The label in plain words, for a person and for the record.
    pub fn label(self) -> &'static str {
        match self {
            Backend::Bwrap => bwrap::LABEL,
            Backend::None => none::LABEL,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Backend;

    #[test]
    fn every_backend_says_what_it_is() {
        assert_eq!(Backend::Bwrap.label(), "process fence (bubblewrap)");
        assert_eq!(Backend::None.label(), "not fenced");
    }
}
