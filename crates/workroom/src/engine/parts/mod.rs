//! How every part of a shell command ended: each program of a pipe, and each command of a row. A shell gives the end
//! of the last one only, so `make test | tail` ends with 0 when the tests failed.
//!
//! The command runs exactly as it was written. `pipefail` and `errexit` would change what it does, so neither is
//! turned on. Bash is asked to name each command before it runs it (a `DEBUG` trap), with how the one before ended
//! (`$?`, `PIPESTATUS`), on a descriptor of its own that leads into the run's error output, and to say what failed with
//! nothing to handle it (an `ERR` trap, which leaves out pipes and what stands before a `&&`, so it cannot stand
//! alone). [`Sieve`] takes those lines out again before anybody reads the output. How the command is put together is read from its text
//! ([`scan`]), and [`Followed::judge`] lays the two together.
//!
//! What tells a failure from an end that is none:
//!
//! - what the command itself goes on after is none: the left side of `||`, the condition of an `if`, `while` or
//!   `until`, what `!` turns round, and an end that the next command looks at (`[ $? -eq 1 ]`, `rc=$?` that is used);
//! - programs that answer with 1 (`grep` that finds nothing, `diff` that finds a difference, `test`, `which`) did not
//!   fail with 1; with 2 and more they did ([`answers`]). It stays an answer when that 1 is handed on, by `x=$(grep ...)`,
//!   `return $?`, `wait $!` or `eval 'grep ...'` ([`Replay::whose`]);
//! - a program of a pipe that ended by a broken pipe (141) was cut off by a later one that had read enough;
//! - any other program before `head` and its like that ended with an error may have been cut off or have failed:
//!   nothing here can tell, and it is said so ([`Failed::cut_by`]).
//!
//! What cannot be judged is said ([`Ends::unjudged`]): a command run by `sh` on a machine with no bash; the inside of
//! a `sh -c '... | ...'`; a program put in the background that nobody waits for by its number; a command that looks at
//! the shell itself (`trap -p`, `$-`, `set -v`), which is not followed so that it sees what it would see; several
//! commands that `eval` makes; `coproc`; what a `trap` of its own runs, when that fails or has a pipe; and what comes
//! after the most commands that are followed (`bash.rs`). A program is one part whatever it runs inside: a script or a
//! Makefile with a pipe of its own answers for itself.
//!
//! What a followed command can notice: descriptors 218 and 219 are open, a shell array `_workroom` is there (never exported),
//! and the shell says a line of its own when a signal ended its last program.

mod bash;
mod scan;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;

use bash::{Sieve, NAMED, NO_MORE};
use scan::{Part, Script};

/// How much of a part's text is said.
const SHOWN: usize = 90;

/// What the shell's own state is read or changed with: such a command would see that it is followed.
const LOOKS_AT_THE_SHELL: [&str; 10] = [
    "$-",
    "${-",
    "extdebug",
    "functrace",
    "errtrace",
    "verbose",
    "BASH_XTRACEFD",
    "BASH_EXECUTION_STRING",
    "_workroom",
    "SHELLOPTS",
];

/// A command about to be run, read, and followed where it can be.
pub(super) struct Followed {
    script: Script,
    /// What bash's lines begin with, when it is followed.
    mark: Option<String>,
    before: String,
    /// Why it is not followed, when it holds more than its end tells.
    why_not: &'static str,
    /// It has an `ERR` trap of its own, so bash does not say by ours what failed.
    own_err: bool,
}

/// One part that failed.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Failed {
    pub text: String,
    pub code: i32,
    /// A later program of its pipe that stops reading early (`head`): it may only have been cut off.
    pub cut_by: Option<String>,
}

/// The program that gave the command its end, when that end is an answer and no failure.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Answer {
    pub text: String,
    /// "found no line".
    pub says: &'static str,
    /// It only filtered what another program printed (`make | grep -v ok`).
    pub filter: bool,
}

/// How the parts of a command ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Ends {
    pub failed: Vec<Failed>,
    pub answer: Option<Answer>,
    /// Programs that a later one of their pipe cut off, each with that one.
    pub cut: Vec<(String, String)>,
    /// Why not every part could be judged, when that is so.
    pub unjudged: Option<String>,
    /// Only the end of the command is known, and it is that of its last part.
    pub only_last: bool,
    /// The part whose end is the command's.
    pub last: String,
    /// It has more than one part.
    pub many: bool,
}

impl Ends {
    /// The parts that failed, in words: "`cargo test` ended with 101".
    pub(super) fn failed_words(&self) -> String {
        let mut words: Vec<String> = self
            .failed
            .iter()
            .take(3)
            .map(|f| format!("`{}` {}", f.text, ended(f.code)))
            .collect();
        if self.failed.len() > 3 {
            words.push(format!("{} more parts failed", self.failed.len() - 3));
        }
        words.join("; ")
    }

    /// Why a command that ended with 0 cannot be said to have gone well.
    pub(super) fn unjudged_words(&self) -> Option<String> {
        let why = self.unjudged.as_ref()?;
        Some(if self.only_last {
            format!(
                "it ended without an error, but only its last part, `{}`, decided: {why}",
                self.last
            )
        } else {
            format!("it ended without an error, but not every part of it could be judged: {why}")
        })
    }
}

/// What signal 31 means (after "was"): the sandbox ends a 32-bit program so (`fence::seccomp`).
pub(super) const BAD_CALL: &str = "ended by signal 31 (Bad system call): the sandbox runs no 32-bit programs, and ends one at its first call";

/// "ended with 2", or what a shell means by a number above 128.
fn ended(code: i32) -> String {
    match code {
        127 => "ended with 127 (a program it names is not there)".into(),
        126 => "ended with 126 (a program it names could not be started)".into(),
        137 => "was killed (signal 9), as the system does when memory runs out".into(),
        159 => format!("was {}", BAD_CALL),
        // Not 129: it is git's end for a call it cannot make, far more often than a hang-up.
        130..=158 => format!("was ended by signal {}", code - 128),
        _ => format!("ended with {code}"),
    }
}

fn shown(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= SHOWN {
        return line;
    }
    format!("{}…", line.chars().take(SHOWN).collect::<String>())
}

/// The program a part runs, with its arguments: past variables set for it and programs that only start another.
fn program(words: &[String]) -> Vec<String> {
    let mut rest: Vec<String> = words
        .iter()
        .skip_while(|w| scan::is_assignment(w))
        .map(|w| scan::plain(w))
        .collect();
    loop {
        let name = rest.first().map(|w| base(w)).unwrap_or_default();
        let plain_start = [
            "env", "nice", "nohup", "sudo", "stdbuf", "ionice", "builtin",
        ];
        let from = match name.as_str() {
            "command" if rest.get(1).is_some_and(|w| !w.starts_with('-')) => 1,
            n if plain_start.contains(&n) => 1,
            "timeout" => {
                let at = rest.iter().skip(1).position(|w| {
                    w.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '$')
                });
                at.map_or(1, |i| i + 2)
            }
            _ => return rest,
        };
        rest.drain(..from.min(rest.len()));
        if name != "timeout" {
            let skip = rest
                .iter()
                .take_while(|w| w.starts_with('-') || scan::is_assignment(w))
                .count();
            rest.drain(..skip);
        }
        if rest.is_empty() {
            return rest;
        }
    }
}

fn base(word: &str) -> String {
    word.rsplit('/').next().unwrap_or(word).to_string()
}

/// What a program says with an end of 1, when that is an answer and no failure.
fn answers(words: &[String]) -> Option<&'static str> {
    let p = program(words);
    let has = |w: &str| p.iter().any(|a| a == w);
    match base(p.first()?).as_str() {
        "grep" | "egrep" | "fgrep" | "zgrep" | "rg" | "ag" | "ugrep" => Some("found no line"),
        "git" if has("grep") => Some("found no line"),
        "git" if has("diff") && (has("--exit-code") || has("--quiet") || has("--no-index")) => {
            Some("found a difference")
        }
        "diff" | "cmp" | "colordiff" | "zdiff" => Some("found a difference"),
        "pgrep" | "pkill" | "killall" | "kill" => Some("found no process"),
        "which" | "type" | "hash" => Some("did not find the program"),
        "command" => Some("did not find the program"),
        "[" | "[[" | "test" | "expr" | "let" | "read" => Some("the answer is no"),
        first if first.starts_with("((") => Some("the answer is no"),
        _ => None,
    }
}

/// Whether an end of 1 is the answer of a program, also one that something else hands on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum One {
    #[default]
    Failure,
    /// With what the program says by it.
    Answer(&'static str),
    /// Whose it is cannot be told.
    Unknown,
}

/// Whether a pipe ends with the error of any of its programs (`set -o pipefail`), or with the end of the last.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Pipefail {
    #[default]
    Off,
    On,
    /// A file it read in, or a shell inside, may have set it.
    Unknown,
}

/// What the part makes of it, if anything.
fn sets_pipefail(part: &Part) -> Option<Pipefail> {
    let set = ["set", "shopt"].iter().any(|w| is(part, w));
    if set && part.words.iter().any(|w| scan::plain(w) == "pipefail") {
        let off = part.words[1..]
            .iter()
            .any(|w| w.starts_with('+') || (is(part, "shopt") && w.contains('u')));
        return Some(if off { Pipefail::Off } else { Pipefail::On });
    }
    (is(part, ".") || is(part, "source")).then_some(Pipefail::Unknown)
}

