//! The names of the commands on a shell line, for the list of what agents waited for ([`super::waits`]).
//!
//! There are two readers of shell lines because `agent::reading` says what runs without asking, and so refuses a whole
//! line for one variable, group, escape or heredoc, while this one reads on and says less where it is not sure. This one
//! only names, and may decide nothing about what runs.
//!
//! No folder, variable or pattern goes into a name. A plain word after the program does, and can be an argument
//! (`tree src`) where the program is not one of [`ALONE`].

use agent::{reading, rules};

/// The shell's own words, and what only handles files: never named.
const NOT_NAMED: &str = "cd export set unset for select do done fi esac in case echo printf true false test [ [[ ]] : \
    sleep wait source . local declare typeset readonly let read return exit break continue shift trap ulimit umask \
    shopt alias unalias pushd popd dirs type hash jobs fg bg disown getopts mapfile readarray \
    mkdir rm cp mv touch chmod ln";
/// Words that stand before a command.
const BEFORE: &str = "{ } ! do then else elif if while until";
/// Programs whose next word is no part of what they do but a file, an address or a name.
const ALONE: &str = "ssh scp sftp rsync curl wget ping dig host nslookup whois telnet nc psql mysql sqlite3 \
    createdb dropdb kill pkill killall pgrep man tee tar zip unzip patch dd ag ack locate pytest eslint prettier tsc \
    mypy black jest";
const GIT_READS: &str = "status diff log show grep blame ls-files rev-parse";
/// How deep commands inside commands are followed.
const DEEPEST: usize = 20;

