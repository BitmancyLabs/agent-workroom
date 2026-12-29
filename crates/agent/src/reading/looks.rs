//! Wider look-only command check for sandboxed read-only turns (`access: read` with the sandbox on).
//! Reuses [`super::split`] and [`super::reads`]; does not change [`super::only_reads`] or [`super::parts`].

use super::{only_reads, reads, split, Word, CAREFUL, PLAIN};

const GIT_LOOKS: &str = "log diff show status blame grep ls-files ls-tree rev-parse rev-list describe shortlog cat-file merge-base name-rev check-ignore";
const GIT_O_LONG: [&str; 5] = ["--oneline", "--only-matching", "--others", "--or", "--ours"];
pub const UNREADABLE_LINE: &str = "It has a variable, a command inside the line, an escape, a comment, a group, a background job or output to a file.";

/// Result of checking a shell line against the look-only list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// Allowed; `uses_git` is true when any command in the line runs `git`.
    Ok { uses_git: bool },
    /// Refused, with a single-line reason naming what stopped it.
    Refused(String),
}

/// Does `line` only look? Takes all that [`only_reads`] takes, plus safe `git`, `awk` and `xargs` calls, and
/// non-option patterns. Variables, assignments, `$( )`, escapes and comments are refused as in [`only_reads`].
pub fn looks(line: &str) -> Look {
    if only_reads(line) {
        return Look::Ok { uses_git: false };
    }
    let Some(cmds) = split(line) else {
        return Look::Refused(UNREADABLE_LINE.into());
    };
    if cmds.is_empty() {
        return Look::Refused("There is no command to check.".into());
    }
    let mut uses_git = false;
    for cmd in &cmds {
        match check_cmd(cmd) {
            Ok(git) => uses_git |= git,
            Err(why) => return Look::Refused(format!("{why}.")),
        }
    }
    Look::Ok { uses_git }
}

fn has_glob(w: &Word) -> bool {
    w.expands && w.text != "{}"
}

fn glob_ok(w: &Word) -> bool {
    !has_glob(w)
        || w.text
            .chars()
            .next()
            .is_some_and(|c| !matches!(c, '-' | '+' | '*' | '?' | '[' | '{'))
}

fn clip(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(120)
        .collect()
}

fn check_cmd(words: &[Word]) -> Result<bool, String> {
    let Some((prog, args)) = words.split_first() else {
        return Err("There is no command to check".into());
    };
    if has_glob(prog) {
        return Err(format!("`{}` expands as a pattern", clip(&prog.text)));
    }
    match prog.text.as_str() {
        "for" | "while" | "until" | "select" => Err("A loop is not allowed".into()),
        "if" | "elif" | "else" | "fi" | "case" | "esac" => {
            Err("A conditional is not allowed".into())
        }
        "function" => Err("A function is not allowed".into()),
        n if PLAIN.contains(&n) => Ok(false),
        "git" => check_git(args).map(|()| true),
        "awk" | "gawk" | "mawk" => check_awk(prog.text.as_str(), args).map(|()| false),
        "xargs" => check_xargs(args).map(|()| false),
        n if CAREFUL.contains(&n) => check_careful(n, words).map(|()| false),
        n => Err(format!("`{}` is not a command that only reads", clip(n))),
    }
}

fn check_git(args: &[Word]) -> Result<(), String> {
    let i = args
        .iter()
        .take_while(|w| !has_glob(w) && matches!(w.text.as_str(), "--no-pager" | "-P"))
        .count();
    let Some(sub) = args.get(i).filter(|w| !has_glob(w)) else {
        return Err("`git` needs a plain subcommand".into());
    };
    let sub = sub.text.as_str();
    if sub == "--version" && i + 1 == args.len() {
        return Ok(());
    }
    if !GIT_LOOKS.split(' ').any(|s| s == sub) {
        return Err(format!("`git {}` is not allowed", clip(sub)));
    }
    for w in &args[i + 1..] {
        let t = w.text.as_str();
        if !glob_ok(w) {
            return Err(format!("`{}` may become an option in `git`", clip(t)));
        }
        let bad = (t.starts_with("--o") && !GIT_O_LONG.contains(&t))
            || ["--ext", "--textc", "--filter", "--show-s"]
                .iter()
                .any(|p| t.starts_with(p))
            || (t.contains('%') && t.contains('G'))
            || t.starts_with("-O")
            || (sub == "grep" && t.starts_with('-') && !t.starts_with("--") && t.contains('O'));
        if bad {
            return Err(format!("Option `{}` is not allowed for `git`", clip(t)));
        }
    }
    Ok(())
}

