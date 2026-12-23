//! Reads how a shell command is put together: which simple commands it holds, and what stands between them. It runs
//! nothing and judges nothing. [`super`] lays what bash said of a run over it.
//!
//! It knows as much of the shell's grammar as that takes: quotes, substitutions, here-documents, pipes, lists, groups,
//! `if`, loops, `case` and functions. Where a command is written in a way it does not know, the parts do not match
//! what bash names, and the run is then said not to have been followed to its end: never that it passed.

/// What stands between two simple commands.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Pipe,
    Or,
    And,
    /// `;`, a line's end, `;;` or `&`.
    Next,
    Open,
    /// `)`, `}`, `fi`, `done` or `esac`.
    Close,
    /// `else` or `elif`.
    Else,
    Do {
        until: bool,
    },
    /// The start of a substitution, or of a function's body: what ran before has nothing to do with what is inside.
    Apart,
}

/// One simple command, or the head of a `for`, `select` or `case`.
#[derive(Clone, Debug, Default)]
pub(super) struct Part {
    /// What bash prints of it, without its redirections, blanks and quotes ([`key_of`]).
    pub key: String,
    /// As it is written.
    pub text: String,
    /// Its words, as they are written, without redirections.
    pub words: Vec<String>,
    /// It is a later program of a pipe, or in a group that is one.
    pub after_pipe: bool,
    /// It runs because what stands before it failed (`||`, `else`, `until ...; do`).
    pub handles: bool,
    /// It runs only when what stands before it went well (`&&`).
    pub after_and: bool,
    /// It is in the condition of an `if`, a `while` or an `until`.
    pub condition: bool,
    /// A `!` before it, or before the group it is in, turns its end round.
    pub turned: bool,
    /// It is in a function's body, and so runs where the function is called.
    pub body: bool,
    /// It is the first command of a substitution or of a function's body.
    pub apart: bool,
    /// The head of a loop or of a `case`: no program of its own.
    pub head: bool,
    /// How many substitutions it is in.
    pub depth: usize,
    /// It is in a substitution whose own end is lost: `echo $(...)`, `<(...)`; not `x=$(...)`.
    pub end_lost: bool,
    /// It is put in the background (`&`), by itself or with what it is in.
    pub background: bool,
    /// The same, and bash says nothing of its end: a program or a pipe with `&`, not a group.
    pub unseen: bool,
}

/// Programs joined by `|`; one alone too.
#[derive(Clone, Debug)]
pub(super) struct Pipe {
    /// Each program: its text, and the first and the last part in it.
    pub programs: Vec<(String, usize, usize)>,
}

impl Pipe {
    /// Its first and its last part.
    pub(super) fn span(&self) -> (usize, usize) {
        let last = self.programs.last().map_or(0, |p| p.2);
        (self.programs.first().map_or(0, |p| p.1), last)
    }
}

#[derive(Default)]
pub(super) struct Script {
    pub parts: Vec<Part>,
    pub pipes: Vec<Pipe>,
    /// What bash runs in a shell of its own, by its first and last part: a group in brackets, a substitution, a group
    /// that is a program of a pipe, a list in the background.
    pub shells: Vec<(usize, usize)>,
    /// Every part is joined to the next by `&&`, or by `||`, in no group and no pipe: the end of the whole says how
    /// all of it went.
    pub end_says_all: bool,
    /// Bash's own word for what failed (its `ERR` trap) leaves out no part: there is no pipe, no `&&`, nothing in the
    /// background and no text run as commands.
    pub err_sees_all: bool,
    /// It starts a program with `coproc`, whose end nobody hears of.
    pub coproc: bool,
    /// How many of the parts stand in its own text. After them come those that a `trap` or an `eval` is given.
    pub written: usize,
    /// It has a `trap` that runs something.
    pub traps: bool,
    /// That runs something whose end bash says nothing of while a trap runs: a pipe, or what stands before a `&&`.
    pub trap_hides: bool,
}

/// A group, a loop, an `if`, a `case` or the whole, while it is read.
#[derive(Default)]
struct Frame {
    kind: &'static str,
    /// Where it begins, in the text and among the parts.
    from: usize,
    first: usize,
    /// The programs of the pipe being read, and the one read last.
    programs: Vec<(String, usize, usize)>,
    program: Option<(String, usize, usize, bool)>,
    /// All programs of this pipe are simple commands, and it is alone in its list so far.
    simple: bool,
    listed: usize,
    /// The first part of the list being read (`a && b`).
    list: usize,
    /// The first part of the condition being read.
    asks: usize,
    /// A `!` stands before the pipe being read.
    turned: bool,
    /// It is the body of a function; and what stood before the function, which stands before what comes after it.
    body: bool,
    before: Vec<Op>,
}

