//! What bash is given before a command, so that it says how the command's parts end ([`follow`]), and what takes its
//! lines out of the output again ([`Sieve`]).

use super::super::shell;

/// The most commands of one run that are followed, whichever of its shells runs them: 10,000 rows of a table with a
/// few commands each, and at most some 4 s of bash's own work on a slow machine.
pub(super) const MOST: usize = 30_000;
/// What a shell of its own counts as, beside the commands it runs: its own trap costs that much more.
const A_SHELL: usize = 4;
/// How many of bash's lines are kept of one run, and how many bytes of them. A command can write such lines too.
pub(super) const KEPT: usize = 4 * MOST;
pub(super) const KEPT_BYTES: usize = 16 * 1024 * 1024;
/// How much is held back at most while a line of bash's is not whole.
const LONGEST: usize = 64 * 1024;
/// How many characters of a command bash names: a line stays short enough to be written at once, beside others'.
pub(super) const NAMED: usize = 900;

/// The two descriptors bash is given: where it writes its lines, and where every shell of the run takes one byte a
/// command, so that all of them together stop at [`MOST`]. The first pair that the command does not name is taken.
const DESCRIPTORS: [(&str, &str); 3] = [("219", "218"), ("229", "228"), ("239", "238")];

/// What of the command bears on how it is asked.
pub(super) struct Asked {
    /// It has an `ERR` trap, so it gets none of ours, nor `-E`.
    pub own_err: bool,
    /// It may turn `set -x` on, so what that prints of the traps goes nowhere. This doubles what they cost.
    pub hide: bool,
    /// It has a `return`: a shell that begins inside a function is then not asked for its end, as bash would lose the
    /// end that a `return` in it gives.
    pub returns: bool,
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// What bash is given before `command`, on the command's own first line, so the line numbers it says stay the
/// command's. Before each command it names it, with how the one before ended (`DEBUG`). It says how each shell ends
/// (`EXIT`), how a function's last command ended (`RETURN`), and what ended with an error that nothing in the command
/// handles (`ERR`), which costs nothing while nothing fails and goes on when the budget is used up. The traps keep
/// `$?`, `$_` and `PIPESTATUS` as they were. The `ERR` trap also keeps bash from replacing the shell of `$(program)`
/// by the program, which would leave nobody to say how it ended.
///
/// None when the command names every descriptor there is to take.
pub(super) fn follow(command: &str, mark: &str, to: &str, asked: &Asked) -> Option<String> {
    let (out, budget) = DESCRIPTORS
        .iter()
        .find(|(a, b)| !command.contains(a) && !command.contains(b))?;
    let say =
        |fields: &str| format!(r#"builtin printf "%s\037" $'\036{mark}' {fields} $'\035' >&{out}"#);
    let quiet = |text: String| {
        if asked.hide {
            format!("{{ {text}; }} 2>/dev/null")
        } else {
            text
        }
    };
    let keep = r#"_workroom=("$?" "$_" "${_workroom[2]-}" "" "${PIPESTATUS[@]}")"#;
    let back = r#": "${_workroom[1]}""#;
    // A line's end in it would have bash write the line in two.
    let named = format!(
        r#"_workroom[3]="${{BASH_COMMAND:0:{NAMED}}}"; _workroom[3]="${{_workroom[3]//$'\n'/$'\034'}}""#
    );
    let ended = r#""${_workroom[3]}" "${_workroom[0]}" "${_workroom[@]:4}""#;
    let ends = quiet(say(r#"X "$BASHPID" "$?" "${PIPESTATUS[@]}""#));
    let returned = quiet(say(r#"R "$BASHPID" "$?" "${PIPESTATUS[@]}""#));
    // One command, as the `DEBUG` trap runs before it too and keeps its name and its `$_` for it. Once that trap is
    // gone, nobody does, and nothing runs in between either.
    let failed = quiet(format!(
        r#"builtin printf "\036{mark}\037E\037%s\037%s\037%s\037%s\037\035\037%.0s" "$BASHPID" "${{_workroom[3]}}" "$?" "${{PIPESTATUS[@]: -1}}" "$_" >&{out}"#
    ));
    let failed_after = quiet(format!(
        "{keep}; {named}; {}; {back}",
        say(&format!(r#"E "$BASHPID" {ended}"#))
    ));
    let outside = if asked.returns {
        " && -z ${FUNCNAME[0]-}"
    } else {
        ""
    };
    let begins = format!(
        r#"if [[ ${{_workroom[2]}} != "$BASHPID"{outside} ]]; then _workroom[2]=$BASHPID; builtin trap -- {} EXIT; builtin read -rN{A_SHELL} -u{budget} '_workroom[3]'; fi"#,
        quoted(&ends)
    );
    // As many as there are in `FUNCNAME`, which `set -u` ends the shell for where it is in no function.
    let next = say(&format!(
        r#"D "$BASHPID" "${{#BASH_LINENO[@]}}" "${{BASH_SOURCE[0]-}}" {ended}"#
    ));
    let (set, err, err_after) = if asked.own_err {
        ("set -T", String::new(), String::new())
    } else {
        let trap = |text: &str| format!("builtin trap -- {} ERR; ", quoted(text));
        ("set -ET", trap(&failed), trap(&failed_after))
    };
    let before = quiet(format!(
        r#"{keep}; {begins}; if builtin read -rN1 -u{budget} '_workroom[3]'; then {named}; {next}; else {}; {err_after}builtin trap - DEBUG RETURN; fi; {back}"#,
        say("O")
    ));
    Some(format!(
        r#"exec {out}>{to}; builtin printf -v _workroom %0{MOST}d 0; exec {budget}<<<"$_workroom"; unset _workroom; {set}; {}; _workroom=(0 "" "$BASHPID" "" 0); trap {} EXIT; trap {} RETURN; {err}trap {} DEBUG; "#,
        say(r#"S "$BASHPID""#),
        quoted(&ends),
        quoted(&returned),
        quoted(&before),
    ))
}

/// Said in place of the lines that are not kept any more.
pub(super) const NO_MORE: &str = "M";

/// Takes bash's lines out of a stream as it comes, and keeps them, up to [`KEPT`].
pub(in crate::engine) struct Sieve {
    mark: Option<Vec<u8>>,
    /// The command ran, so bash could read it.
    ran: bool,
    held: Vec<u8>,
    said: Vec<String>,
    bytes: usize,
}

fn find(all: &[u8], what: &[u8]) -> Option<usize> {
    let first = *what.first()?;
    let mut from = 0;
    while let Some(at) = all[from..].iter().position(|b| *b == first) {
        if all[from + at..].starts_with(what) {
            return Some(from + at);
        }
        from += at + 1;
    }
    None
}

impl Sieve {
    pub(super) fn new(mark: Option<&str>) -> Sieve {
        Sieve {
            mark: mark.map(|m| format!("\u{1e}{m}\u{1f}").into_bytes()),
            ran: false,
            held: Vec::new(),
            said: Vec::new(),
            bytes: 0,
        }
    }

    fn keep(&mut self, line: Option<String>) {
        if self.said.last().is_some_and(|l| l == NO_MORE) {
            return;
        }
        self.bytes += line.as_ref().map_or(0, String::len);
        let room = self.said.len() < KEPT && self.bytes <= KEPT_BYTES;
        let line = line.filter(|_| room);
        self.said.push(line.unwrap_or_else(|| NO_MORE.to_string()));
    }

    /// What of `bytes`, and of what was held back before, is the command's own.
    pub(in crate::engine) fn pass(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.held.extend_from_slice(bytes);
        // Bash's words about a line it cannot read come before anything ran, or not at all.
        if !self.ran && find(&self.held, shell::OPTION.as_bytes()).is_some() {
            self.held = shell::without_ours(&String::from_utf8_lossy(&self.held)).into_bytes();
        }
        let Some(mark) = self.mark.clone() else {
            return std::mem::take(&mut self.held);
        };
        let mut out = Vec::new();
        let mut done = 0;
        loop {
            let rest = &self.held[done..];
            let Some(at) = find(rest, &mark) else {
                // The start of a mark may be the end of what came.
                let most = mark.len().min(rest.len() + 1) - 1;
                let keep = (0..=most)
                    .rev()
                    .find(|n| rest.ends_with(&mark[..*n]))
                    .unwrap_or(0);
                out.extend_from_slice(&rest[..rest.len() - keep]);
                done = self.held.len() - keep;
                break;
            };
            self.ran = true;
            out.extend_from_slice(&rest[..at]);
            done += at;
            let rest = &self.held[done..];
            match find(rest, b"\x1d\x1f") {
                Some(end) => {
                    let line = String::from_utf8_lossy(&rest[mark.len()..end]).into_owned();
                    done += end + 2;
                    self.keep(Some(line));
                }
                None if rest.len() > LONGEST => {
                    // Bash writes none that long, so not all it says can be read.
                    done += mark.len();
                    self.keep(None);
                }
                None => break,
            }
        }
        self.held.drain(..done);
        out
    }

    /// The stream is over: what was held back, and what bash said.
    pub(in crate::engine) fn end(self) -> (Vec<u8>, Vec<String>) {
        (self.held, self.said)
    }
}