/// Is all the part does to set variables, so that its end is that of the last `$(...)` in it?
fn only_sets(part: &Part) -> bool {
    !part.words.is_empty() && part.words.iter().all(|w| scan::is_assignment(w))
}

/// The end that `return` or `exit` is given: "?" for that of the command before, else the variable's name.
fn end_given(part: &Part) -> Option<String> {
    if !is(part, "return") && !is(part, "exit") {
        return None;
    }
    let Some(word) = part.words.get(1).map(|w| scan::plain(w)) else {
        return Some("?".into());
    };
    let name = word.strip_prefix('$')?;
    Some(name.trim_matches(['{', '}']).to_string())
}

/// May the end of the part be that of another one?
fn hands_on(part: &Part) -> bool {
    end_given(part).is_some()
        || is(part, "wait")
        || is(part, "eval")
        || (only_sets(part) && (part.text.contains("$(") || part.text.contains('`')))
}

/// Does the program stop reading before its input ends, so that the one before it may be cut off?
fn stops_early(words: &[String]) -> bool {
    let p = program(words);
    let short = |flags: &str| {
        p.iter().skip(1).any(|w| {
            w.starts_with('-') && !w.starts_with("--") && w.chars().any(|c| flags.contains(c))
        })
    };
    match p.first().map(|w| base(w)).as_deref() {
        Some("head") => true,
        Some("grep" | "egrep" | "fgrep" | "rg") => {
            short("qmlL")
                || p.iter()
                    .any(|w| w == "--quiet" || w.starts_with("--max-count"))
        }
        Some("sed" | "gsed") => p.iter().skip(1).any(|w| w.contains('q')),
        Some("awk" | "gawk" | "mawk") => p.iter().any(|w| w.contains("exit")),
        _ => false,
    }
}

const SHELLS: [&str; 5] = ["sh", "bash", "dash", "zsh", "ksh"];

/// The command line that a part hands to a shell of its own (`sh -c '...'`, also through `xargs` or `timeout`), when
/// the end of that shell does not say how all of it went.
fn hidden_inside(words: &[String]) -> bool {
    let words: Vec<String> = words.iter().map(|w| scan::plain(w)).collect();
    words.iter().enumerate().any(|(i, w)| {
        if !SHELLS.contains(&base(w).as_str()) {
            return false;
        }
        let flags: Vec<&String> = words[i + 1..]
            .iter()
            .take_while(|w| w.starts_with('-') || *w == "pipefail")
            .collect();
        if !flags.iter().any(|f| f.starts_with('-') && f.contains('c')) {
            return false;
        }
        let Some(inner) = words.get(i + 1 + flags.len()) else {
            return false;
        };
        let found = scan::scan(inner);
        if found.end_says_all {
            return false;
        }
        // One that stops at the first failure by its own word, in a pipe too where it has one.
        let first = inner.trim_start();
        let set = first
            .strip_prefix("set ")
            .and_then(|r| r.split([';', '\n', '&']).next())
            .unwrap_or("");
        let mut said = flags.iter().map(|f| f.as_str()).chain(set.split(' '));
        let stops = said.any(|w| w.starts_with('-') && !w.starts_with("--") && w.contains('e'));
        let piped = found.pipes.iter().any(|p| p.programs.len() > 1);
        let pipes = set.contains("pipefail") || flags.iter().any(|f| *f == "pipefail");
        !stops || (piped && !pipes)
    })
}

impl Followed {
    /// `command`, to be run by bash (`bash`) or by another shell. What bash is to be given before it is
    /// [`Followed::before`].
    pub(super) fn new(command: &str, bash: bool) -> Followed {
        Followed::to(command, bash, "&2")
    }

    /// The same, with bash's lines sent to `to` in place of the error output.
    pub(super) fn to(command: &str, bash: bool, to: &str) -> Followed {
        let script = scan::scan(command);
        let alone = script.parts.len() < 2 && script.end_says_all;
        let why_not = if !bash {
            "this machine has no bash, whose word for the other parts is needed"
        } else if looks_at_the_shell(command, &script) {
            "it looks at the shell itself, so its parts were not followed"
        } else {
            ""
        };
        let mark = (!alone && why_not.is_empty())
            .then(|| crate::password::random_hex::<8>().ok())
            .flatten();
        let own_err = script
            .parts
            .iter()
            .any(|p| is(p, "trap") && p.words.iter().any(|w| scan::plain(w) == "ERR"));
        let asked = bash::Asked {
            own_err,
            // `set -x` may stand in the command, or in a file or a text that it reads in.
            hide: ["set", ".", "source", "eval"]
                .iter()
                .any(|w| script.parts.iter().any(|p| is(p, w))),
            returns: command.contains("return"),
        };
        let before = mark
            .as_ref()
            .and_then(|m| bash::follow(command, m, to, &asked));
        Followed {
            script,
            mark: mark.filter(|_| before.is_some()),
            before: before.unwrap_or_default(),
            own_err,
            why_not: if why_not.is_empty() {
                "its parts could not be followed"
            } else {
                why_not
            },
        }
    }

    /// What bash's lines begin with, when it is followed.
    pub(super) fn mark(&self) -> Option<&str> {
        self.mark.as_deref()
    }

    /// The same command with the mark it ran with.
    pub(super) fn marked(mut self, mark: Option<String>) -> Followed {
        self.mark = mark;
        self
    }

    /// A program with its arguments, as a workflow names it: followed when it is `bash -c COMMAND`. Gives what to run.
    pub(super) fn of_words(run: &[String]) -> (Followed, Vec<OsString>) {
        let name = run.first().map(|w| base(w)).unwrap_or_default();
        if let [_, c, command, rest @ ..] = run {
            if c == "-c" && SHELLS.contains(&name.as_str()) {
                let followed = Followed::new(command, name == "bash");
                let mut argv: Vec<OsString> = vec![(&run[0]).into(), c.into()];
                argv.push(format!("{}{command}", followed.before).into());
                argv.extend(rest.iter().map(OsString::from));
                let why_not = if name == "bash" {
                    followed.why_not
                } else {
                    "only bash can be asked how each part ended, and this names another shell"
                };
                return (
                    Followed {
                        why_not,
                        ..followed
                    },
                    argv,
                );
            }
        }
        let quoted: Vec<String> = run.iter().map(|w| agent::accounts::shell_word(w)).collect();
        (
            Followed::new(&quoted.join(" "), true),
            run.iter().map(OsString::from).collect(),
        )
    }

    /// What bash is given before the command, on the command's first line.
    pub(super) fn before(&self) -> &str {
        &self.before
    }

    /// May a program of the command have left out a part of what another printed?
    pub(super) fn leaves_out(&self) -> bool {
        const LEAVE_OUT: [&str; 12] = [
            "tail", "head", "grep", "egrep", "fgrep", "rg", "sed", "awk", "gawk", "cut", "less",
            "wc",
        ];
        self.script.parts.iter().any(|p| {
            let name = program(&p.words).first().map(|w| base(w));
            p.after_pipe && name.is_some_and(|n| LEAVE_OUT.contains(&n.as_str()))
        })
    }

    pub(super) fn sieve(&self) -> Sieve {
        Sieve::new(self.mark.as_deref())
    }

    /// How the parts ended, from the command's own end and what bash said ([`Sieve::said`]).
    pub(super) fn judge(&self, code: i32, said: &[String]) -> Ends {
        let mut run = Replay {
            script: &self.script,
            pids: HashMap::new(),
            order: Vec::new(),
            ran: HashSet::new(),
            flagged: HashSet::new(),
            heard: RefCell::default(),
            ends: Ends::default(),
            lost: false,
            loose: false,
            trap_failed: false,
            over: false,
            not_kept: false,
            own_err: self.own_err,
            told: Vec::new(),
            ran_by: HashMap::new(),
            kept: HashMap::new(),
            pipefail: Pipefail::Off,
            in_files: HashSet::new(),
            keys: HashMap::new(),
            unseen: 0,
            settled: 0,
            kills: self.script.parts.iter().any(|p| is(p, "kill")),
        };
        let written = &self.script.parts[..self.script.written];
        let last_written = written.iter().rfind(|p| p.depth == 0);
        run.ends.many = self.script.parts.len() > 1;
        run.ends.last = last_written.map_or(String::new(), |p| shown(&p.text));
        let events: Vec<Event> = said.iter().filter_map(|s| Event::read(s)).collect();
        if self.mark.is_none() || events.is_empty() {
            run.unfollowed(code, self.why_not);
            return run.ends;
        }
        let main = events[0].pid;
        for event in events {
            run.hear(event, main);
        }
        run.finish(code, main);
        run.ends
    }
}

/// Does the command read or set what being followed changes?
fn looks_at_the_shell(command: &str, script: &Script) -> bool {
    LOOKS_AT_THE_SHELL.iter().any(|w| command.contains(w))
        || script.parts.iter().any(|p| {
            let w: Vec<&str> = p.words.iter().map(String::as_str).collect();
            match w.as_slice() {
                ["set" | "trap" | "declare" | "typeset" | "shopt"] => true,
                ["set", rest @ ..] => rest
                    .iter()
                    .any(|f| f.starts_with(['-', '+']) && f.contains(['v', 'T', 'E', 'n'])),
                ["trap", rest @ ..] => rest.iter().any(|f| ["-p", "DEBUG", "RETURN"].contains(f)),
                ["declare" | "typeset", rest @ ..] => {
                    rest.iter().any(|f| f.starts_with('-') && f.contains('p'))
                }
                _ => false,
            }
        })
}