fn check_awk(name: &str, args: &[Word]) -> Result<(), String> {
    let (mut i, mut after_dd, mut has_prog) = (0, false, false);
    while let Some(w) = args.get(i) {
        if !after_dd && !has_glob(w) && w.text == "--" {
            after_dd = true;
        } else if !after_dd && w.text.starts_with('-') {
            if has_glob(w) {
                return Err(format!(
                    "Option `{}` is not allowed for `{name}`",
                    clip(&w.text)
                ));
            }
            if matches!(w.text.as_str(), "-F" | "-v") {
                if !args.get(i + 1).is_some_and(|v| !has_glob(v)) {
                    return Err(format!(
                        "Option `{}` in `{name}` needs a plain value",
                        w.text
                    ));
                }
                i += 1;
            } else if !(w.text.starts_with("-F") || w.text.starts_with("-v")) {
                return Err(format!(
                    "Option `{}` is not allowed for `{name}`",
                    clip(&w.text)
                ));
            }
        } else if !has_prog {
            if has_glob(w) {
                return Err(format!("`{name}`'s program must be a plain word"));
            }
            check_awk_prog(name, &w.text)?;
            has_prog = true;
        } else if !glob_ok(w) {
            return Err(format!(
                "`{}` may become an option in `{name}`",
                clip(&w.text)
            ));
        }
        i += 1;
    }
    has_prog
        .then_some(())
        .ok_or_else(|| format!("`{name}` needs a program"))
}

fn check_awk_prog(name: &str, prog: &str) -> Result<(), String> {
    for bad in ["system", "getline", "@"] {
        if prog.contains(bad) {
            return Err(format!("`{bad}` is not allowed in `{name}`"));
        }
    }
    let (b, mut i, mut saw_print) = (prog.as_bytes(), 0, false);
    while i < b.len() {
        match b[i] {
            b'|' if b.get(i + 1) == Some(&b'|') => i += 2,
            b'|' => return Err(format!("`|` is not allowed in `{name}`")),
            b'>' if saw_print && b.get(i + 1) == Some(&b'=') => i += 2,
            b'>' if saw_print => return Err(format!("Output to a file in `{name}`")),
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let s = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                saw_print |= matches!(&prog[s..i], "print" | "printf");
            }
            _ => i += 1,
        }
    }
    Ok(())
}

fn check_xargs(args: &[Word]) -> Result<(), String> {
    let mut i = 0;
    while let Some(w) = args.get(i) {
        if !has_glob(w) && w.text == "--" {
            i += 1;
            break;
        }
        if !w.text.starts_with('-') {
            break;
        }
        if (has_glob(w) && w.text != "-I{}") || w.text.len() < 2 {
            return Err(format!(
                "Option `{}` is not allowed for `xargs`",
                clip(&w.text)
            ));
        }
        let mut chars = w.text[1..].chars();
        while let Some(c) = chars.next() {
            let rest = chars.as_str();
            let mut val = || -> Result<String, String> {
                if !rest.is_empty() {
                    return Ok(rest.into());
                }
                i += 1;
                args.get(i)
                    .filter(|n| !has_glob(n))
                    .map(|n| n.text.clone())
                    .ok_or_else(|| format!("Option `-{c}` in `xargs` needs a plain value"))
            };
            match c {
                '0' | 'r' => {}
                'n' | 'L' | 'P' if matches!(val(), Ok(v) if !v.is_empty() && v.bytes().all(|d| d.is_ascii_digit())) => {
                    break
                }
                'n' | 'L' | 'P' => return Err(format!("Option `-{c}` in `xargs` needs a number")),
                'd' => {
                    val()?;
                    break;
                }
                'I' if val()? == "{}" => break,
                'I' => return Err("Option `-I` in `xargs` takes only `{}`".into()),
                _ => {
                    return Err(format!(
                        "Option `{}` is not allowed for `xargs`",
                        clip(&w.text)
                    ))
                }
            }
        }
        i += 1;
    }
    match args.get(i) {
        Some(p) if !has_glob(p) && PLAIN.contains(&p.text.as_str()) => Ok(()),
        Some(p) => Err(format!("`xargs {}` is not allowed", clip(&p.text))),
        None => Err("`xargs` needs a plain program".into()),
    }
}

