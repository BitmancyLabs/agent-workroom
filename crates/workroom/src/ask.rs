//! Asking a program on this machine something (its version, whether it is signed in): it is run with no input, what
//! it prints is read up to a bound, and it is stopped when it takes too long (`worktree::wait`).

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use worktree::wait::{wait_bounded, Drain, Waited};

/// The most of each of a program's two outputs that is kept. The rest is read and dropped, so a program that prints
/// more is not left waiting for a reader.
pub const MAX_ANSWER: u64 = 64 << 10;

/// How the error of a program that was stopped for taking too long begins.
pub const NO_ANSWER: &str = "it did not answer within";

/// What a program printed and how it ended.
pub struct Printed {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

/// Run `program` with `args` and no input, `env` set on top of this program's own, in `dir` when one is given, and
/// read what it prints, waiting at most `wait`.
pub fn ask(
    program: &Path,
    args: &[&str],
    wait: Duration,
    env: &[(&str, String)],
    dir: Option<&Path>,
) -> Result<Printed, String> {
    ask_up_to(program, args, wait, env, dir, MAX_ANSWER)
}

/// [`ask`], keeping up to `max` bytes of each output instead of [`MAX_ANSWER`]: for an answer known to be long (a CI
/// job's log), whose end matters.
pub fn ask_up_to(
    program: &Path,
    args: &[&str],
    wait: Duration,
    env: &[(&str, String)],
    dir: Option<&Path>,
    max: u64,
) -> Result<Printed, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    // Read while it runs: a program that prints more than a pipe holds would otherwise wait for a reader.
    let stdout = Drain::start(child.stdout.take(), max);
    let stderr = Drain::start(child.stderr.take(), max);
    let started = Instant::now();
    let status = match wait_bounded(&mut child, wait, None, |_| {}).map_err(|e| e.to_string())? {
        Waited::Ended(status) => status,
        Waited::TimedOut | Waited::Stopped => {
            return Err(format!("{NO_ANSWER} {} seconds", wait.as_secs()))
        }
    };
    // A program it started may hold an output open after it ended: their ends are waited for while the time lasts,
    // and at least a second; what was read is kept either way.
    let until = (started + wait).max(Instant::now() + Duration::from_secs(1));
    let left = || until.saturating_duration_since(Instant::now());
    let stdout = stdout.text(left());
    let stderr = stderr.text(left());
    Ok(Printed {
        status,
        stdout,
        stderr,
    })
}

/// Run a program with no input and read the first line it prints, waiting at most `wait`.
pub fn first_line(program: &Path, args: &[&str], wait: Duration) -> Result<String, String> {
    let Printed {
        status,
        stdout,
        stderr,
    } = ask(program, args, wait, &[], None)?;
    let mut out = stdout;
    out.push_str(&stderr);
    let line = out
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string();
    if status.success() {
        Ok(line)
    } else {
        Err(if line.is_empty() {
            format!("it ended with {status}")
        } else {
            line
        })
    }
}

/// How long a program that gave its answer to [`ask_in_words`] is left to end by itself, its input closed: long enough
/// to finish writing a file of its own, such as a sign-in it renewed to answer.
const LET_END: Duration = Duration::from_secs(5);
/// The most of a program's output that [`ask_in_words`] reads for its answer.
const MAX_WORDS: usize = 1 << 20;