fn is(part: &Part, name: &str) -> bool {
    part.words.first().is_some_and(|w| w == name)
}

/// What is said of a group or a loop that did not begin, where its text is not known.
const UNOPENED: &str = "a group or a loop of it";

/// Is `part` the command with this key? Of a long one bash names only the beginning.
fn is_named(part: &Part, key: &str) -> bool {
    part.key == key || (key.len() >= NAMED / 2 && part.key.starts_with(key))
}

/// One line of bash's: a command is about to run (`next`), or a shell is about to end; with how what ran before ended.
#[derive(Default)]
struct Event {
    pid: u64,
    /// The command that just ended with an error that nothing in the script handles.
    failed: Option<String>,
    /// Bash names no more commands: the budget is used up.
    stops: bool,
    /// Not all that bash said was kept.
    lost: bool,
    next: Option<String>,
    /// The command's own shell began.
    starts: bool,
    /// With no next command: a function is over, and not the shell.
    returns: bool,
    /// How deep in functions.
    inside: usize,
    /// It is in a file that was read in (`. ./env.sh`): that file is one part, and answers for itself.
    in_file: bool,
    status: i32,
    each: Vec<i32>,
}

impl Event {
    fn read(line: &str) -> Option<Event> {
        let f: Vec<&str> = line.split('\u{1f}').collect();
        let numbers =
            |f: &[&str]| -> Vec<i32> { f.iter().filter_map(|n| n.parse().ok()).collect() };
        match f.as_slice() {
            ["O", ..] => Some(Event {
                stops: true,
                ..Event::default()
            }),
            [NO_MORE] => Some(Event {
                lost: true,
                ..Event::default()
            }),
            ["S", pid, ..] => Some(Event {
                pid: pid.parse().ok()?,
                starts: true,
                ..Event::default()
            }),
            ["E", pid, command, status, each @ ..] => Some(Event {
                pid: pid.parse().ok()?,
                failed: Some(command.replace('\u{1c}', "\n")),
                status: status.parse().ok()?,
                each: numbers(each),
                ..Event::default()
            }),
            [what @ ("X" | "R"), pid, status, each @ ..] => Some(Event {
                pid: pid.parse().ok()?,
                returns: *what == "R",
                status: status.parse().ok()?,
                each: numbers(each),
                ..Event::default()
            }),
            ["D", pid, inside, file, command, status, each @ ..] => Some(Event {
                pid: pid.parse().ok()?,
                next: Some(command.replace('\u{1c}', "\n")),
                inside: inside.parse().ok()?,
                in_file: !["", "environment", "main"].contains(file),
                status: status.parse().ok()?,
                each: numbers(each),
                ..Event::default()
            }),
            _ => None,
        }
    }
}

/// Its text, its part when it is a simple command, and the parts after it in its pipe.
type Program = (String, Option<usize>, Vec<usize>);

/// What is known of one shell (the command's own, or one of a group, a pipe or a substitution).
#[derive(Default)]
struct Shell {
    /// The parts it can run, but for functions' bodies.
    range: Option<(usize, usize)>,
    /// Its last part so far, and where that one stands in the order of all.
    last: Option<usize>,
    last_at: usize,
    /// The last that is in no function's body: the call, for one that is.
    called: Option<usize>,
    depth: usize,
    inside: usize,
    /// The next command is not after one whose end was not looked at yet.
    skip: bool,
    /// Bash named something, with a failure before it, that the text does not hold.
    strange: bool,
    /// Its end was named by a trap's command, in place of a line of its own.
    ending: Option<(i32, Vec<i32>)>,
    over: Option<(i32, Vec<i32>)>,
    /// Something ended with an error that no program gave: a group or a loop whose file could not be opened.
    unopened: bool,
    /// The last command is over, and a trap runs a function under its name.
    in_trap: bool,
    /// It began inside a function, where a shell may not say how it ended.
    in_function: bool,
    /// How many commands in a row the text does not hold.
    unfound: usize,
    /// How often bash named the last command again: a trap's commands go under that name, and so does ours for `ERR`.
    again: usize,
    /// What failed since would be in a trap, if no other command comes any more.
    maybe_trap: bool,
    /// The last that is no condition and no head of a loop: what gives a loop its end.
    did: Option<usize>,
    /// Whose an end of 1 of that one was, once another part came after it.
    did_whose: One,
    /// How many parts it began, and how many programs ended last: more than one were a pipe.
    begun: usize,
    ended: usize,
    /// A function inside is over, and no part was begun since, nor its end told of.
    back: bool,
    /// What bash's `ERR` trap told of last, and how many commands had begun then.
    failed: Option<(String, usize, usize)>,
    /// A group in brackets that nothing in it ran of, as its file could not be opened.
    group: Option<String>,
    /// How many parts all shells had begun when this one began, and how deep in functions that was.
    from: usize,
    began_inside: usize,
    /// The last part that is no deeper in functions than that.
    outer: Option<usize>,
    /// Whose an end of 1 was: the one before its last part, the one that its last part, an `eval`, ran, and its own.
    before: One,
    evaled: One,
    whose: One,
    /// The last command that the text does not hold, and whose an end of 1 of it is.
    unwritten_text: String,
    unwritten: One,
    /// It was named twice, and the `ERR` trap, which would say why, was not heard of yet.
    twice: bool,
    pipefail: Pipefail,
    /// What the `ERR` trap named when a pipe's last program ended with 0: how the others ended is in the next line.
    piped_command: Option<String>,
    /// Whose the end of 1 is that a program before the last gave the pipe that ran last here.
    piped: Option<One>,
    /// That program, whatever it ended with.
    piped_by: Program,
}

/// What bash's `ERR` trap told of, which nothing explains yet ([`Replay::failed`]).
struct Told {
    pid: u64,
    command: String,
    status: i32,
    /// No program gave that end: a loop or a group whose file could not be opened.
    no_program: bool,
    /// The last part of its shell then, and how many that shell had begun.
    own: Option<usize>,
    begun: usize,
    /// Whether it is an answer that was handed on cannot be told.
    unknown: bool,
}

struct Replay<'a> {
    script: &'a Script,
    pids: HashMap<u64, Shell>,
    /// The parts in the order they were begun.
    order: Vec<usize>,
    ran: HashSet<usize>,
    flagged: HashSet<(String, i32)>,
    /// The pipes whose programs' ends were heard, by their first and last part.
    heard: RefCell<HashSet<(usize, usize)>>,
    ends: Ends,
    /// Something failed that the text does not hold.
    lost: bool,
    /// It ran commands that are not in its text (`eval "$x"`), more than one after another.
    loose: bool,
    /// What a trap of the command's ran ended with an error.
    trap_failed: bool,
    /// Bash names no more commands, and only says what failed.
    over: bool,
    /// Not all that bash said was kept.
    not_kept: bool,
    own_err: bool,
    /// What bash said failed, but for what the rules here explain.
    told: Vec<Told>,
    /// The shell that ran each part last.
    ran_by: HashMap<usize, u64>,
    /// Whose the end of 1 is that a variable keeps (`rc=$?`).
    kept: HashMap<String, One>,
    /// What a new shell begins with.
    pipefail: Pipefail,
    /// The shells that run a file they read in: it is one part, whose own end counts.
    in_files: HashSet<u64>,
    /// The keys of what bash named so far.
    keys: HashMap<String, String>,
    unseen: usize,
    settled: usize,
    kills: bool,
}