fn check_careful(name: &str, words: &[Word]) -> Result<(), String> {
    let (mut after_dd, mut prev_opt) = (false, false);
    for w in &words[1..] {
        if name == "uniq" && has_glob(w) {
            return Err(format!(
                "`{}` expands as a pattern in `uniq`",
                clip(&w.text)
            ));
        }
        if !after_dd && !has_glob(w) && w.text == "--" {
            (after_dd, prev_opt) = (true, false);
            continue;
        }
        let is_opt = !after_dd && (w.text.starts_with('-') || w.text.starts_with('+'));
        if ((is_opt || prev_opt) && has_glob(w)) || !glob_ok(w) {
            return Err(format!(
                "`{}` may become an option in `{name}`",
                clip(&w.text)
            ));
        }
        prev_opt = name == "find"
            && is_opt
            && !matches!(w.text.as_str(), "-not" | "-o" | "-a" | "-and" | "-or");
    }
    let plain: Vec<Word> = words
        .iter()
        .map(|w| Word {
            text: w.text.clone(),
            expands: false,
        })
        .collect();
    reads(&plain)
        .then_some(())
        .ok_or_else(|| format!("That use of `{name}` is not allowed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_and_refused_lines() {
        let ok = "git log --oneline -5 -- a.rs | head\ngit diff HEAD~1 HEAD -- src/\ngit show HEAD:a.rs | sed -n '1,40p'\ngit log -S 'only_reads' --oneline\ngit log -p --follow a.rs 2>/dev/null | grep -n x\ngit status --short\ngit grep -n x -- '*.rs'\ngit --version\ngit --no-pager -P status\ngit diff src/*.rs\nawk -F: '$3 > 5 {print $1}' a\nawk 'NR>=10 && NR<=20' a\nawk -F: -v k=1 '{if ($3 >= k) print $1}' a\ngit ls-files | xargs grep -ln x\nxargs -0 -r -n 5 -I {} grep -l {}\nls -la";
        for line in ok.lines() {
            let want_git = line.starts_with("git ");
            assert_eq!(looks(line), Look::Ok { uses_git: want_git }, "{line:?}");
        }
        let refused = concat!(
            "make\ncargo\nnpm\npython\nnode\nsh -c x\nbash -c x\nenv\nsudo\ntee\ncp\nmv\nrm\ntouch\ncurl\n",
            "git log --output=x\ngit log --output x\ngit log --outp x\ngit rev-list --output=x HEAD\ngit log \"--out\"put=x\n",
            "git diff --ext-diff\ngit log --show-signature\ngit log --format=%G?\ngit grep -Oless x\ngit grep -nOless x\n",
            "git grep --op=x y\ngit -c core.pager=x log\ngit -C /x log\ngit checkout -- a\ngit add -N a\ngit stash\n",
            "git log *\ngit log $x\ngit diff \"$x\"\ngit diff $B..HEAD\ngit log > a\ngit log | tee a\n",
            "awk '{print > \"a\"}'\nawk 'BEGIN{system(\"x\")}'\nawk '{print | \"sh\"}'\nawk 'BEGIN{f=\"sys\" \"tem\"; @f(\"x\")}'\n",
            "awk -f p.awk a\nawk -v $x '{print}' a\nawk {print} a\nxargs rm\nxargs sh -c x\nxargs git log\nxargs sort\nxargs sed -n 1p\n",
            "find . -exec cat {} +\nfind . \\-delete\nfind $X\nfind \"$X\"\nfind . -name src/*.rs\nsort $X a\nsort *\n$X a\n",
            "echo $(rm a)\necho \"$(echo $(rm a))\"\necho $(git log --output=x)\nPATH=x; ls\nGIT_EXTERNAL_DIFF=a; git diff\nx=1 ls\n",
            "echo ${x@P}\necho $((n+1))\nfor x in a; do ls; done\nif true; then ls; fi\nf() { ls; }\n(ls)\n{ ls; }\nls &\ncat <<EOF\nls 2>file\n",
            "B=$(git merge-base HEAD main); echo $B\ngit show \"HEAD:$f\"\ngit log -- $f\ngrep -rn \"$x\" src\ngrep -n foo\\.bar a\n",
            "find . \\( -name a -o -name b \\)\nls # what is there",
        );
        for line in refused.lines().chain(["ls # ok\nrm b"]) {
            let Look::Refused(why) = looks(line) else {
                panic!("{line:?} should be refused")
            };
            assert!(!why.is_empty() && !why.contains('\n'), "{line:?}: {why:?}");
        }
        assert_eq!(
            looks("make"),
            Look::Refused("`make` is not a command that only reads.".into())
        );
        assert_eq!(looks("ls 2>file"), Look::Refused(UNREADABLE_LINE.into()));
    }

    #[test]
    fn git_checks_after_double_dash() {
        for line in ["git diff -- '*.rs'", "git diff -- src/*.rs"] {
            assert_eq!(looks(line), Look::Ok { uses_git: true }, "{line:?}");
        }
        for line in [
            "git grep -e -- -Oless x",
            "git diff --no-index -S -- --output=x a b",
            "git blame -L -- --output=x a",
            "git diff -- *.rs",
        ] {
            assert!(matches!(looks(line), Look::Refused(_)), "{line:?}");
        }
    }

    #[test]
    fn uniq_refuses_patterns() {
        for line in ["uniq a*", "uniq -- a*"] {
            assert!(matches!(looks(line), Look::Refused(_)), "{line:?}");
        }
    }

    #[test]
    fn git_refuses_percent_with_g() {
        for line in ["git log --format=%h", "git log -S G"] {
            assert_eq!(looks(line), Look::Ok { uses_git: true }, "{line:?}");
        }
        for line in [
            "git log --format=%+G?",
            "git log --format=%-G?",
            "git log '--format=% G?'",
        ] {
            assert!(matches!(looks(line), Look::Refused(_)), "{line:?}");
        }
    }

    #[test]
    fn xargs_allows_joined_i_braces() {
        assert_eq!(looks("xargs -I{} grep x {}"), Look::Ok { uses_git: false });
    }
}