/// Ask a program that answers on its standard output what it is sent on its standard input: `say` is written, and
/// what it prints is given to `read`, all of it so far each time more comes, until `read` finds the answer or `wait`
/// is up. Its input stays open until then, as such a program ends when its input does. At most [`MAX_WORDS`] bytes are
/// read; its errors are dropped.
pub fn ask_in_words<T>(
    program: &Path,
    args: &[&str],
    wait: Duration,
    env: &[(&str, String)],
    dir: &Path,
    say: &str,
    read: impl Fn(&[u8]) -> Option<T>,
) -> Result<T, String> {
    let mut child = Command::new(program)
        .args(args)
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let until = Instant::now() + wait;
    let mut input = child.stdin.take();
    // A program that ended already says so by its output's end, below.
    if let Some(input) = input.as_mut() {
        let _ = input.write_all(say.as_bytes()).and_then(|()| input.flush());
    }
    let (tx, printed) = mpsc::channel();
    if let Some(mut out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            // Read to its end, also once nobody listens: the program is never left waiting for a reader.
            while let Ok(n @ 1..) = out.read(&mut buf) {
                let _ = tx.send(buf[..n].to_vec());
            }
        });
    }
    let mut heard = Vec::new();
    let answer = loop {
        match printed.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(more) => {
                heard.extend(more);
                if let Some(answer) = read(&heard) {
                    break Ok(answer);
                }
                if heard.len() > MAX_WORDS {
                    break Err("its answer is too long".to_string());
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                break Err(format!(
                    "it did not answer within {} seconds",
                    wait.as_secs()
                ))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break Err("it ended without an answer".to_string())
            }
        }
    };
    drop(input);
    let _ = wait_bounded(&mut child, LET_END, None, |_| {});
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_words(body: &str, wait: u64) -> Result<String, String> {
        ask_in_words(
            Path::new("/bin/sh"),
            &["-c", body],
            Duration::from_secs(wait),
            &[("ASKED", "yes".into())],
            Path::new("/"),
            "a question\n",
            |heard| {
                let text = String::from_utf8_lossy(heard);
                text.lines()
                    .find_map(|l| l.strip_prefix("answer: ").map(String::from))
            },
        )
    }

    #[test]
    fn a_program_asked_in_words_keeps_its_input_until_it_answered_and_then_ends() {
        // It ends only when its input does, as the real programs do: the answer does not wait for that.
        let started = Instant::now();
        let said = in_words(
            "read q; echo hello; echo \"answer: $q $ASKED $(pwd)\"; cat >/dev/null",
            20,
        );
        assert_eq!(said, Ok("a question yes /".into()));
        assert!(started.elapsed() < LET_END, "{:?}", started.elapsed());
    }

    #[test]
    fn a_program_asked_in_words_that_gives_no_answer_says_why() {
        assert_eq!(
            in_words("cat >/dev/null", 1),
            Err("it did not answer within 1 seconds".into())
        );
        assert_eq!(
            in_words("echo no; exit 2", 20),
            Err("it ended without an answer".into())
        );
        assert_eq!(
            in_words("head -c 2000000 /dev/zero; cat >/dev/null", 20),
            Err("its answer is too long".into())
        );
    }

    fn read_text(bytes: Vec<u8>) -> String {
        Drain::start(Some(std::io::Cursor::new(bytes)), MAX_ANSWER).text(Duration::from_secs(5))
    }

    #[test]
    fn printed_text_is_kept_when_it_is_cut_mid_character_or_is_not_utf8() {
        let mut cut = "a".repeat(MAX_ANSWER as usize - 1).into_bytes();
        cut.extend("é and more".as_bytes());
        let text = read_text(cut);
        assert_eq!(text.len(), MAX_ANSWER as usize - 1 + '\u{FFFD}'.len_utf8());
        assert!(text.starts_with("aaa") && text.ends_with('\u{FFFD}'));
        let text = read_text(b"version 1.2 \xff ok\n".to_vec());
        assert_eq!(text, "version 1.2 \u{FFFD} ok\n");
    }

    #[test]
    fn what_is_printed_is_kept_up_to_the_bound_and_the_program_is_not_held_up() {
        // Four times the bound on each output: more than a pipe holds, so a reader that stopped would leave it
        // waiting until the time ran out.
        let much = MAX_ANSWER * 4;
        let p = ask(
            Path::new("/bin/sh"),
            &[
                "-c",
                &format!("head -c {much} /dev/zero | tr '\\0' a; head -c {much} /dev/zero | tr '\\0' b >&2"),
            ],
            Duration::from_secs(20),
            &[],
            None,
        )
        .unwrap();
        assert!(p.status.success());
        assert_eq!(p.stdout.len() as u64, MAX_ANSWER);
        assert_eq!(p.stderr.len() as u64, MAX_ANSWER);
        assert!(p.stdout.bytes().all(|b| b == b'a') && p.stderr.bytes().all(|b| b == b'b'));
    }

    #[test]
    fn it_runs_where_and_with_what_it_is_told() {
        let p = ask(
            Path::new("/bin/sh"),
            &["-c", "pwd; echo \"$ASKED\""],
            Duration::from_secs(5),
            &[("ASKED", "yes".into())],
            Some(Path::new("/")),
        )
        .unwrap();
        assert_eq!(p.stdout, "/\nyes\n");
    }

    #[test]
    fn a_program_that_leaves_something_running_on_its_output_is_answered_when_it_ends() {
        // What it started holds both outputs open for half a minute; the answer comes once the time asked for is up
        // at the latest, with what was printed.
        let started = Instant::now();
        let p = ask(
            Path::new("/bin/sh"),
            &["-c", "echo version 1; sleep 30 &"],
            Duration::from_secs(2),
            &[],
            None,
        )
        .unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        assert!(p.status.success());
        assert_eq!(p.stdout, "version 1\n");
    }

    #[test]
    fn a_program_that_is_not_there_is_a_failure_with_words() {
        let e = first_line(
            Path::new("/nonexistent/program"),
            &[],
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert!(!e.is_empty());
        let e = first_line(
            Path::new("/bin/sh"),
            &["-c", "echo nope >&2; exit 3"],
            Duration::from_secs(5),
        )
        .unwrap_err();
        assert_eq!(e, "nope");
        let e = first_line(
            Path::new("/bin/sh"),
            &["-c", "sleep 5"],
            Duration::from_millis(200),
        )
        .unwrap_err();
        assert!(e.contains("did not answer"), "{e}");
    }
}