impl Replay<'_> {
    fn unfollowed(&mut self, code: i32, why: &str) {
        let parts = &self.script.parts;
        if let [part] = parts.as_slice() {
            self.ran.insert(0);
            if code != 0 {
                self.end_of_all(Some(0), part.text.clone(), code);
            }
            self.inside_shells();
            return;
        }
        if code != 0 {
            let last = self.ends.last.clone();
            if self.script.end_says_all || parts.is_empty() {
                // Which of them it was is not known.
                self.ends.last = String::new();
            } else {
                self.ends.failed.push(Failed {
                    text: last,
                    code,
                    cut_by: None,
                });
            }
            return;
        }
        self.ran.extend(0..parts.len());
        self.inside_shells();
        if !self.script.end_says_all {
            self.ends.only_last = true;
            self.ends.unjudged = Some(why.to_string());
        }
    }

    /// The part bash names, going on from `after`: the next with that name, else the one a loop came back to.
    fn find(&self, key: &str, after: Option<usize>, event: &Event) -> Option<usize> {
        let parts = &self.script.parts;
        let from = after.map_or(0, |a| a + 1);
        let range = self.pids.get(&event.pid).and_then(|s| s.range);
        let can = |i: &usize| {
            let part = &parts[*i];
            // Bash names a function once more as it goes into it.
            let there = if event.inside > 0 {
                part.body
            } else {
                !part.body
            };
            let within = range.is_none_or(|(a, b)| part.body || (a..=b).contains(i));
            is_named(part, key) && there && within
        };
        if after.is_none() || !self.pids.contains_key(&event.pid) {
            // Two shells that began at the same time with the same words are two places in the text.
            if let Some(i) = (from..parts.len()).find(|i| can(i) && !self.ran.contains(i)) {
                return Some(i);
            }
        }
        (from..parts.len())
            .find(can)
            .or_else(|| (0..from).rev().find(can))
    }

    /// The part with this key that was begun as a program of a pipe a moment ago, in the shell the pipe stands in.
    fn piped_call(&self, key: &str) -> Option<usize> {
        let parts = &self.script.parts;
        let at = self.order.iter().rposition(|i| is_named(&parts[*i], key))?;
        let call = self.order[at];
        let mut pipes = self.script.pipes.iter().filter(|p| p.programs.len() > 1);
        let piped = pipes.any(|p| p.programs.iter().any(|(_, a, b)| (*a, *b) == (call, call)));
        // Not one of a substitution that is over: what this stands in was begun again since.
        let since = self.order[at..].iter();
        (piped && since.copied().all(|i| parts[i].depth >= parts[call].depth)).then_some(call)
    }

    fn hear(&mut self, event: Event, main: u64) {
        if event.stops || event.lost {
            self.over |= event.stops;
            self.not_kept |= event.lost;
            return;
        }
        if event.in_file {
            self.in_files.insert(event.pid);
            return;
        }
        if let Some(command) = &event.failed {
            return self.failed(command, &event);
        }
        self.in_files.remove(&event.pid);
        let mut event = event;
        // `return $?` and `exit 3` leave `PIPESTATUS` as it was.
        let last = self.pids.get(&event.pid).and_then(|s| s.last);
        if last.is_some_and(|l| {
            ["return", "exit"]
                .iter()
                .any(|w| is(&self.script.parts[l], w))
        }) {
            event.each = vec![event.status];
        }
        self.settle_pipe(&event);
        if let Some(shell) = self.pids.get_mut(&event.pid) {
            shell.ended = event.each.len();
            shell.back |= event.returns;
            // The program ended with an error and `$?` is 0: a `!` before what it is in turned that end round.
            let (ended, begun) = (event.each.last().copied().unwrap_or(0), shell.begun);
            if event.status == 0 && ended != 0 && self.script.parts.iter().any(|p| p.turned) {
                self.told
                    .retain(|t| t.pid != event.pid || t.begun != begun || t.status != ended);
            }
        }
        if event.starts {
            self.pids.entry(event.pid).or_default();
            return;
        }
        if event.next.is_none() {
            if let Some(shell) = self.pids.get_mut(&event.pid) {
                shell.strange = false;
            }
        }
        let Some(command) = &event.next else {
            if event.returns {
                if let Some(shell) = self.pids.get_mut(&event.pid) {
                    if !shell.in_trap {
                        shell.ending = None;
                    }
                    // The pipe a function ends with, which its own end does not tell of.
                    self.look(&event, None, false, false);
                    let shell = self.pids.entry(event.pid).or_default();
                    // What the function ended with counts, also when nothing in it had a name.
                    (shell.inside, shell.skip) = (0, false);
                }
            } else if self.pids.contains_key(&event.pid) {
                let whose = self.whose_before(&event, None);
                let shell = self.pids.get_mut(&event.pid).expect("it is there");
                shell.over = Some((event.status, event.each.clone()));
                (shell.ending, shell.whose) = (None, whose);
                self.shell_over(event.pid, event.status, &event.each, event.pid == main);
            }
            return;
        };
        if !self.keys.contains_key(command) {
            self.keys.insert(command.clone(), scan::key_said(command));
        }
        let key = self.keys[command].clone();
        let new = !self.pids.contains_key(&event.pid);
        let parts = &self.script.parts;
        let before = self
            .pids
            .get(&event.pid)
            .map_or(self.order.last().copied(), |s| s.last);
        let mut found = self.find(&key, before, &event);
        if found.is_none() && event.inside == 0 {
            // It began with words that stand in two places, and the other one is meant.
            if let Some(shell) = self.pids.get_mut(&event.pid).filter(|s| s.range.is_some()) {
                let range = shell.range.take();
                found = self.find(&key, before, &event);
                // Named at its end, what it is in is not another place where it could be.
                let shell = self.pids.get_mut(&event.pid).expect("it has a range");
                if found.is_none_or(|f| parts[f].depth < shell.depth) {
                    shell.range = range;
                }
            }
        }
        // A function that is a program of a pipe: its shell begins with the call, which the shell around it named just
        // before, and that tells it from the same call elsewhere.
        let call = Some(event.inside)
            .filter(|inside| new && *inside > 0)
            .and_then(|_| self.piped_call(&key));
        found = call.or(found);
        let from = self.order.len();
        let shell = self.pids.entry(event.pid).or_insert_with(|| Shell {
            from,
            pipefail: self.pipefail,
            began_inside: event.inside - usize::from(call.is_some()),
            ..Shell::default()
        });
        let deeper = event.inside > shell.inside;
        if deeper && found.is_none() {
            // Bash names a function a second time as it goes into it.
            shell.inside = event.inside;
            // Named again before that, the command was over: it is a trap that goes into a function.
            shell.in_trap |= self.script.traps && shell.again > 0;
            if !new {
                shell.skip = true;
                return;
            }
            shell.began_inside = event.inside - 1;
            found = (0..parts.len()).find(|i| is_named(&parts[*i], &key));
        }
        self.lost |= std::mem::take(&mut shell.strange);
        let again = shell.last.is_some_and(|l| is_named(&parts[l], &key))
            && found.is_none_or(|f| Some(f) <= shell.last);
        // The body of a function it calls is written elsewhere, and so at a depth of its own.
        let called = event.inside > shell.began_inside;
        let outside = !new && !called && found.is_some_and(|f| parts[f].depth < shell.depth);
        // It names a group in brackets as the last command, once that is over.
        let bare = command.trim_start_matches(['!', ' ']);
        let group =
            (bare.starts_with('(') && !bare.starts_with("((")) || command.contains("_workroom");
        if again || outside || group {
            // A trap at the end of a shell or of a function runs under the name of the last command.
            shell.again += usize::from(again);
            shell.ending.get_or_insert((event.status, event.each));
            return;
        }
        shell.inside = event.inside;
        shell.ending = None;
        self.loose |= std::mem::take(&mut shell.twice);
        let Some(at) = found else {
            shell.skip = false;
            // Made by `eval`, say. In a pipe or before a `&&` nobody is told how it ended.
            let read = scan::scan(command);
            let quiet = ["export", "echo", "local", "alias", "unset"];
            let does = read.parts.first().is_some_and(|p| {
                !quiet.iter().any(|w| is(p, w)) && !p.words.iter().all(|w| scan::is_assignment(w))
            });
            if shell.unfound > 0 && event.status != 0 && shell.unwritten_text == *command {
                // Bash names one that failed again for the `ERR` trap, whose line comes next then.
                shell.twice = true;
            } else {
                shell.unfound += usize::from(does && !command.starts_with("(("));
                self.loose |= shell.unfound > 1;
            }
            shell.unwritten_text.clone_from(command);
            let says = read.parts.first().and_then(|p| answers(&p.words));
            shell.unwritten = says.map_or(One::Failure, One::Answer);
            // The parts of `for ((...))` are named one by one; they are no programs.
            if !command.starts_with("((") {
                // Named at the end of a shell, it is none of its commands: known when the next line comes.
                let answered = shell.twice
                    && matches!(shell.unwritten, One::Answer(_))
                    && (event.status, event.each.as_slice()) == (1, &[1]);
                shell.strange =
                    !answered && (event.status != 0 || event.each.iter().any(|c| *c != 0));
            }
            return;
        };
        let part = &parts[at];
        let ranges = self.script.shells.iter().copied();
        let range = ranges
            .filter(|(a, b)| event.pid != main && (*a..=*b).contains(&at))
            .min_by_key(|(a, b)| b - a);
        let forward = new || before.is_none_or(|b| at > b);
        // A group in brackets that is the first thing in a loop's body ran since: its end is not looked at yet.
        let ran_since = shell.last.is_some_and(|l| {
            let since = self.order.iter().skip(shell.last_at + 1);
            parts[l].head
                && since
                    .copied()
                    .any(|o| o > l && o < at && !parts[o].background)
        });
        let looked = if new {
            part.after_pipe || part.apart || before.is_some_and(|b| parts[b].head)
        } else {
            (shell.skip && !ran_since) || deeper || (part.after_pipe && forward)
        };
        if new {
            shell.depth = part.depth;
            // A function called as a program of a pipe has a shell too.
            shell.range = if event.inside > 0 {
                Some((at, at))
            } else {
                range
            };
        }
        // The ends that such a shell begins with are those of what ran before the pipe.
        shell.skip = part.head || call.is_some();
        if !looked {
            // In a shell just begun, `$?` may still be that of a condition that is over.
            let over = new && before.is_some_and(|b| parts[b].condition && !part.condition);
            let handled = over || (part.handles && forward);
            self.look(&event, Some(at), forward, !handled);
        }
        let whose = if new {
            One::Failure
        } else {
            self.whose_before(&event, forward.then_some(at))
        };
        for name in part.words.iter().filter_map(|w| {
            let (name, value) = w.split_once('=')?;
            (scan::plain(value) == "$?").then_some(name)
        }) {
            self.kept.insert(name.to_string(), whose);
        }
        self.ran_by.insert(at, event.pid);
        let begun = self.pids[&event.pid].begun;
        if self.looks_at(part, "$?") {
            // It goes by the end that bash just told of.
            self.told
                .retain(|t| t.pid != event.pid || t.begun != begun || t.status != event.status);
        }
        let shell = self.pids.get_mut(&event.pid).expect("made above");
        // Bash names an `eval` again once what it runs is over.
        let ran_some = shell.unfound > 0
            || shell
                .last
                .is_some_and(|l| l >= self.script.written && l != at);
        shell.evaled = if is(part, "eval") && ran_some {
            whose
        } else {
            One::Failure
        };
        shell.before = whose;
        if shell.did.is_some() && shell.did == shell.last {
            shell.did_whose = whose;
        }
        (shell.begun, shell.back, shell.group) = (begun + 1, false, None);
        (shell.unopened, shell.unfound, shell.piped) = (false, 0, None);
        if let Some(set) = sets_pipefail(part) {
            shell.pipefail = set;
            self.pipefail = if event.pid == main {
                set
            } else {
                Pipefail::Unknown
            };
        }
        (shell.again, shell.maybe_trap, shell.in_trap) = (0, false, false);
        if !part.head && !part.condition {
            shell.did = Some(at);
        }
        shell.in_function |= new && event.inside > 0;
        (shell.last, shell.last_at) = (Some(at), self.order.len());
        if !part.body {
            shell.called = Some(at);
        }
        if event.inside <= shell.began_inside {
            shell.outer = Some(at);
        }
        self.order.push(at);
        self.ran.insert(at);
        self.unseen += usize::from(part.unseen);
        if is(part, "wait") {
            self.settled += usize::from(part.words.len() == 2);
        } else if is(part, "kill") {
            let named = part.words[1..].iter().filter(|w| !w.starts_with('-'));
            self.settled += named
                .map(|w| if w.contains("jobs") { 1 << 20 } else { 1 })
                .sum::<usize>();
        }
    }

    /// Bash said that `command` ended with an error that nothing handles. While every command is named, how each ended
    /// is read from that. What this tells of is kept ([`Replay::told`]) unless it is an answer, a pipe, whose programs
    /// are judged each, or was told already: a run that nothing else finds a failure in has not passed then.
    fn failed(&mut self, command: &str, event: &Event) {
        if self.in_files.contains(&event.pid) {
            return;
        }
        let mut no_program = event.each.last() == Some(&0);
        let mut back = false;
        if self.over && no_program && self.ended_by(event).is_some() {
            return self.failed_pipe(command, event);
        }
        if let Some(shell) = self.pids.get_mut(&event.pid) {
            // Told of twice with no command between and no function that ended: the second is a loop's or a group's
            // whose file is not there, under the name and with the end of the program before it.
            let told = (command.to_string(), shell.begun, shell.unfound);
            let group = command.starts_with('(');
            let again = !shell.back && !group && !self.over && shell.failed.as_ref() == Some(&told);
            let piped = no_program && !again && !self.over && shell.pipefail != Pipefail::Off;
            no_program |= again;
            shell.failed = Some(told);
            back = std::mem::take(&mut shell.back);
            if shell.in_trap {
                self.trap_failed = true;
                return;
            }
            if piped {
                shell.piped_command = Some(command.to_string());
                return;
            }
            // Bash names it once more for our own `ERR` trap, which is the first time when it is none of a trap's.
            shell.maybe_trap |= self.script.traps && shell.again > 1;
            shell.unopened |= no_program;
            shell.twice = false;
        }
        if !self.over {
            return self.tell(command, event, no_program, back);
        }
        if no_program {
            return self.flag(UNOPENED.into(), None, Vec::new(), event.status);
        }
        let key = scan::key_said(command);
        let parts = &self.script.parts;
        let at = (0..parts.len()).find(|i| is_named(&parts[*i], &key));
        let next = at.and_then(|a| parts.get(a + 1));
        let mut pipes = self.script.pipes.iter();
        let ends_pipe = pipes.any(|p| p.programs.len() > 1 && Some(p.span().1) == at);
        let of_call = event.each.len() == 1 && ends_pipe && self.pipefail != Pipefail::Off;
        if of_call || (event.status == 1 && at.is_some_and(|a| hands_on(&parts[a]))) {
            // Whose end that was is not named any more; a failure inside was told of by itself.
            self.lost = true;
        } else if !next.is_some_and(|n| self.looks_at(n, "$?")) {
            let text = at.map_or(command.to_string(), |a| parts[a].text.clone());
            self.flag(text, at, Vec::new(), event.status);
        }
    }

    /// Which program of a pipe before its last gave the pipe the end that `event` tells of, as `pipefail` does.
    fn ended_by(&self, event: &Event) -> Option<usize> {
        let shell = self.pids.get(&event.pid)?;
        if shell.pipefail == Pipefail::Off || event.each.last() != Some(&0) {
            return None;
        }
        let last = event.each.iter().rposition(|c| *c != 0)?;
        (event.each[last] == event.status).then_some(last)
    }

    /// The line after what the `ERR` trap told of a pipe whose last program ended with 0, or after any other.
    fn settle_pipe(&mut self, event: &Event) {
        let Some(shell) = self.pids.get_mut(&event.pid) else {
            return;
        };
        let (told, sure) = (shell.piped_command.take(), shell.pipefail == Pipefail::On);
        let Some(by) = self.ended_by(event) else {
            if let Some(command) = told {
                // No program of a pipe gave that end.
                self.pids.entry(event.pid).or_default().unopened = true;
                self.tell(&command, event, true, false);
            }
            return;
        };
        let whose = if sure {
            self.whose_before(event, None)
        } else {
            One::Unknown
        };
        let program = self.who(event.pid, None, event.each.len(), by);
        let shell = self.pids.entry(event.pid).or_default();
        (shell.piped, shell.piped_by) = (Some(whose), program);
        // One that ended as nobody read on (141) is judged with its pipe too, and is no failure.
        let explained = event.status == 141 || matches!(whose, One::Answer(_));
        if let Some(command) = told.filter(|_| !explained) {
            // Its programs are judged each: what comes of that names the one that failed.
            self.told.push(Told {
                pid: event.pid,
                command,
                status: event.status,
                no_program: false,
                own: shell.last,
                begun: shell.begun,
                unknown: true,
            });
        }
    }

    /// The same once bash names no more commands: `command` is the last program of the pipe.
    fn failed_pipe(&mut self, command: &str, event: &Event) {
        let parts = &self.script.parts;
        let at = self.named(command);
        let mut pipes = self.script.pipes.iter();
        let pipe = pipes
            .find(|p| p.programs.len() == event.each.len() && at.is_some_and(|a| p.span().1 == a));
        let sure = self.pids[&event.pid].pipefail == Pipefail::On;
        let Some(pipe) = pipe.filter(|_| sure) else {
            self.lost = true;
            return;
        };
        for (i, ((text, first, last), code)) in pipe.programs.iter().zip(&event.each).enumerate() {
            let simple = first == last && parts[*first].text == *text;
            if *code == 0 || (simple && *code == 1 && answers(&parts[*first].words).is_some()) {
                continue;
            }
            if simple && !(*code == 1 && hands_on(&parts[*first])) {
                let later = pipe.programs[i + 1..].iter().map(|p| p.1).collect();
                self.flag(text.clone(), Some(*first), later, *code);
            } else {
                self.lost = true;
            }
        }
    }

    /// A pipe's end stands under the name of its last program: this gives the one that it came from.
    fn behind_pipe(&self, program: Program) -> Program {
        let part = program.1;
        let shell = part.and_then(|p| self.pids.get(self.ran_by.get(&p)?));
        match shell.filter(|s| s.piped.is_some() && s.last == part) {
            Some(shell) if !shell.piped_by.0.is_empty() => shell.piped_by.clone(),
            _ => program,
        }
    }

    /// Whose the end is that `event` tells of, when it is 1: what ran before the part `next`, or before the end.
    fn whose_before(&self, event: &Event, next: Option<usize>) -> One {
        let count = event.each.len();
        let by = self.ended_by(event);
        let Some(i) = by.or(count.checked_sub(1)).filter(|_| event.status == 1) else {
            return One::Failure;
        };
        let (text, part, _) = self.who(event.pid, next, count, i);
        match (by, part) {
            (None, _) => self.whose_of(event, part),
            (Some(_), Some(p)) => self.whose(p),
            (Some(_), None) => {
                let says = self.answered_inside(&text, None);
                says.map_or(One::Unknown, One::Answer)
            }
        }
    }

    /// The same, where `part` is known to be what ended.
    fn whose_of(&self, event: &Event, part: Option<usize>) -> One {
        if event.status != 1 || event.each.last() != Some(&1) {
            return One::Failure;
        }
        let shell = self.pids.get(&event.pid);
        match shell.filter(|s| s.unfound > 0 && event.each.len() == 1) {
            Some(shell) => shell.unwritten,
            None => part.map_or(One::Failure, |p| self.whose(p)),
        }
    }

    /// Whose the end of 1 is that the part `p` just ended with: its own, or that of what it hands on.
    fn whose(&self, p: usize) -> One {
        let parts = &self.script.parts;
        if let Some(says) = answers(&parts[p].words) {
            return One::Answer(says);
        }
        let Some((pid, shell)) = self
            .ran_by
            .get(&p)
            .and_then(|q| Some((q, self.pids.get(q)?)))
        else {
            return One::Failure;
        };
        // The end of a function is that of the last command in it.
        let p = match shell.last {
            Some(last) if [Some(last), shell.called, shell.outer].contains(&Some(p)) => last,
            _ => return One::Failure,
        };
        let part = &parts[p];
        if let Some(whose) = shell.piped {
            whose
        } else if let Some(says) = answers(&part.words) {
            One::Answer(says)
        } else if let Some(from) = end_given(part) {
            match from.as_str() {
                "?" => shell.before,
                name => self.kept.get(name).copied().unwrap_or_default(),
            }
        } else if is(part, "eval") && shell.unfound > 0 {
            // Bash named what it ran, and nothing since.
            shell.unwritten
        } else if is(part, "eval") {
            shell.evaled
        } else if is(part, "wait") {
            self.waited_for(p)
        } else if only_sets(part) {
            self.substituted(p, *pid, shell)
        } else {
            One::Failure
        }
    }

    /// Of a part that sets a variable to `$(...)`: the shell of the last of these gave the end.
    fn substituted(&self, p: usize, pid: u64, around: &Shell) -> One {
        let parts = &self.script.parts;
        let place = |s: &Shell| s.outer.or(s.last);
        let inside = self.pids.iter().filter(|(q, s)| {
            let deeper = |l: usize| l > p && parts[l].depth == parts[p].depth + 1;
            **q != pid && s.from > around.last_at && place(s).is_some_and(deeper)
        });
        let Some((_, shell)) = inside.max_by_key(|(_, s)| (place(s), s.from)) else {
            return One::Failure;
        };
        // A file that is not there ends it with 1 too, and nothing names that one.
        let text = &parts[p].text;
        let reads = text.split("$(").any(|t| t.trim_start().starts_with('<'));
        match (&shell.over, &shell.ending) {
            _ if reads => One::Unknown,
            (Some((1, _)), _) => shell.whose,
            (None, None | Some((1, _))) if shell.unfound > 0 => shell.unwritten,
            (None, None | Some((1, _))) => shell.last.map_or(One::Unknown, |l| self.whose(l)),
            _ => One::Failure,
        }
    }

    /// Of `wait $!` or `wait $job`: what was put in the background before the `$!`. Where that is not known, all that
    /// was put there counts.
    fn waited_for(&self, wait: usize) -> One {
        let parts = &self.script.parts;
        let given: Vec<String> = parts[wait].words[1..]
            .iter()
            .map(|w| scan::plain(w))
            .collect();
        let before = match given.as_slice() {
            [w] if w == "$!" => Some(wait),
            [w] if w.starts_with('$') => {
                let kept = format!("{}=$!", w[1..].trim_matches(['{', '}']));
                let sets = |p: &Part| p.words.iter().any(|w| scan::plain(w) == kept);
                let mut set = (0..parts.len()).filter(|i| sets(&parts[*i]));
                // Set in two places, it may be either job.
                set.next().filter(|_| set.next().is_none())
            }
            _ => None,
        };
        // Each job, by the last part of it that ran.
        let mut jobs: HashMap<(usize, usize), usize> = HashMap::new();
        let put = |i: &usize| parts[*i].background && self.ran.contains(i);
        for i in (0..parts.len()).filter(put) {
            let holds = |(a, b): &(usize, usize)| {
                (*a..=*b).contains(&i)
                    && !(*a..=*b).contains(&wait)
                    && parts[*a..=*b].iter().all(|p| p.background)
            };
            let shells = self.script.shells.iter().copied().filter(holds);
            let pipes = self.script.pipes.iter().map(scan::Pipe::span).filter(holds);
            let job = shells.chain(pipes).max_by_key(|(a, b)| b - a);
            jobs.insert(job.unwrap_or((i, i)), i);
        }
        let mut jobs: Vec<_> = jobs.into_iter().collect();
        jobs.sort_unstable();
        if let Some(before) = before {
            jobs.retain(|((_, last), _)| *last < before);
            jobs.drain(..jobs.len().saturating_sub(1));
        }
        let whose: Vec<One> = jobs
            .iter()
            .map(|(job, last)| self.job(*job, *last))
            .collect();
        match whose.as_slice() {
            [] => One::Unknown,
            [first, rest @ ..] if rest.iter().all(|w| w == first) => *first,
            all if all.contains(&One::Failure) || all.contains(&One::Unknown) => One::Unknown,
            all => all[0],
        }
    }

    /// Whose the end of 1 is of a job in the background, whose last part is `last`.
    fn job(&self, (from, to): (usize, usize), last: usize) -> One {
        let parts = &self.script.parts;
        let holds = |s: &&Shell| {
            s.range.is_some_and(|(a, b)| from <= a && b <= to)
                && s.called
                    .or(s.last)
                    .is_some_and(|l| (from..=to).contains(&l))
        };
        let ended = |s: &&Shell| matches!(s.over, Some((1, _)));
        let mut shells = self.pids.values().filter(holds).filter(ended);
        if let Some(shell) = shells.next() {
            return if shells.all(|s| s.whose == shell.whose) {
                shell.whose
            } else {
                One::Unknown
            };
        }
        if let Some(says) = answers(&parts[last].words) {
            return One::Answer(says);
        }
        // A function: what ran in it is not told apart from other calls of it.
        let name = parts[last].words.first();
        let makes = parts.iter().any(|p| p.body) && name.is_some_and(|n| !n.contains('/'));
        if makes || hands_on(&parts[last]) {
            One::Unknown
        } else {
            One::Failure
        }
    }

    /// The part that bash names as `command`.
    fn named(&self, command: &str) -> Option<usize> {
        let key = scan::key_said(command);
        let parts = &self.script.parts;
        (0..parts.len()).find(|i| is_named(&parts[*i], &key))
    }

    /// Keep it, unless it is explained already. `back`: a function just ended.
    fn tell(&mut self, command: &str, event: &Event, no_program: bool, back: bool) {
        let parts = &self.script.parts;
        let shell = self.pids.get(&event.pid);
        let ended = shell.map_or(1, |s| s.ended);
        let own = shell.and_then(|s| s.last);
        let begun = shell.map_or(0, |s| s.begun);
        // What a pipe in a function ended with, as nobody read on, is judged with that pipe.
        let cut = event.status == 141 && shell.is_some_and(|s| s.piped.is_some());
        if ended > 1 || cut {
            return;
        }
        // Of a file that is not there, bash tells under the name of the command before. `[[ ]]` and `(( ))` are no
        // programs either.
        let asks = |p: usize| {
            let first = parts[p].words.first();
            first.is_some_and(|w| w == "[[" || w.starts_with("(("))
                && self.never_began(own).is_none()
        };
        let one = event.status == 1;
        let answered =
            |p: usize| one && answers(&parts[p].words).is_some() && (!no_program || asks(p));
        let mut whose = if no_program {
            One::Failure
        } else {
            self.whose_of(event, own)
        };
        if command.starts_with('(') && !command.starts_with("((") {
            // What ran last since the part before the group gave the group its end.
            let since = shell
                .filter(|s| s.last.is_some())
                .map_or(0, |s| s.last_at + 1);
            match self.order[since..].last() {
                None => {
                    let shell = self.pids.entry(event.pid).or_default();
                    shell.group = Some(command.to_string());
                }
                Some(last) => whose = self.whose_of(event, Some(*last)),
            }
        } else if self.named(command).is_some_and(answered) {
            return;
        }
        if matches!(whose, One::Answer(_)) {
            return;
        }
        // A function's end is that of the last part in it, which bash told of just before.
        let same = |t: &Told| t.pid == event.pid && t.begun == begun && t.status == event.status;
        if back && self.told.last().is_some_and(same) {
            return;
        }
        self.told.push(Told {
            pid: event.pid,
            command: command.to_string(),
            status: event.status,
            no_program,
            own,
            begun,
            unknown: whose == One::Unknown,
        });
    }

    /// Nothing else says that a part failed: what bash told of is named where it can be, and else not known.
    fn use_told(&mut self, main: u64) {
        let mut seen = HashSet::new();
        for t in std::mem::take(&mut self.told) {
            let shell = &self.pids[&t.pid];
            // Its end is that of the shell it stands in, which counts where that shell stands.
            let ends_shell = t.pid != main
                && shell.begun == t.begun
                && shell.last.is_some_and(|l| {
                    let p = &self.script.parts[l];
                    !p.end_lost && !p.background
                });
            if ends_shell || shell.maybe_trap || !seen.insert((t.command.clone(), t.no_program)) {
                continue;
            }
            if t.unknown {
                self.lost = true;
                continue;
            }
            if t.no_program {
                match self.never_began(t.own) {
                    Some(text) => self.flag(text, None, Vec::new(), t.status),
                    None => self.lost = true,
                }
                continue;
            }
            match self.named(&t.command) {
                Some(at) if self.script.parts[at].words.is_empty() || !self.is_call(at) => {
                    let text = self.script.parts[at].text.clone();
                    self.flag(text, Some(at), Vec::new(), t.status);
                }
                _ if t.command.starts_with('(') => {
                    self.flag(t.command, None, Vec::new(), t.status);
                }
                _ => self.lost = true,
            }
        }
    }

    /// Is the part the call of a function, whose end is that of something in it?
    fn is_call(&self, at: usize) -> bool {
        let shells = self.pids.values();
        self.script.parts.iter().any(|p| p.body)
            && shells
                .into_iter()
                .any(|s| s.called == Some(at) && s.did != Some(at))
    }

    /// The loop or the group that bash told of after the part `own`: the one right after it, or else the first that
    /// never ran.
    fn never_began(&self, own: Option<usize>) -> Option<String> {
        let parts = &self.script.parts;
        let alone = self.script.pipes.iter().filter(|p| p.programs.len() == 1);
        let groups: Vec<_> = alone
            .map(|p| &p.programs[0])
            .filter(|(text, first, last)| last > first || text.starts_with(['{', '(']))
            .collect();
        let next = own.map_or(0, |o| o + 1);
        let right_after = own
            .filter(|o| !parts[*o].body && parts[*o].head)
            .and_then(|_| groups.iter().find(|(_, first, _)| *first == next));
        let never = || {
            groups
                .iter()
                .filter(|(_, first, _)| !self.ran.contains(first))
                .find(|(_, first, _)| *first >= next || parts[*first].body)
        };
        right_after.or_else(never).map(|(text, _, _)| text.clone())
    }

    /// The group or the loop after `own` and before `next` that did not begin.
    fn unopened(&self, own: Option<usize>, next: Option<usize>) -> String {
        let from = own.map_or(0, |o| o + 1);
        let alone = self.script.pipes.iter().filter(|p| p.programs.len() == 1);
        let mut found = alone.map(|p| &p.programs[0]).filter(|(text, first, last)| {
            (last > first || text.starts_with(['{', '(']))
                && *first >= from
                && next.is_none_or(|n| *last < n)
                && !self.ran.contains(first)
        });
        found
            .next()
            .map_or(UNOPENED.to_string(), |(text, _, _)| text.clone())
    }

    /// What ran before `at` (or before the end of the shell) in the shell of `event` ended so.
    fn look(&mut self, event: &Event, at: Option<usize>, forward: bool, last_counts: bool) {
        let parts = &self.script.parts;
        let next = at.map(|a| &parts[a]);
        let looks = |what: &str| next.is_some_and(|n| self.looks_at(n, what));
        let (count, status) = (event.each.len(), event.status);
        let (by_pipe, by_end) = (looks("PIPESTATUS"), looks("$?"));
        if count > 1 {
            self.who(event.pid, at.filter(|_| forward), count, 0);
        }
        // Else the part before the group would be named for it.
        let shell = self.pids.get_mut(&event.pid);
        if let Some(group) = shell.and_then(|s| s.group.take()) {
            if count == 1 && !by_end {
                self.flag(group, None, Vec::new(), status);
            }
            return;
        }
        // An end that no program gave: bash says whether something handles it.
        let shell = self.pids.get(&event.pid);
        let piped = shell.is_some_and(|s| s.pipefail == Pipefail::On && !s.unopened)
            && self.ended_by(event).is_some();
        if status != 0 && event.each.last() == Some(&0) && last_counts && !by_end && !piped {
            let own = shell.and_then(|s| s.last);
            let from = own.unwrap_or(0);
            let between = from..at.map_or(parts.len(), |a| a.max(from));
            if shell.is_some_and(|s| s.unopened) {
                let text = self.unopened(own, at);
                self.flag(text, None, Vec::new(), status);
            } else if !parts[between].iter().any(|p| p.turned) {
                self.lost = true;
            }
        }
        let new = next.is_some() && self.pids.get(&event.pid).is_none_or(|s| s.last.is_none());
        for (i, code) in event.each.clone().into_iter().enumerate() {
            let last = i + 1 == count;
            let looked = by_pipe || (last && (!last_counts || by_end));
            if code == 0 || looked {
                continue;
            }
            let (text, part, later) = self.who(event.pid, at.filter(|_| forward), count, i);
            if last && status == 0 {
                // What a condition said, or what `!` turned round. Else something with no program of its own came
                // between, such as a function's text, and `$?` is that one's.
                let shell = self.pids.get(&event.pid);
                let called = shell.and_then(|s| s.called);
                let mut both = part.iter().chain(&called).map(|p| &self.script.parts[*p]);
                if part.is_none() || both.any(|p| p.condition || p.turned) {
                    continue;
                }
            }
            // A shell just begun, in a loop: the shell around it told of what ran before.
            if new && text.is_empty() {
                continue;
            }
            if last {
                match self.whose_of(event, part) {
                    One::Answer(_) => continue,
                    One::Unknown => {
                        self.lost = true;
                        continue;
                    }
                    One::Failure => {}
                }
            }
            let (text, part, later) = if count == 1 {
                self.behind_pipe((text, part, later))
            } else {
                (text, part, later)
            };
            self.flag(text, part, later, code);
        }
    }

    /// Does `next` itself look at how the command before it ended, to go on by it?
    fn looks_at(&self, next: &Part, what: &str) -> bool {
        if !next.text.contains(what) {
            return false;
        }
        let decides = |p: &Part| {
            p.key.starts_with("case")
                || p.words.first().is_some_and(|w| {
                    ["[", "[[", "test", "exit", "return"].contains(&w.as_str())
                        || w.starts_with("((")
                })
        };
        if decides(next) {
            return true;
        }
        // `rc=$?`, and a later part that goes by it.
        let kept = next.words.iter().filter(|w| scan::is_assignment(w));
        let names: Vec<&str> = kept.filter_map(|w| w.split('=').next()).collect();
        let others = self.script.parts.iter();
        others
            .filter(|p| decides(p))
            .any(|p| names.iter().any(|n| p.text.contains(n)))
    }

    /// Which program is the `i`th of the `count` that ended last in the shell `pid`, before the part `next`: its
    /// text, its part when it is a simple command, and the parts after it in its pipe.
    fn who(
        &self,
        pid: u64,
        next: Option<usize>,
        count: usize,
        i: usize,
    ) -> (String, Option<usize>, Vec<usize>) {
        let parts = &self.script.parts;
        let shell = self.pids.get(&pid);
        let own = shell.and_then(|s| s.last);
        let depth = shell
            .filter(|s| s.last.is_some())
            .map_or(next.map_or(0, |n| parts[n].depth), |s| s.depth);
        // A group in brackets is a shell of its own, begun after the last part of this one. Shells that go on at the
        // same time, for other programs of a pipe or in the background, are not it.
        // A shell just begun looks at what ran before it, outside it.
        let around = match own {
            Some(_) => shell.and_then(|s| s.range),
            None => next.and_then(|n| {
                let all = self.script.shells.iter().copied();
                let mut all: Vec<_> = all.filter(|(a, b)| (*a..=*b).contains(&n)).collect();
                all.sort_by_key(|(a, b)| b - a);
                all.get(1).copied()
            }),
        };
        let in_function = next.is_none() && shell.is_some_and(|s| s.inside > 0);
        let since = shell.filter(|_| own.is_some()).map_or(0, |s| s.last_at + 1);
        let mut latest: Vec<usize> = self.order[since..].iter().rev().copied().collect();
        if own.is_none() && next.is_none() {
            // Only shells inside ran anything, some at the same time: the last as it is written gave the end.
            latest.sort_unstable_by(|a, b| b.cmp(a));
        }
        let newest = latest.into_iter().find(|o| {
            parts[*o].depth <= depth
                && (!in_function || parts[*o].body)
                && !parts[*o].background
                && !parts[*o].head
                && own.is_none_or(|own| {
                    let called = in_function && !parts[own].body;
                    (called || *o > own) && !parts[own].background
                })
                && around.is_none_or(|(a, b)| in_function || (a..=b).contains(o))
                && next.is_none_or(|n| *o < n)
        });
        if count == 1 {
            // What a function ended with in another shell is named as the function.
            let call = shell.and_then(|s| s.called);
            let turned = |p: usize| {
                parts[p].turned || (parts[p].body && call.is_some_and(|c| parts[c].turned))
            };
            let called = own.filter(|o| in_function && !parts[*o].body);
            return match called.or(newest).or(own) {
                Some(p) if turned(p) => (format!("! {}", parts[p].text), None, Vec::new()),
                Some(p) => (parts[p].text.clone(), Some(p), Vec::new()),
                None => (String::new(), None, Vec::new()),
            };
        }
        let anchors = [own, newest];
        let pipe = self
            .script
            .pipes
            .iter()
            .filter(|p| {
                let (first, last) = (p.programs[0].1, p.programs[p.programs.len() - 1].2);
                p.programs.len() == count
                    && around.is_none_or(|(a, b)| parts[last].body || (a <= first && last <= b))
                    && next.is_none_or(|n| last < n)
                    && anchors.iter().flatten().any(|a| (first..=last).contains(a))
            })
            .max_by_key(|p| (p.programs[count - 1].2, std::cmp::Reverse(p.programs[0].1)));
        match pipe {
            Some(p) => {
                self.heard.borrow_mut().insert(p.span());
                let (text, first, _) = &p.programs[i];
                let part = (parts[*first].text == *text).then_some(*first);
                let later = p.programs[i + 1..].iter().map(|(_, a, _)| *a).collect();
                (text.clone(), part, later)
            }
            None => (String::new(), None, Vec::new()),
        }
    }

    /// Did a program of a pipe that is a group, a loop or a function end with 1 because the last command in it
    /// answered so (`... | while read r; do [ $r = 9 ] && echo $r; done`)? That shell says nothing of its own end.
    /// Gives what it says by that.
    fn answered_inside(&self, text: &str, part: Option<usize>) -> Option<&'static str> {
        let parts = &self.script.parts;
        let mut programs = self.script.pipes.iter().flat_map(|p| &p.programs);
        let span = match part {
            Some(p) => Some((p, p)),
            None => programs.find(|(t, _, _)| t == text).map(|p| (p.1, p.2)),
        };
        let (first, last) = span?;
        let within = |p: Option<usize>| p.is_some_and(|p| (first..=last).contains(&p));
        let shells = self
            .pids
            .values()
            .filter(|s| s.range.is_some() && !s.unopened)
            .filter(|s| [s.did, s.called, s.outer].into_iter().any(within));
        let shell = shells.max_by_key(|s| s.last_at)?;
        let did = shell.did?;
        if shell.last != Some(did) {
            if let One::Answer(says) = shell.did_whose {
                return Some(says);
            }
        }
        if let Some(says) = answers(&parts[did].words) {
            return Some(says);
        }
        match self.whose(did) {
            One::Answer(says) if shell.last == Some(did) => Some(says),
            _ => None,
        }
    }

    fn flag(&mut self, text: String, part: Option<usize>, later: Vec<usize>, code: i32) {
        let parts = &self.script.parts;
        let words = part.map(|p| parts[p].words.as_slice()).unwrap_or(&[]);
        let name = |p: &usize| shown(&parts[*p].text);
        let text = if text.is_empty() {
            "a part of it".to_string()
        } else {
            text
        };
        if code == 1 && answers(words).is_some() {
            return;
        }
        if code == 1 && self.answered_inside(&text, part).is_some() {
            return;
        }
        if code == 141 && !later.is_empty() {
            let by = later.iter().find(|p| stops_early(&parts[**p].words));
            let cut = (shown(&text), name(by.unwrap_or(&later[0])));
            if !self.ends.cut.contains(&cut) {
                self.ends.cut.push(cut);
            }
            return;
        }
        // The end of what the command itself ended.
        if code > 128 && self.kills && part.is_some_and(|p| is(&parts[p], "wait")) {
            return;
        }
        let cut_by = later
            .iter()
            .find(|p| stops_early(&parts[**p].words))
            .map(name);
        let text = shown(&text);
        if self.flagged.insert((text.clone(), code)) {
            self.ends.failed.push(Failed { text, code, cut_by });
        }
    }

    fn shell_over(&mut self, pid: u64, status: i32, each: &[i32], main: bool) {
        let last = self.pids[&pid].last;
        // Nothing it ran is in the text, so what looks at its end is not known.
        self.lost |= !main && last.is_none() && status != 0;
        // The end of a shell inside is that of the group it runs, which is looked at where the group stands; but
        // for one that nothing looks at.
        let lost = last.is_some_and(|l| {
            let p = &self.script.parts[l];
            p.end_lost || (p.background && !p.unseen)
        });
        // `exit 3` leaves `PIPESTATUS` as it was.
        let each = if last.is_some_and(|l| is(&self.script.parts[l], "exit")) {
            &[status]
        } else {
            each
        };
        let event = Event {
            pid,
            status,
            each: each.to_vec(),
            ..Event::default()
        };
        self.look(&event, None, false, !main && lost);
    }

    /// The command's own end, from the part that gave it.
    fn end_of_all(&mut self, part: Option<usize>, text: String, code: i32) {
        self.ends.last = shown(&text);
        let whose = match part {
            _ if code != 1 => One::Failure,
            Some(p) => self.whose(p),
            // A group that is a program of a pipe.
            None => self
                .answered_inside(&text, None)
                .map_or(One::Failure, One::Answer),
        };
        match whose {
            One::Answer(says) => {
                self.ends.answer = Some(Answer {
                    text: shown(&text),
                    says,
                    filter: part.is_none_or(|p| self.script.parts[p].after_pipe),
                });
            }
            _ => {
                let text = shown(&text);
                if self.flagged.insert((text.clone(), code)) {
                    self.ends.failed.push(Failed {
                        text,
                        code,
                        cut_by: None,
                    });
                }
            }
        }
    }

    fn finish(&mut self, code: i32, main: u64) {
        let shell = self.pids.entry(main).or_default();
        let (last, over) = (shell.last, shell.over.clone());
        let over = match (over, shell.ending.take()) {
            (Some(over), _) => Some(over),
            (None, Some((status, each))) => {
                self.shell_over(main, status, &each, true);
                Some((status, each))
            }
            (None, None) => None,
        };
        let known = over.is_some();
        if code != 0 {
            // `false | true` under pipefail ended by its first program: the last that did not end with 0 gave the end.
            let each = over.map(|(_, each)| each).unwrap_or_default();
            let i = each.iter().rposition(|c| *c != 0);
            let (text, part) = match i {
                Some(i) => {
                    let (text, part, _) = self.behind_pipe(self.who(main, None, each.len(), i));
                    (text, part)
                }
                None => {
                    let last = last.or(self.order.last().copied());
                    let text = last.map(|l| self.script.parts[l].text.clone());
                    (text.unwrap_or_default(), last)
                }
            };
            self.end_of_all(part, text, code);
        }
        if self.ends.failed.is_empty() {
            self.use_told(main);
        }
        self.inside_shells();
        self.lost |= self.pids.values().any(|s| s.strange);
        self.loose |= self.pids.values().any(|s| s.twice);
        self.trap_failed |= self.pids.values().any(|s| s.maybe_trap);
        let trap_unknown = self.script.trap_hides || (self.script.traps && self.own_err);
        let replaced = last.is_some_and(|l| is(&self.script.parts[l], "exec"));
        // Past the budget bash still says what failed, but for what its `ERR` trap does not see.
        let beyond = self.over && (self.own_err || !self.script.err_sees_all);
        let why = if self.not_kept || beyond {
            "it ran more commands than Workroom follows"
        } else if self.trap_failed {
            "something that its `trap` ran ended with an error"
        } else if trap_unknown {
            "how every part of what its `trap` runs ends is not known"
        } else if self.loose {
            "it ran commands that are not in its own text, as `eval` does"
        } else if self.lost
            // One that said nothing of its end was replaced by its last program (`exec`), or cut off.
            || (code == 0 && !known && !replaced)
            || self.quiet_end(main)
        {
            "Workroom could not see how every part of it ended"
        } else if self.unseen + self.pids.values().filter(|s| self.replaced(s)).count()
            > self.settled
            || self.script.coproc
        {
            "how a program it put in the background (`&`) ended is not known; `wait` with that program's number \
             (`$!`) gives its end"
        } else {
            return;
        };
        self.ends.unjudged.get_or_insert(why.to_string());
    }

    /// Is there a pipe that ran, or a shell whose end nothing else tells of, that nothing was heard of?
    fn quiet_end(&self, main: u64) -> bool {
        let parts = &self.script.parts;
        let heard = self.heard.borrow();
        self.script.pipes.iter().any(|p| {
            let (first, last) = p.span();
            p.programs.len() > 1
                && !parts[last].unseen
                && !heard.contains(&(first, last))
                && (first..=last).any(|i| self.ran.contains(&i))
        }) || self
            .pids
            .iter()
            .filter(|(pid, shell)| **pid != main && shell.over.is_none() && !self.replaced(shell))
            .filter_map(|(_, shell)| Some((shell.last?, shell.in_function)))
            // Bash says of the program that ends such a shell when it fails, but not of one before a `|` or a `&&`.
            .filter(|(l, in_function)| {
                let joined = parts.get(l + 1).is_some_and(|p| p.after_and);
                let piped = |p: &scan::Pipe| {
                    let (first, last) = p.span();
                    p.programs.len() > 1 && (first..=last).contains(l)
                };
                self.own_err || !in_function || joined || self.script.pipes.iter().any(piped)
            })
            .map(|(l, _)| l)
            .any(|l| parts[l].end_lost || (parts[l].background && !parts[l].unseen))
    }

    /// Did the one program of a group in the background take the place of its shell (`(cargo build) &`)? Bash does so
    /// at times: a `wait` for it gives its end then, as for a program with no brackets.
    fn replaced(&self, shell: &Shell) -> bool {
        shell.over.is_none()
            && shell.begun == 1
            && shell.last.is_some_and(|l| {
                let part = &self.script.parts[l];
                shell.range == Some((l, l)) && part.background && !part.unseen && !part.end_lost
            })
    }

    /// Commands handed to a shell of their own, whose parts only that shell knows.
    fn inside_shells(&mut self) {
        let mut ran: Vec<usize> = self.ran.iter().copied().collect();
        ran.sort_unstable();
        for i in ran {
            let part = &self.script.parts[i];
            if !part.head && hidden_inside(&part.words) {
                self.ends.unjudged = Some(format!(
                    "of what `{}` runs in a shell of its own, only the last part's end is known",
                    shown(&part.text)
                ));
                return;
            }
        }
    }
}

#[cfg(test)]
pub(super) use tests::run_for_test;

#[cfg(test)]
mod tests;