struct Scan<'a> {
    text: &'a str,
    s: &'a [u8],
    at: usize,
    script: Script,
    since: Vec<Op>,
    frames: Vec<Frame>,
    /// Here-documents whose text begins after this line: the word that ends each, whether tabs before it go, and
    /// whether the shell fills in what the text holds.
    here: Vec<(String, bool, bool)>,
    depth: usize,
    /// How many parts there were when the command being read began.
    begun: usize,
    /// A function's name was read: what opens next is its body.
    names: bool,
    before: Vec<Op>,
}

/// How deep substitutions and groups are followed.
const DEEPEST: usize = 40;

pub(super) fn scan(text: &str) -> Script {
    let mut scan = Scan {
        text,
        s: text.as_bytes(),
        at: 0,
        script: Script {
            end_says_all: true,
            ..Script::default()
        },
        since: Vec::new(),
        frames: vec![Frame::default()],
        here: Vec::new(),
        depth: 0,
        begun: 0,
        names: false,
        before: Vec::new(),
    };
    scan.commands(false);
    while scan.frames.len() > 1 {
        scan.close(&[]);
    }
    scan.end_pipe();
    let mut script = scan.script;
    script.err_sees_all = !script.coproc
        && script.pipes.iter().all(|p| p.programs.len() < 2)
        && !script.parts.iter().any(|p| {
            let first = p.words.first().map(String::as_str);
            p.after_and || p.background || matches!(first, Some("eval" | "trap"))
        });
    // What a command hands to the shell as text is run too: a trap's command, `eval`'s.
    script.written = script.parts.len();
    let mut more = Vec::new();
    let mut calls = false;
    for part in &script.parts {
        let first = part.words.first().map(String::as_str);
        if let (Some(by @ ("trap" | "eval")), Some(inner)) = (first, part.words.get(1)) {
            let inner = plain(inner);
            // What it runs for `ERR` comes after a failure, which is told of without it.
            let only_err = part.words[2..].iter().all(|w| w == "ERR");
            if by == "trap"
                && !only_err
                && !["", "-"].contains(&inner.as_str())
                && inner.len() < text.len()
            {
                let run = scan_inner(&inner);
                script.traps = true;
                script.trap_hides |= hides(&run, |_| true);
                let mut names = run.parts.iter().filter_map(|p| p.words.first());
                calls |= names.any(|n| {
                    let forms = [format!("{n}()"), format!("{n} ()"), format!("function {n}")];
                    forms.iter().any(|f| text.contains(f))
                });
            }
            if inner.len() > 1 && inner != part.text {
                more.push(inner);
            }
        }
    }
    script.trap_hides |= calls && hides(&script, |p| p.body);
    for inner in more {
        if inner.len() < text.len() {
            let base = script.parts.len();
            let found = scan_inner(&inner);
            script.parts.extend(found.parts);
            let shells = found.shells.iter().map(|(a, b)| (a + base, b + base));
            script.shells.extend(shells);
            script.pipes.extend(found.pipes.into_iter().map(|mut p| {
                for (_, a, b) in &mut p.programs {
                    *a += base;
                    *b += base;
                }
                p
            }));
            script.end_says_all = false;
        }
    }
    script
}

/// Is there a part among those `of` names whose failure bash's `ERR` trap leaves out: in a pipe, or before a `&&`,
/// but for one that only answers there (`[ -d x ] && rm -r x`)?
fn hides(script: &Script, of: impl Fn(&Part) -> bool) -> bool {
    let parts = &script.parts;
    let piped = |p: &Pipe| p.programs.len() > 1 && of(&parts[p.span().0]);
    script.pipes.iter().any(piped)
        || parts
            .windows(2)
            .any(|two| of(&two[1]) && two[1].after_and && super::answers(&two[0].words).is_none())
}

/// Text inside a command, which is shorter than the command, so this comes to an end.
fn scan_inner(text: &str) -> Script {
    scan(text)
}

/// `word` as the shell reads it, for a word with nothing in it that the shell would fill in.
pub(super) fn plain(word: &str) -> String {
    let mut out = String::new();
    let mut quote = None;
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), c) if q == c => quote = None,
            (None, '\\') => out.extend(chars.next()),
            (Some('"'), '\\') => match chars.next() {
                Some(n @ ('"' | '\\' | '$' | '`')) => out.push(n),
                Some(n) => out.extend(['\\', n]),
                None => {}
            },
            _ => out.push(c),
        }
    }
    out
}