fn among(list: &str, word: &str) -> bool {
    list.split_whitespace().any(|w| w == word)
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Named {
    /// Each once, in the order of the line.
    pub names: Vec<String>,
    /// It has a command that could not be named, or its end was not kept.
    pub unsure: bool,
    pub cut: bool,
}

/// The commands of `line` as it was kept: a long one ends with "… (N more bytes not shown)".
pub(super) fn named(line: &str) -> Named {
    let end = line.rsplit_once("… (");
    let end = end.filter(|(_, e)| e.ends_with(" more bytes not shown)"));
    let chars: Vec<char> = end.map_or(line, |(kept, _)| kept).chars().collect();
    let mut reader = Reader {
        chars: &chars,
        ..Reader::default()
    };
    let (mut commands, last_open) = reader.read(0);
    let mut out = Named {
        unsure: end.is_some(),
        cut: end.is_some(),
        names: Vec::new(),
    };
    if out.cut && last_open {
        commands.pop();
    }
    for command in &commands {
        match name_of(command, &mut reader.functions) {
            Some(name) if name.is_empty() || out.names.contains(&name) => {}
            Some(name) => out.names.push(name),
            None => out.unsure = true,
        }
    }
    out
}

/// What may stand in a name.
pub(super) fn plain(word: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || "._-+@".contains(c);
    !word.starts_with('-') && word.chars().all(fits) && word.chars().any(char::is_alphanumeric)
}

/// A word that can be a part of what the program does, such as `test` in `cargo test`: one with a dot or an `@`, as most
/// files' names and addresses have, and a long one, such as a key, is not.
pub(super) fn plain_word(word: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    word.len() <= 24
        && word.starts_with(|c: char| c.is_ascii_alphabetic())
        && word.chars().all(fits)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The name of one command: empty for one that is not named, None where that is not sure.
fn name_of(command: &[Word], functions: &mut Vec<String>) -> Option<String> {
    let mut words = command;
    while let Some(first) = words.first() {
        if first.is("function") {
            functions.extend(words.get(1).map(|w| w.text.clone()));
            words = words.get(2..).unwrap_or(&[]);
        } else if first.bare && among(BEFORE, &first.text) {
            words = &words[1..];
        } else {
            break;
        }
    }
    let nothing = Some(String::new());
    if words.first().is_some_and(|w| among(NOT_NAMED, &w.text)) {
        return nothing;
    }
    let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    let words = &words[rules::past_starters(&texts)?..];
    let Some((first, rest)) = words.split_first() else {
        return nothing;
    };
    let program = file_name(&first.text);
    if first.sure && (among(NOT_NAMED, program) || functions.iter().any(|f| f == program)) {
        return nothing;
    }
    if !first.sure || !plain(program) {
        return None;
    }
    if only_looks(program, rest) {
        return nothing;
    }
    let next = rest.first().filter(|w| w.sure).map(|w| w.text.as_str());
    let package_runner = ["npx", "bunx", "uvx", "pipx", "deno", "bun"].contains(&program);
    if rules::runs_any_code(program) && !package_runner {
        return Some(what_it_runs(program, rest));
    }
    // A script that is run by itself (`./build.sh all`) is named as `bash build.sh all` is.
    let alone = program.contains('.') || among(ALONE, program) || reading::reads_with_care(program);
    Some(match next.filter(|w| !alone && plain_word(w)) {
        Some(next) => format!("{program} {next}"),
        None => program.to_string(),
    })
}

/// The module or the file that `program`, which runs any code, is given; `program` itself for code on the line.
fn what_it_runs(program: &str, rest: &[Word]) -> String {
    let python = program.starts_with("python") || program.starts_with("pypy");
    // The options that take no word after them. Behind any other the next word may be that option's.
    let flags = match program {
        _ if python => "-u -B -I -s -E -O",
        "bash" | "sh" | "zsh" | "dash" | "ksh" => "-e -u -x -l -v -ex -eu -eux",
        _ => "",
    };
    let mut rest = rest.iter().skip_while(|w| among(flags, &w.text));
    let first = rest.next().filter(|w| w.sure);
    let named = match first.map(|w| w.text.as_str()) {
        Some("-m") if python => rest
            .next()
            .filter(|w| w.sure && plain(&w.text))
            .map(|module| format!("{program} -m {}", module.text)),
        Some(file) if !file.starts_with('-') && plain(file_name(file)) => {
            Some(file_name(file).to_string())
        }
        _ => None,
    };
    named.unwrap_or_else(|| program.to_string())
}

/// Does the command only read? As `reading::only_reads` has it, with its variables and patterns taken as plain words,
/// and the programs that read nearly always.
fn only_looks(program: &str, rest: &[Word]) -> bool {
    let words = || rest.iter().map(|w| w.text.as_str());
    match program {
        "awk" | "gawk" | "mawk" => true,
        "sed" => !words().any(|w| {
            let short = w.strip_prefix('-').unwrap_or("");
            w.starts_with("--in-place")
                || short
                    .trim_start_matches(['n', 'E', 'r', 's', 'z', 'u'])
                    .starts_with('i')
        }),
        "git" => {
            let mut words = words();
            let mut next = words.next();
            while let Some(option) = next.filter(|w| w.starts_with('-')) {
                next = words.nth(usize::from(["-C", "-c"].contains(&option)));
            }
            next.is_some_and(|w| among(GIT_READS, w))
        }
        _ => {
            let quoted = words().map(|w| format!(" '{}'", w.replace('\'', "_")));
            reading::only_reads(&format!("{program}{}", quoted.collect::<String>()))
        }
    }
}

#[derive(Debug)]
struct Word {
    text: String,
    /// It has no variable, no pattern and no command inside, and its quotes are closed.
    sure: bool,
    /// It has no quote and no escape, so the shell may take it for a word of its own.
    bare: bool,
}

impl Word {
    fn is(&self, text: &str) -> bool {
        self.bare && self.text == text
    }
}

/// The commands read so far, and where in one the reader is.
#[derive(Default)]
struct Line {
    commands: Vec<Vec<Word>>,
    words: Vec<Word>,
    word: Option<Word>,
    /// The next word is where a redirection goes.
    target: bool,
    /// Before the `)` of a `case`'s pattern.
    pattern: bool,
    /// Inside `[[ ]]`.
    test: bool,
}

impl Line {
    fn word(&mut self) -> &mut Word {
        self.word.get_or_insert(Word {
            text: String::new(),
            sure: true,
            bare: true,
        })
    }

    fn end_word(&mut self) {
        let Some(word) = self.word.take() else { return };
        if std::mem::take(&mut self.target) {
            return;
        }
        if self.pattern {
            self.pattern = !word.is("esac");
            return;
        }
        self.test = word.is("[[") || (self.test && !word.is("]]"));
        self.words.push(word);
        if matches!(&self.words[..], [.., case, _, of] if case.is("case") && of.is("in")) {
            self.words.clear();
            self.pattern = true;
        }
    }

    fn end_command(&mut self) {
        self.end_word();
        self.target = false;
        if !self.words.is_empty() && !self.test {
            self.commands.push(std::mem::take(&mut self.words));
        }
    }
}

#[derive(Default)]
struct Reader<'a> {
    chars: &'a [char],
    at: usize,
    /// The ends of the heredocs whose text begins on the next line, and whether tabs may stand before them.
    heredocs: Vec<(String, bool)>,
    /// The functions the line makes.
    functions: Vec<String>,
}

impl Reader<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    /// Go over `c` if it is next.
    fn take(&mut self, c: char) -> bool {
        let is = self.peek() == Some(c);
        self.at += usize::from(is);
        is
    }

    /// The commands up to the end, or up to the `)` that ends a command inside a word (`depth` above 0); and whether the
    /// last of them was still open at the end of the line.
    fn read(&mut self, depth: usize) -> (Vec<Vec<Word>>, bool) {
        let (mut line, mut open) = (Line::default(), 0);
        if depth > DEEPEST {
            self.at = self.chars.len();
        }
        while let Some(c) = self.peek() {
            self.at += 1;
            match c {
                ' ' | '\t' | '\r' => line.end_word(),
                '\n' => {
                    line.end_command();
                    self.skip_heredocs();
                }
                ';' => {
                    line.end_command();
                    line.pattern |= self.take(';') || self.peek() == Some('&');
                }
                '&' if self.take('>') => {
                    self.take('>');
                    line.end_word();
                    line.target = true;
                }
                '&' | '|' => {
                    let _ = self.take(c) || (c == '|' && self.take('&'));
                    line.end_command();
                }
                '<' | '>' if line.test => line.end_word(),
                '<' | '>' => self.redirect(c, &mut line, depth),
                '#' if line.word.is_none() => self.to('\n'),
                '(' if line.pattern || line.test => line.end_word(),
                '(' => open += usize::from(self.group(&mut line, depth)),
                ')' if line.pattern => {
                    line.word = None;
                    line.pattern = false;
                }
                ')' if line.test => line.end_word(),
                ')' => {
                    line.end_command();
                    if open == 0 && depth > 0 {
                        return (line.commands, false);
                    }
                    open = open.saturating_sub(1);
                }
                '\'' => {
                    let from = self.at;
                    self.to('\'');
                    let word = line.word();
                    word.text.extend(&self.chars[from..self.at]);
                    word.bare = false;
                    word.sure &= self.take('\'');
                }
                '"' => self.quoted(line.word(), depth),
                '\\' if self.take('\n') => {}
                '\\' => self.escape(line.word()),
                '$' | '`' => self.inside(c, line.word(), depth),
                _ => {
                    let word = line.word();
                    word.text.push(c);
                    word.sure &= !"*?[{".contains(c);
                }
            }
        }
        let last_open = line.word.is_some() || !line.words.is_empty();
        line.test = false;
        line.end_command();
        (line.commands, last_open)
    }

    /// Go to the next `c`, or to the end.
    fn to(&mut self, c: char) {
        while self.peek().is_some_and(|n| n != c) {
            self.at += 1;
        }
    }

    fn escape(&mut self, word: &mut Word) {
        if let Some(c) = self.peek().filter(|c| *c != '\n') {
            word.text.push(c);
            word.bare = false;
        }
        self.at = (self.at + 1).min(self.chars.len());
    }

    fn quoted(&mut self, word: &mut Word, depth: usize) {
        word.bare = false;
        while let Some(c) = self.peek() {
            self.at += 1;
            match c {
                '"' => return,
                '\\' => self.escape(word),
                '$' | '`' => self.inside(c, word, depth),
                _ => word.text.push(c),
            }
        }
        word.sure = false;
    }

    /// A variable, or a command inside the word, which is not named.
    fn inside(&mut self, c: char, word: &mut Word, depth: usize) {
        word.sure = false;
        word.text.push('$');
        if c == '`' {
            self.to('`');
            self.at = (self.at + 1).min(self.chars.len());
        } else if self.take('{') {
            self.balance('{', '}');
        } else if self.take('(') {
            if self.take('(') {
                self.balance('(', ')');
                self.take(')');
            } else {
                self.read(depth + 1);
            }
        }
    }

    /// Go past the `close` that belongs to an `open` already read.
    fn balance(&mut self, open: char, close: char) {
        let mut deep = 1;
        while let Some(c) = self.peek().filter(|_| deep > 0) {
            self.at += 1;
            deep += i32::from(c == open) - i32::from(c == close);
        }
    }

    /// A `(` outside a word's quotes: the values of a list, a function the line makes, arithmetic, or a group of commands,
    /// for which it is true.
    fn group(&mut self, line: &mut Line, depth: usize) -> bool {
        if line.word.as_ref().is_some_and(|w| w.text.ends_with('=')) {
            self.read(depth + 1);
            return false;
        }
        if self.take('(') {
            self.balance('(', ')');
            self.take(')');
            return false;
        }
        line.end_word();
        let from = self.at;
        while self.take(' ') {}
        if self.take(')') {
            self.functions.extend(line.words.pop().map(|w| w.text));
            line.words.clear();
            return false;
        }
        self.at = from;
        line.end_command();
        true
    }

    fn redirect(&mut self, c: char, line: &mut Line, depth: usize) {
        if self.take('(') {
            line.word().sure = false;
            self.read(depth + 1);
            return;
        }
        // `2>`: which output it is.
        let number = |w: &Word| w.bare && w.text.chars().all(|c| c.is_ascii_digit());
        if line.word.as_ref().is_some_and(number) {
            line.word = None;
        }
        line.end_word();
        if c == '<' && self.take('<') {
            if !self.take('<') {
                return self.heredoc();
            }
        } else {
            let _ = self.take('>') || self.take('|') || self.take('&');
        }
        line.target = true;
    }

    fn heredoc(&mut self) {
        let tabs = self.take('-');
        while self.take(' ') {}
        let mut end = String::new();
        while let Some(c) = self.peek().filter(|c| !" \t\n;|&<>()".contains(*c)) {
            self.at += 1;
            if !"'\"\\".contains(c) {
                end.push(c);
            }
        }
        self.heredocs.push((end, tabs));
    }

    fn skip_heredocs(&mut self) {
        for (end, tabs) in std::mem::take(&mut self.heredocs) {
            while self.at < self.chars.len() {
                let from = self.at;
                self.to('\n');
                let text: String = self.chars[from..self.at].iter().collect();
                self.take('\n');
                if text == end || (tabs && text.trim_start_matches('\t') == end) {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each line with its names, joined by `, `; a `?` where it is not sure of all of it.
    #[test]
    fn a_line_is_named_by_its_commands_and_says_less_where_it_is_not_sure() {
        for (line, want) in [
            ("cd app && cargo fmt --check && cargo test 2>&1 | tail -5", "cargo fmt, cargo test"),
            ("timeout 600 cargo test -p x | tail", "cargo test"),
            ("grep -rn a . | head", ""),
            ("FOO=1 bash tools/build.sh > out.txt", "build.sh"),
            ("cd app", ""),
            ("sleep 5; FOO=1", ""),
            ("make; npm install; make && /usr/bin/make -j4", "make, npm install"),
            // A program that runs a file.
            ("python3 scripts/count.py --all", "count.py"),
            ("python3 -u scripts/count.py; ./tools/build.sh all", "count.py, build.sh"),
            ("python3 -m unittest test_a", "python3 -m unittest"),
            ("python3 -c 'import os; print(1)'", "python3"),
            ("python3 - <<'EOF'\nit's = \"a; make\nEOF\ncargo build", "python3, cargo build"),
            ("node --import ./a.mjs b.mjs", "node"),
            ("npx tsc; bun run build", "npx tsc, bun run"),
            // What only reads, also with a variable or a pattern.
            ("cat $f *.rs; sort \"$f\"; rg \"$x\" .; sed 's/a/b/' f; awk '{print $1}' f; find . -name '*.rs'", ""),
            ("git -C $d log --oneline; git diff; git status", ""),
            ("sed -n -i 's/a/b/' f; find src -delete; git commit -m x", "sed, find, git commit"),
            // Groups, loops, tests and functions.
            ("for f in a b; do node $f.mjs; done", "node"),
            ("if ! cargo test; then (cd x; make all) fi", "cargo test, make all"),
            ("{ cargo build; } 2>&1 | tee out & cargo doc", "cargo build, tee, cargo doc"),
            ("run() { cargo test; }; run a; run b", "cargo test"),
            ("function run { make; }; run", "make"),
            ("case $x in\n start|on) make up;;\n *) npm test ;;\nesac; make", "make up, npm test, make"),
            ("[[ -f a && b < c ]] && make", "make"),
            ("a=(cargo test); ((n = 1 << 2)); make", "make"),
            // What stands inside a word, comments and heredocs.
            ("git commit -m \"$(cat <<'EOF'\ndon't (make; it\nEOF\n)\" && make", "git commit, make"),
            ("X=`npm test` make # cargo test\n# make b", "make"),
            ("cat > a.sh <<-END\n\tcargo test\n\tEND\nnpm ci", "npm ci"),
            ("cargo \\\n  test", "cargo test"),
            ("diff <(npm ls) b; make <<< 'x y'", "make"),
            ("make $((1 << 2)); npm ci", "make, npm ci"),
            // Not sure: it says less.
            ("$CARGO test", "?"),
            ("$HOME/bin/tool run; \"a b\" c", "?"),
            ("$X y && cargo test", "cargo test?"),
            ("npm $cmd; cargo \"te st\"; node $f.mjs", "npm, cargo, node"),
            ("env -S 'make a'", "?"),
            ("make 'all", "make"),
            ("ma'ke", "?"),
            ("$(echo make) all", "?"),
            // No path, argument or address.
            ("ssh me@host; curl example.com; psql people; foo a/b; foo b.txt; pytest tests", "ssh, curl, psql, foo, pytest"),
            ("tool abcdefghijklmnopqrstuvwxyz123", "tool"),
            // Kept in part: its last command is left out, unless only its text was cut.
            ("make; cargo te… (9 more bytes not shown)", "make?"),
            ("cargo te… (9 more bytes not shown)", "?"),
            ("python3 - <<EOF\nimport o… (9 more bytes not shown)", "python3?"),
        ] {
            let got = named(line);
            let unsure = if got.unsure { "?" } else { "" };
            assert_eq!(got.names.join(", ") + unsure, want, "{line}");
        }
        // Whatever stands there, it comes to an end.
        let deep = [
            "$(",
            "(",
            "\"$(",
            "<(",
            "a=(",
            "`",
            "${",
            "<<",
            "\\",
            "case x in ",
        ];
        for part in deep {
            named(&part.repeat(3000));
        }
    }
}