/// A command's words with everything out that bash writes in a way of its own when it names the command.
fn key_of(words: &[String]) -> String {
    words
        .iter()
        .flat_map(|w| w.chars())
        .filter(|c| !c.is_whitespace() && !matches!(c, '\'' | '"' | '\\' | ';' | '`' | '\u{1c}'))
        .collect()
}

/// The key of a command as bash names it (`BASH_COMMAND`).
pub(super) fn key_said(text: &str) -> String {
    let found = scan(text);
    match found.parts.first() {
        Some(p) => p.key.clone(),
        None => key_of(&[text.to_string()]),
    }
}

fn is_name(word: &str) -> bool {
    !word.is_empty()
        && !word.starts_with(|c: char| c.is_ascii_digit())
        && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `NAME=...`, `NAME+=...` or `NAME[...]=...`.
pub(super) fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        let name = name.trim_end_matches('+');
        is_name(name.split('[').next().unwrap_or(""))
    })
}

impl Scan<'_> {
    fn peek(&self, ahead: usize) -> u8 {
        self.s.get(self.at + ahead).copied().unwrap_or(0)
    }

    fn slice(&self, from: usize, to: usize) -> String {
        self.text
            .get(from..to.min(self.s.len()))
            .unwrap_or("")
            .trim()
            .to_string()
    }

    fn blanks(&mut self) {
        loop {
            match self.peek(0) {
                b' ' | b'\t' | b'\r' => self.at += 1,
                b'\\' if self.peek(1) == b'\n' => self.at += 2,
                _ => return,
            }
        }
    }

    /// Commands up to the end, or up to the `)` that ends a substitution (`inside`), which is left standing.
    fn commands(&mut self, inside: bool) {
        let base = self.frames.len();
        // In a `case`, what stands before a `)` is a pattern.
        while self.at < self.s.len() {
            self.blanks();
            if self.at >= self.s.len() {
                return;
            }
            match self.peek(0) {
                b'#' => {
                    while self.at < self.s.len() && self.peek(0) != b'\n' {
                        self.at += 1;
                    }
                }
                b'\n' => {
                    self.at += 1;
                    self.next_list();
                    self.here_texts();
                }
                b';' => {
                    let mut ends_case = false;
                    self.at += 1;
                    while matches!(self.peek(0), b';' | b'&') {
                        self.at += 1;
                        ends_case = true;
                    }
                    self.next_list();
                    if ends_case {
                        self.pattern();
                    }
                }
                b'&' if self.peek(1) == b'&' => {
                    self.at += 2;
                    self.end_pipe();
                    self.since.push(Op::And);
                }
                b'&' if self.peek(1) != b'>' => {
                    self.at += 1;
                    self.put_in_background();
                    self.next_list();
                }
                b'|' if self.peek(1) == b'|' => {
                    self.at += 2;
                    self.end_pipe();
                    self.since.push(Op::Or);
                }
                b'|' => {
                    self.at += if self.peek(1) == b'&' { 2 } else { 1 };
                    self.end_program();
                    self.since.push(Op::Pipe);
                    self.script.end_says_all = false;
                }
                b'(' if self.peek(1) == b'(' && self.arithmetic(false) => {}
                b'(' => {
                    self.at += 1;
                    self.open("(");
                }
                b')' => {
                    if inside && self.frames.len() <= base {
                        return;
                    }
                    self.at += 1;
                    self.close(&["("]);
                }
                _ => {
                    let from = self.at;
                    self.command();
                    if self.at == from {
                        self.at += 1;
                    }
                }
            }
        }
    }

    /// `((...))` as a command, or as the head of a `for`. False, with nothing read, when it is two groups.
    fn arithmetic(&mut self, head: bool) -> bool {
        let from = self.at;
        self.begun = self.script.parts.len();
        let Some(end) = self.text.get(from..).and_then(|t| t.find("))")) else {
            return false;
        };
        let mut end = from + end + 2;
        while self.s.get(end) == Some(&b')') {
            end += 1;
        }
        self.at = end;
        let words = vec![self.slice(from, end)];
        self.push(from, words, head);
        true
    }

    /// The end of a list: `a && b` is over.
    fn next_list(&mut self) {
        self.end_pipe();
        self.since.push(Op::Next);
        let parts = self.script.parts.len();
        if let Some(f) = self.frames.last_mut() {
            f.listed = 0;
            f.list = parts;
        }
    }

    /// The list just read goes to the background.
    fn put_in_background(&mut self) {
        self.end_program();
        let f = self.frames.last().expect("the whole is a frame");
        // A program or a pipe of programs alone: bash names them, and never says how they ended.
        let unseen = f.listed == 0 && f.simple;
        for part in &mut self.script.parts[f.list..] {
            part.background = true;
            part.unseen |= unseen && part.depth == self.depth;
        }
        let (first, end) = (f.list, self.script.parts.len());
        if end > first && !unseen {
            self.script.shells.push((first, end - 1));
        }
        self.script.end_says_all = false;
    }

    fn end_program(&mut self) {
        let f = self.frames.last_mut().expect("the whole is a frame");
        if let Some((text, first, last, simple)) = f.program.take() {
            f.simple = simple && (f.programs.is_empty() || f.simple);
            f.programs.push((text, first, last));
        }
    }

    fn end_pipe(&mut self) {
        self.end_program();
        let f = self.frames.last_mut().expect("the whole is a frame");
        if !f.programs.is_empty() {
            f.listed += 1;
            if std::mem::take(&mut f.turned) {
                for part in &mut self.script.parts[f.programs[0].1..] {
                    part.turned = true;
                }
            }
            let programs = std::mem::take(&mut f.programs);
            if programs.len() > 1 {
                let groups = programs.iter().filter(|(_, first, last)| last > first);
                let groups = groups.map(|(_, first, last)| (*first, *last));
                self.script.shells.extend(groups);
            }
            self.script.pipes.push(Pipe { programs });
        }
    }

    /// What was read since `if`, `elif`, `while` or `until` was its condition.
    fn condition_over(&mut self) {
        self.end_pipe();
        let f = self.frames.last().expect("the whole is a frame");
        if ["if", "while", "until"].contains(&f.kind) {
            for part in &mut self.script.parts[f.asks..] {
                part.condition = true;
            }
        }
    }

    fn open(&mut self, kind: &'static str) {
        let parts = self.script.parts.len();
        self.frames.push(Frame {
            kind,
            from: self.at.saturating_sub(kind.len()),
            first: parts,
            list: parts,
            asks: parts,
            body: std::mem::take(&mut self.names),
            before: std::mem::take(&mut self.before),
            ..Frame::default()
        });
        self.since.push(Op::Open);
        self.script.end_says_all = false;
        if self.frames.len() > DEEPEST {
            self.at = self.s.len();
        }
    }

    /// The end of the group begun last, when it is one of `kinds`.
    fn close(&mut self, kinds: &[&str]) {
        if self.frames.len() < 2 {
            return;
        }
        let top = self.frames.last().expect("two or more");
        if !kinds.is_empty() && !kinds.contains(&top.kind) {
            return;
        }
        self.end_pipe();
        let f = self.frames.pop().expect("two or more");
        let last = self.script.parts.len();
        let text = self.slice(f.from, self.at);
        if last > f.first {
            for part in &mut self.script.parts[f.first..] {
                part.body |= f.body;
            }
            if f.kind == "(" {
                self.script.shells.push((f.first, last - 1));
            }
            let outer = self.frames.last_mut().expect("the whole is a frame");
            outer.program = Some((text, f.first, last - 1, false));
        }
        if f.body {
            self.since = f.before;
        } else {
            self.since.push(Op::Close);
        }
    }

    /// The pattern of a `case`, to the `)` after it; or its `esac`.
    fn pattern(&mut self) {
        loop {
            self.blanks();
            match self.peek(0) {
                b'\n' => self.at += 1,
                b'#' => {
                    while self.at < self.s.len() && self.peek(0) != b'\n' {
                        self.at += 1;
                    }
                }
                _ => break,
            }
        }
        if self.text.get(self.at..).is_some_and(|t| {
            t.strip_prefix("esac")
                .is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric()))
        }) {
            return;
        }
        if self.peek(0) == b'(' {
            self.at += 1;
        }
        while self.at < self.s.len() && self.peek(0) != b')' {
            let from = self.at;
            self.word();
            if self.at == from {
                self.at += 1;
            }
        }
        self.at += 1;
        self.since.push(Op::Open);
    }

    /// A command from its first word on: a reserved word, a function's name, or a simple command to its end.
    fn command(&mut self) {
        let from = self.at;
        self.begun = self.script.parts.len();
        if self.redirection() {
            // After a group it is the group's; before a command's first word it is the command's. Alone it is a
            // command too, which fails when the file cannot be opened: `> /no/such/x`.
            let over = self.at;
            self.blanks();
            let ends = matches!(self.peek(0), 0 | b';' | b'\n' | b'&' | b'|' | b')' | b'#')
                && !(self.peek(0) == b'&' && self.peek(1) == b'>');
            self.at = over;
            let alone = self.frames.last().is_some_and(|f| f.program.is_none());
            if ends && alone {
                self.push(from, Vec::new(), false);
            }
            return;
        }
        let word = self.word();
        match word.as_str() {
            "!" | "time" | "coproc" => {
                if word == "time" {
                    self.blanks();
                    if self
                        .text
                        .get(self.at..)
                        .is_some_and(|t| t.starts_with("-p "))
                    {
                        self.at += 2;
                    }
                }
                self.script.coproc |= word == "coproc";
                self.frames.last_mut().expect("the whole is a frame").turned |= word == "!";
                self.script.end_says_all = false;
                return;
            }
            "{" => return self.open("{"),
            "}" => return self.close(&["{"]),
            "if" => return self.open("if"),
            "while" => return self.open("while"),
            "until" => return self.open("until"),
            "fi" => return self.close(&["if"]),
            "done" => return self.close(&["while", "until", "for", "select"]),
            "esac" => return self.close(&["case"]),
            "then" => {
                self.condition_over();
                return self.since.push(Op::Open);
            }
            "else" | "elif" => {
                self.end_pipe();
                let parts = self.script.parts.len();
                self.frames.last_mut().expect("the whole is a frame").asks = parts;
                return self.since.push(Op::Else);
            }
            "do" => {
                self.condition_over();
                let until = self.frames.last().is_some_and(|f| f.kind == "until");
                return self.since.push(Op::Do { until });
            }
            "for" | "select" => {
                self.open(if word == "for" { "for" } else { "select" });
                self.blanks();
                if self.peek(0) == b'(' && self.peek(1) == b'(' {
                    self.arithmetic(true);
                    return;
                }
                let mut words = vec![word];
                self.words(&mut words);
                // `for x do`: the word that begins the body is not of the head.
                self.push(from, words, true);
                return;
            }
            "case" => {
                self.open("case");
                let mut words = vec![word];
                loop {
                    self.blanks();
                    if self.peek(0) == b'\n' {
                        self.at += 1;
                        continue;
                    }
                    let before = self.at;
                    let w = self.word();
                    if self.at == before {
                        break;
                    }
                    let last = w == "in" && words.len() > 1;
                    words.push(w);
                    if last {
                        break;
                    }
                }
                self.push(from, words, true);
                self.pattern();
                return;
            }
            "function" => {
                self.blanks();
                self.word();
                self.blanks();
                if self.peek(0) == b'(' {
                    self.brackets();
                }
                self.before = self.since.clone();
                self.since.push(Op::Apart);
                self.names = true;
                self.script.end_says_all = false;
                return;
            }
            "[[" => {
                let mut words = vec![word];
                while self.at < self.s.len() && words.last().is_none_or(|w| w != "]]") {
                    while matches!(self.peek(0), b' ' | b'\t' | b'\n') {
                        self.at += 1;
                    }
                    let before = self.at;
                    let mut w = self.word();
                    if self.at == before {
                        self.at += 1;
                        w = self.slice(before, self.at);
                    }
                    words.push(w);
                }
                return self.push(from, words, false);
            }
            _ => {}
        }
        // `name() ...`: a function. Its body is run where it is called.
        let after = self.at;
        self.blanks();
        if self.peek(0) == b'(' && !word.is_empty() {
            self.brackets();
            self.before = self.since.clone();
            self.since.push(Op::Apart);
            self.names = true;
            self.script.end_says_all = false;
            return;
        }
        self.at = after;
        let mut words = if word.is_empty() { vec![] } else { vec![word] };
        // Its place comes before that of what its words hold, as bash names them.
        let place = self.reserve();
        self.words(&mut words);
        self.fill(place, from, words, false);
    }

    fn words(&mut self, words: &mut Vec<String>) {
        loop {
            self.blanks();
            if self.peek(0) == b'#' {
                return;
            }
            if self.redirection() {
                continue;
            }
            let from = self.at;
            let word = self.word();
            if self.at == from {
                return;
            }
            words.push(word);
        }
    }

    fn push(&mut self, from: usize, words: Vec<String>, head: bool) {
        let place = self.reserve();
        self.fill(place, from, words, head);
    }

    fn reserve(&mut self) -> usize {
        // Before what its first word held, which was read already.
        let place = self.begun.min(self.script.parts.len());
        // Only what ran since the last group ended had its end looked at by what stands here.
        let since = std::mem::take(&mut self.since);
        let from = since
            .iter()
            .rposition(|o| *o == Op::Close)
            .map_or(0, |i| i + 1);
        let last = &since[from..];
        if place > 0 && since.contains(&Op::Next) {
            self.script.end_says_all = false;
        }
        let part = Part {
            after_pipe: last.contains(&Op::Pipe),
            handles: last
                .iter()
                .any(|o| matches!(o, Op::Or | Op::Else | Op::Do { until: true })),
            after_and: last.contains(&Op::And),
            apart: since.contains(&Op::Apart),
            depth: self.depth,
            ..Part::default()
        };
        self.script.parts.insert(place, part);
        let programs = self.script.pipes.iter_mut().flat_map(|p| &mut p.programs);
        let ranges = programs.map(|(_, a, b)| (a, b));
        for (a, b) in ranges.chain(self.script.shells.iter_mut().map(|(a, b)| (a, b))) {
            *a += usize::from(*a >= place);
            *b += usize::from(*b >= place);
        }
        place
    }

    fn fill(&mut self, place: usize, from: usize, words: Vec<String>, head: bool) {
        let text = self.slice(from, self.at);
        let last = self.script.parts.len() - 1;
        // `x=$(...)` ends as what is in it does; any other command has an end of its own.
        // Of `x=$(...)$(...)` the last one gives the end.
        let inner = self.depth + 1;
        let gives = if words.is_empty() || !words.iter().all(|w| is_assignment(w)) {
            self.script.parts.len()
        } else {
            let last = self.script.parts[place + 1..]
                .iter()
                .rposition(|p| p.depth == inner && p.apart && !p.body);
            last.map_or(0, |l| place + 1 + l)
        };
        for part in self.script.parts[..gives].iter_mut().skip(place + 1) {
            part.end_lost |= part.depth == inner;
        }
        let part = &mut self.script.parts[place];
        part.key = key_of(&words);
        part.text = text.clone();
        part.words = words;
        part.head = head;
        if !head {
            let f = self.frames.last_mut().expect("the whole is a frame");
            f.program = Some((text, place, last, true));
        }
    }

    /// A redirection with its target, when one stands here.
    fn redirection(&mut self) -> bool {
        let start = self.at;
        while self.peek(0).is_ascii_digit() {
            self.at += 1;
        }
        if self.at == start && self.peek(0) == b'{' {
            let name = self.s[start + 1..]
                .iter()
                .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
                .count();
            if name > 0 && self.peek(name + 1) == b'}' && matches!(self.peek(name + 2), b'<' | b'>')
            {
                self.at += name + 2;
            }
        }
        let both = self.at == start && self.peek(0) == b'&' && self.peek(1) == b'>';
        if both {
            self.at += 1;
        }
        let c = self.peek(0);
        if !matches!(c, b'<' | b'>') || (self.at == start && self.peek(1) == b'(') {
            self.at = start;
            return false;
        }
        self.at += 1;
        let mut here = false;
        let mut tabs = false;
        match (c, self.peek(0), self.peek(1)) {
            (b'<', b'<', b'<') => self.at += 2,
            (b'<', b'<', b'-') => {
                self.at += 2;
                (here, tabs) = (true, true);
            }
            (b'<', b'<', _) => {
                self.at += 1;
                here = true;
            }
            (_, b'>' | b'&' | b'|', _) => self.at += 1,
            _ => {}
        }
        self.blanks();
        let word = self.word();
        if here {
            let fills = !word.contains(['\'', '"', '\\']);
            self.here.push((plain(&word), tabs, fills));
        }
        true
    }

    /// Past the texts of the here-documents of the line that just ended.
    fn here_texts(&mut self) {
        for (end, tabs, fills) in std::mem::take(&mut self.here) {
            let from = self.at;
            let mut over = self.s.len();
            while self.at < self.s.len() {
                let begins = self.at;
                let rest = &self.text[self.at..];
                let line = rest.split('\n').next().unwrap_or("");
                self.at = (self.at + line.len() + 1).min(self.s.len());
                let line = if tabs {
                    line.trim_start_matches('\t')
                } else {
                    line
                };
                if line == end {
                    over = begins;
                    break;
                }
            }
            if fills {
                self.fillings(from, over);
            }
        }
    }

    /// The commands of the substitutions between two places of the text, whose ends nobody looks at.
    fn fillings(&mut self, from: usize, over: usize) {
        let (text, s, after) = (self.text, self.s, self.at);
        (self.text, self.s, self.at) = (&text[..over], &s[..over], from);
        while self.at < self.s.len() {
            match self.peek(0) {
                b'\\' => self.at += 2,
                b'$' | b'`' => self.lost_filling(),
                _ => self.at += 1,
            }
        }
        (self.text, self.s, self.at) = (text, s, after);
    }

    /// `$...` or a backquote where only what it prints counts: in a sum, a list of words or a here-document.
    fn lost_filling(&mut self) {
        let parts = self.script.parts.len();
        self.filled_in();
        for part in &mut self.script.parts[parts..] {
            part.end_lost |= part.depth == self.depth + 1;
        }
    }

    /// Past a `(` and all up to the `)` that ends it, quotes read as quotes.
    fn brackets(&mut self) {
        let mut deep = 0;
        while self.at < self.s.len() {
            if self.peek(0) == b'`' || (self.peek(0) == b'$' && self.peek(1) == b'(') {
                self.lost_filling();
                continue;
            }
            match self.peek(0) {
                b'(' => deep += 1,
                b')' => {
                    deep -= 1;
                    if deep == 0 {
                        self.at += 1;
                        return;
                    }
                }
                b'\'' | b'"' | b'\\' => {
                    self.quoted();
                    continue;
                }
                _ => {}
            }
            self.at += 1;
        }
    }

    /// Past a quote or a `\` and what it holds.
    fn quoted(&mut self) {
        match self.peek(0) {
            b'\\' => self.at += 2,
            b'\'' => {
                // `$'...'` has `\'` in it; a plain one has not.
                let dollar = self.at > 0 && self.s[self.at - 1] == b'$';
                self.at += 1;
                while self.at < self.s.len() && self.peek(0) != b'\'' {
                    self.at += if dollar && self.peek(0) == b'\\' {
                        2
                    } else {
                        1
                    };
                }
                self.at += 1;
            }
            _ => {
                self.at += 1;
                while self.at < self.s.len() && self.peek(0) != b'"' {
                    match self.peek(0) {
                        b'\\' => self.at += 2,
                        b'$' | b'`' => self.filled_in(),
                        _ => self.at += 1,
                    }
                }
                self.at += 1;
            }
        }
        self.at = self.at.min(self.s.len());
    }

    /// Past `$...` or a backquote, reading the commands in it.
    fn filled_in(&mut self) {
        match (self.peek(0), self.peek(1), self.peek(2)) {
            (b'$', b'(', b'(') => {
                self.at += 1;
                self.brackets();
            }
            (b'$', b'(', _) => {
                self.at += 2;
                self.inside();
                self.at = (self.at + 1).min(self.s.len());
            }
            (b'$', b'{', _) => {
                self.at += 2;
                while self.at < self.s.len() && self.peek(0) != b'}' {
                    match self.peek(0) {
                        b'\\' | b'"' | b'\'' => self.quoted(),
                        b'$' | b'`' => self.filled_in(),
                        _ => self.at += 1,
                    }
                }
                self.at = (self.at + 1).min(self.s.len());
            }
            (b'`', _, _) => {
                let from = self.at + 1;
                self.at = from;
                while self.at < self.s.len() && self.peek(0) != b'`' {
                    self.at += if self.peek(0) == b'\\' { 2 } else { 1 };
                }
                let end = self.at.min(self.s.len());
                // Read as if the text ended at the second backquote.
                let (text, s) = (self.text, self.s);
                (self.text, self.s, self.at) = (&text[..end], &s[..end], from);
                self.inside();
                (self.text, self.s, self.at) = (text, s, (end + 1).min(s.len()));
            }
            _ => self.at += 1,
        }
    }

    /// The commands of a substitution, from after its `(` to its `)`.
    fn inside(&mut self) {
        if self.depth >= DEEPEST {
            self.at = self.s.len();
            return;
        }
        self.script.end_says_all = false;
        let since = std::mem::replace(&mut self.since, vec![Op::Apart]);
        let here = std::mem::take(&mut self.here);
        let begun = self.begun;
        let parts = self.script.parts.len();
        self.frames.push(Frame {
            kind: "$(",
            first: parts,
            list: parts,
            ..Frame::default()
        });
        let base = self.frames.len();
        self.depth += 1;
        self.commands(true);
        while self.frames.len() > base {
            self.close(&[]);
        }
        self.end_pipe();
        self.frames.pop();
        let end = self.script.parts.len();
        if end > parts {
            self.script.shells.push((parts, end - 1));
        }
        self.depth -= 1;
        self.since = since;
        self.here = here;
        self.begun = begun;
    }

    /// One word as it is written; nothing when none begins here.
    fn word(&mut self) -> String {
        let from = self.at;
        while self.at < self.s.len() {
            match self.peek(0) {
                b' ' | b'\t' | b'\n' | b'\r' | b';' | b'&' | b'|' | b')' => break,
                b'<' | b'>' if self.peek(1) == b'(' => {
                    self.at += 2;
                    self.inside();
                    self.at = (self.at + 1).min(self.s.len());
                }
                b'<' | b'>' => break,
                b'(' => {
                    // `x=(a b)`, and patterns such as `!(a|b)`.
                    let before = if self.at > from {
                        self.s[self.at - 1]
                    } else {
                        0
                    };
                    if !matches!(before, b'=' | b'?' | b'*' | b'+' | b'@' | b'!') {
                        break;
                    }
                    self.brackets();
                }
                b'\'' | b'"' | b'\\' => self.quoted(),
                b'$' | b'`' => self.filled_in(),
                _ => self.at += 1,
            }
        }
        self.at = self.at.min(self.s.len());
        self.text.get(from..self.at).unwrap_or("").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(command: &str) -> Vec<String> {
        scan(command).parts.into_iter().map(|p| p.text).collect()
    }

    #[test]
    fn the_parts_of_a_command_are_found() {
        for (command, parts) in [
            ("make test", vec!["make test"]),
            (
                "a 2>&1 | tail -5; b && c || d",
                vec!["a 2>&1", "tail -5", "b", "c", "d"],
            ),
            (
                "echo 'a | b; c' \"d && $(e | f)\" # g; h",
                vec!["echo 'a | b; c' \"d && $(e | f)\"", "e", "f"],
            ),
            ("(cd x && y) > log 2>&1; { z; }", vec!["cd x", "y", "z"]),
            ("if a; then b; else c; fi", vec!["a", "b", "c"]),
            (
                "for i in 1 2; do a $i; done | b",
                vec!["for i in 1 2", "a $i", "b"],
            ),
            (
                "case $x in a|b) c;; *) d;; esac; e",
                vec!["case $x in", "c", "d", "e"],
            ),
            ("f() { a; }; f", vec!["a", "f"]),
            ("cat <<X | b\nc | d; e\nX\ng", vec!["cat <<X", "b", "g"]),
            (
                "x=(a b) y=$(c); [[ a || b ]] && d",
                vec!["x=(a b) y=$(c)", "c", "[[ a || b ]]", "d"],
            ),
            (
                "((i = 1)); a `b; c` d",
                vec!["((i = 1))", "a `b; c` d", "b", "c"],
            ),
            ("diff <(a) <(b)", vec!["diff <(a) <(b)", "a", "b"]),
            ("$(a) b", vec!["$(a) b", "a"]),
        ] {
            assert_eq!(texts(command), parts, "{command}");
        }
    }

    #[test]
    fn what_stands_before_a_part_is_known() {
        let s = scan("a || b; c | d; until e; do f; done; (g) || h; if i; then j; else k; fi; l");
        let of = |t: &str| s.parts.iter().find(|p| p.text == t).unwrap();
        for t in ["b", "f", "h", "k"] {
            assert!(of(t).handles, "{t}");
        }
        for t in ["a", "c", "d", "e", "g", "i", "j", "l"] {
            assert!(!of(t).handles, "{t}");
        }
        assert!(of("d").after_pipe && !of("c").after_pipe && !of("e").after_pipe);
    }

    #[test]
    fn what_goes_to_the_background_is_marked() {
        let s = scan("a; b | c & (d; e) & f && g & h");
        let marks: Vec<_> = s.parts.iter().map(|p| (p.background, p.unseen)).collect();
        let (no, unseen, seen) = ((false, false), (true, true), (true, false));
        assert_eq!(marks, [no, unseen, unseen, seen, seen, seen, seen, no]);
    }

    #[test]
    fn a_plain_chain_says_all_with_its_end() {
        for c in ["a", "a && b", "a b >c 2>&1 && d || e"] {
            assert!(scan(c).end_says_all, "{c}");
        }
        for c in [
            "a | b",
            "a; b",
            "a & b",
            "(a)",
            "a $(b)",
            "if a; then b; fi",
            "a\nb",
        ] {
            assert!(!scan(c).end_says_all || c == "a", "{c}");
        }
    }

    #[test]
    fn no_text_stops_it() {
        for c in [
            "",
            "'",
            "\"$(",
            "a $((1",
            "((",
            "case",
            "case x in",
            "`",
            "<<",
            "}",
            ")",
            "a <<X",
            "é | ü; $(ö",
            "${",
            "for",
            "\\",
        ] {
            scan(c);
        }
    }
}
