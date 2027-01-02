//! Area: Checks.
//!
//! What a list of a commit's checks says, as gh gives it: how they ended, which failed by themselves, and which file of
//! the change a failed one names.

use super::words::took_words;
use super::*;

/// The ends of a check run that the code it ran can have caused: sent back to the agent.
pub(super) const FAILED: [&str; 2] = ["failure", "timed_out"];
/// The ends of a check run that are not a pass and that the code did not cause: the check ends with an error.
const NOT_RUN: [&str; 4] = ["cancelled", "action_required", "startup_failure", "stale"];
/// The one of them that a job of a workflow can end with, and so the one a job that reports on the others can echo.
const CANCELLED: &str = "cancelled";
/// The ends of a check run that say nothing was checked.
const NOTHING: [&str; 2] = ["skipped", "neutral"];
/// The longest a failed run lasts that can be the echo of one that did not run to its end ([`verdict`]): a job that
/// only reports on the others takes seconds, one that builds or tests takes longer.
const ECHO_SECS: i64 = 120;
/// gh's answers about a commit's check runs and suites, a line each (its `--jq`).
pub(super) const RUNS_JQ: &str = r#".check_runs[] | [.id, .name, .status, (.conclusion // ""), (.html_url // ""), ((.started_at // "") | (fromdateiso8601? // 0)), ((.completed_at // "") | (fromdateiso8601? // 0)), (.check_suite.id // 0)] | @tsv"#;
pub(super) const SUITES_JQ: &str =
    r#".check_suites[] | select(.latest_check_runs_count > 0) | .status"#;
/// gh's answer about a commit's workflow runs, a line each: the run's number and how far it is. Only those of a branch
/// that Workroom pushed ([`CI_BRANCH`]).
pub(super) const WORKFLOW_RUNS_JQ: &str = r#".workflow_runs[] | select((.head_branch // "") | startswith("workroom-check/")) | [.id, .status] | @tsv"#;

/// The workflow runs in gh's lines ([`WORKFLOW_RUNS_JQ`]: a number and how far the run is): each one's number, and
/// whether it has ended.
pub(super) fn runs_made(lines: &str) -> Vec<(String, bool)> {
    lines
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(id, _)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .map(|(id, status)| (id.to_string(), status == "completed"))
        .collect()
}

/// How far a check is: a job that has a conclusion and an end is over, whatever its status says (GitHub leaves one of
/// a run that ended at `in_progress`); else by GitHub's status, where any but `completed` and `in_progress` waits. In
/// the order in which one of them says how all stand (`clocks::stand_of`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Stage {
    Ended,
    Waits,
    Runs,
}

impl Stage {
    pub(super) fn ended(self) -> bool {
        self == Stage::Ended
    }
}

/// One check of a commit: its id, name, how far it is, how it ended, its page, and when it began, when it ended and
/// which suite (one run of one workflow) it belongs to (0: not known).
pub(super) type Run = (i64, String, Stage, String, String, (i64, i64, i64));

/// The checks of a commit, from gh's lines ([`RUNS_JQ`]), in the order they ended; None when a line is not one. GitHub
/// gives the newest first: often a job that waits for the others and only says that one of them failed.
pub(super) fn runs_of(lines: &str) -> Option<Vec<Run>> {
    let mut runs: Vec<Run> = lines
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let [id, name, status, conclusion, page, began, ended, suite] = f[..] else {
                return None;
            };
            let (began, ended, suite) = (
                began.parse().ok()?,
                ended.parse().ok()?,
                suite.parse().ok()?,
            );
            // Ended where GitHub has given both a way of ending and the time of it, though its status still says
            // that it runs.
            let over = !conclusion.is_empty() && ended > 0;
            Some((
                id.parse().ok()?,
                name.replace("\\t", " ").replace("\\n", " "),
                if over {
                    Stage::Ended
                } else {
                    match status {
                        "completed" => Stage::Ended,
                        "in_progress" => Stage::Runs,
                        _ => Stage::Waits,
                    }
                },
                conclusion.to_string(),
                page.to_string(),
                (began, ended, suite),
            ))
        })
        .collect::<Option<_>>()?;
    // One that goes on, or does not say when it ended, comes last.
    runs.sort_by_key(|r| match r.5 .1 {
        0 => i64::MAX,
        ended => ended,
    });
    Some(runs)
}

/// The failed runs of a commit, apart: those that failed by themselves, and the echoes. A job that only reports
/// whether all the others passed fails when one of them was cancelled. It belongs to the same suite (one run of one
/// workflow), began only when the cancelled one and everything else of the suite that ran was over, and took no time.
/// Such a failure is taken to say nothing of the commit's code: taken, because a job that really tests and fails that
/// fast as the last of its suite looks the same, so the person is shown it.
pub(super) fn failed_apart(runs: &[Run]) -> (Vec<&Run>, Vec<&Run>) {
    let failed = |r: &Run| FAILED.contains(&r.3.as_str());
    let echo = |r: &&Run| {
        let (began, ended, suite) = r.5;
        let short = began > 0 && ended >= began && ended - began <= ECHO_SECS;
        // What else of its suite ran: a skipped one did not, and another failed one may be a report like it.
        let mut others = runs
            .iter()
            .filter(|o| o.5 .2 == suite && !failed(o) && !NOTHING.contains(&o.3.as_str()));
        let cancelled = others.clone().any(|o| o.3 == CANCELLED);
        let over = others.all(|o| o.2.ended() && o.5 .1 > 0 && o.5 .1 <= began);
        short && suite > 0 && cancelled && over
    };
    let (echoes, own): (Vec<&Run>, Vec<&Run>) = runs.iter().filter(|r| failed(r)).partition(echo);
    (own, echoes)
}

/// The jobs that were cancelled, each with how long it had run, for the person; None where none was, or where something
/// else than `jobs`, those of GitHub's own, failed.
pub(super) fn cancelled_words(runs: &[Run], jobs: &[Run]) -> Option<String> {
    let of_others = |r: &Run| workflow_run(r).is_none() && FAILED.contains(&r.3.as_str());
    let words: Vec<String> = jobs
        .iter()
        .filter(|r| r.3 == CANCELLED)
        .map(|(_, name, .., (began, ended, _))| match ended - began {
            ran if *began > 0 && ran > 0 => {
                format!("{name}, cancelled after {}", took_words(ran))
            }
            _ => format!("{name}, cancelled"),
        })
        .collect();
    (!words.is_empty() && !runs.iter().any(of_others)).then(|| clip(&words.join("; "), 200))
}

/// How a commit's checks ended, once every one has: the state of the check and why.
pub(super) fn verdict(runs: &[Run]) -> (&'static str, String) {
    let names = |rs: &[&Run]| {
        rs.iter()
            .map(|r| format!("{} {}", r.1, r.3))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let not_run: Vec<&Run> = runs
        .iter()
        .filter(|r| NOT_RUN.contains(&r.3.as_str()))
        .collect();
    let (own, echoes) = failed_apart(runs);
    let failed: Vec<&Run> = runs
        .iter()
        .filter(|r| FAILED.contains(&r.3.as_str()))
        .collect();
    if !own.is_empty() {
        let only: Vec<&str> = failed.iter().map(|r| r.1.as_str()).collect();
        return (
            "failed",
            format!(
                "in the project's CI, {} of {} checks did not pass ({})",
                failed.len(),
                runs.len(),
                only.join(", ")
            ),
        );
    }
    if !not_run.is_empty() {
        let ends = if echoes.is_empty() {
            ": not something the commit's code did, so nothing was sent to the agent".to_string()
        } else {
            format!(
                ", and {} failed once the others were over ({}), which Workroom takes to be only a report of that: nothing was sent to the agent",
                echoes.len(),
                echoes
                    .iter()
                    .map(|r| r.1.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        return (
            "error",
            format!(
                "in the project's CI, {} of {} checks did not run to an end ({}){ends}",
                not_run.len(),
                runs.len(),
                names(&not_run)
            ),
        );
    }
    if runs.iter().all(|r| NOTHING.contains(&r.3.as_str())) {
        return (
            "error",
            format!(
                "in the project's CI, every one of its {} checks was skipped: nothing was checked",
                runs.len()
            ),
        );
    }
    ("passed", String::new())
}

/// What the check's output says of each run that was taken for the report of a cancelled one ([`failed_apart`]), so
/// that the person can look, in case it failed for a reason of its own.
pub(super) fn echoes_words(echoes: &[&Run]) -> String {
    echoes
        .iter()
        .map(|(_, name, _, _, page, (began, ended, _))| {
            format!(
                "\n== {name}: ended {} s after it began, once a check of the same run had been cancelled and the others were over. Workroom took that for a report of the cancelled check and did not read its log. If you think it has a reason of its own, look here: {page}\n",
                ended - began
            )
        })
        .collect()
}

/// The GitHub Actions workflow run of a check run, by the run's number in its page (`.../actions/runs/N/job/M`): a
/// run of another CI has no such page.
pub(super) fn workflow_run(run: &Run) -> Option<&str> {
    let id = run.4.split_once("/actions/runs/")?.1.split('/').next()?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

/// The workflow runs of these check runs, each once.
pub(super) fn workflow_runs<'a>(runs: impl Iterator<Item = &'a Run>) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in runs.filter_map(workflow_run) {
        if !ids.iter().any(|i| i == id) {
            ids.push(id.to_string());
        }
    }
    ids
}

/// The workflow runs of check runs that have not ended: a run of another CI is left as it is.
pub(super) fn unfinished_runs(runs: &[Run]) -> Vec<String> {
    workflow_runs(runs.iter().filter(|r| !r.2.ended()))
}

/// Whether a file's name without its ending is a made-up name (`check_ci`, `pages-task`, `TaskView`, `HTTPServer`,
/// `step22`) and not a word a sentence may hold for other reasons (`record`, `Record`, `README`).
fn made_up(stem: &str) -> bool {
    let mixed =
        stem.chars().skip(1).any(char::is_uppercase) && stem.chars().any(char::is_lowercase);
    mixed
        || stem
            .chars()
            .any(|c| c == '_' || c == '-' || c.is_ascii_digit())
}

/// The first of the `files` a commit changed that the words of a failed job name: by its whole name (`flow_x.py`), or
/// by its name without the ending when that has six letters or more, and never as a part of a longer name. A name
/// without its ending that is an ordinary word counts only where it is joined to another name, as in a path
/// (`engine::restart::tests`, `app.restart`, `restart.test.ts`, `src/restart`): "every step in the record says
/// which person" does not name `docs/record.md`. This is how Workroom tells a failure the change may have caused
/// from one it cannot have: a guess from names, so one that names no changed file can still be the change's.
fn names_changed<'a>(words: &str, files: &'a [String]) -> Option<&'a str> {
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    // Joined to a name before it or after it: by `::`, by a `/` before it (`./restart`, `x/restart`), or by a `.` or a
    // `/` with a name right beyond it (a full stop at a sentence's end joins nothing).
    let joined = |before: &str, after: &str| {
        let named = |c: Option<char>| c.is_some_and(part);
        before.ends_with("::")
            || after.starts_with("::")
            || before.ends_with('/')
            || named(before.strip_suffix('.').and_then(|r| r.chars().next_back()))
            || ['.', '/']
                .iter()
                .any(|&j| named(after.strip_prefix(j).and_then(|r| r.chars().next())))
    };
    let stands = |name: &str, in_a_path: bool| {
        words.match_indices(name).any(|(at, _)| {
            let (before, after) = (&words[..at], &words[at + name.len()..]);
            !before.chars().next_back().is_some_and(part)
                && !after.chars().next().is_some_and(part)
                && (!in_a_path || joined(before, after))
        })
    };
    files.iter().map(String::as_str).find(|f| {
        let name = f.rsplit('/').next().unwrap_or(f);
        let stem = name.split('.').next().unwrap_or(name);
        (!name.is_empty() && stands(name, false))
            || (stem.chars().count() >= 6 && stem != name && stands(stem, !made_up(stem)))
    })
}

/// Why a failed job is not run once more, by what it wrote (None: that could not be read), in a line for the check's
/// output; None where nothing says that the change of these `files` caused it.
pub(super) fn not_again(name: &str, words: Option<&str>, files: &[String]) -> Option<String> {
    let Some(words) = words else {
        return Some(format!(
            "Not run once more: Workroom could not read what failed in {name}.\n"
        ));
    };
    names_changed(words, files).map(|file| {
        format!("Not run once more: the lines of {name} name {file}, which this commit changes.\n")
    })
}

#[cfg(test)]
mod tests {
    use super::super::clocks::stand_of;
    use super::super::words::minutes;
    use super::*;

    #[test]
    fn a_run_that_github_has_not_begun_is_one_that_has_not_ended() {
        // gh's lines: a run's number and how far it is. Whatever is not "completed" is still to come.
        let lines = "51\tcompleted\n52\tpending\n53\tqueued\n54\tin_progress\n\tqueued\nnot a line\nx9\tqueued\n";
        let made: Vec<(String, bool)> = [("51", true), ("52", false), ("53", false), ("54", false)]
            .map(|(id, ended)| (id.to_string(), ended))
            .into();
        assert_eq!(runs_made(lines), made);
        assert_eq!(runs_made("51\tcompleted\n"), made[..1]);
        assert!(runs_made("").is_empty());
        assert_eq!(minutes(CI_START), "4 minutes");
        assert_eq!(minutes(CI_LINE), "6 hours");
        assert_eq!(minutes(Duration::from_secs(60)), "1 minute");
    }

    #[test]
    fn a_failed_check_stops_the_workflow_runs_that_still_run_and_nothing_else() {
        let run = |id: i64, done: bool, end: &str, page: &str| {
            (
                id,
                format!("job{id}"),
                if done { Stage::Ended } else { Stage::Runs },
                end.to_string(),
                page.to_string(),
                (0, 0, 0),
            )
        };
        let runs = vec![
            run(
                1,
                true,
                "failure",
                "https://github.com/a/b/actions/runs/77/job/1",
            ),
            run(2, false, "", "https://github.com/a/b/actions/runs/77/job/2"),
            run(3, false, "", "https://github.com/a/b/actions/runs/78/job/3"),
            run(4, false, "", "https://github.com/a/b/actions/runs/77/job/4"),
            run(5, false, "", "https://ci.example/5"),
            run(
                6,
                false,
                "",
                "https://github.com/a/b/actions/runs/7x9/job/6",
            ),
        ];
        assert_eq!(unfinished_runs(&runs), vec!["77", "78"]);
        let (state, why) = verdict(&runs);
        assert_eq!(state, "failed");
        assert!(why.contains("1 of 6 checks did not pass (job1)"), "{why}");
    }

    #[test]
    fn the_checks_of_a_commit_are_read_from_ghs_lines() {
        let lines = "5\tpage (1 of 3)\tcompleted\tfailure\thttps://x/5\t1798000000\t1798000060\t9\n6\tflow\tin_progress\t\t\t1798000000\t0\t9\n";
        let runs = runs_of(lines).unwrap();
        assert_eq!(
            runs[0],
            (
                5,
                "page (1 of 3)".into(),
                Stage::Ended,
                "failure".into(),
                "https://x/5".into(),
                (1_798_000_000, 1_798_000_060, 9)
            )
        );
        assert!(runs[1].2 == Stage::Runs && runs[1].3.is_empty());
        assert_eq!(runs_of("").unwrap(), vec![]);
        // The one that only sums up is named first by GitHub, and ended last.
        let lines = "9\tchecks\tcompleted\tfailure\t\t40\t43\t5\n8\tpage\tin_progress\t\t\t11\t0\t5\n\
                     7\tflow\tcompleted\tsuccess\t\t10\t39\t5\n6\tunit tests\tcompleted\tfailure\t\t10\t30\t5\n";
        let runs = runs_of(lines).unwrap();
        let names: Vec<&str> = runs.iter().map(|r| r.1.as_str()).collect();
        assert_eq!(names, ["unit tests", "flow", "checks", "page"]);
        assert!(runs_of("not a line of runs").is_none());
        assert!(runs_of("x\ta\tcompleted\tsuccess\t\t0\t0\t0").is_none());
        assert!(runs_of("7\ta\tcompleted\tsuccess\t\tsoon\t0\t0").is_none());
        assert!(runs_of("7\ta\tcompleted\tsuccess\t\t0\t0").is_none());
        assert!(runs_of("7\ta\tcompleted\tsuccess\t").is_none());
        assert!(in_ci(&json!({"check_ci": "github"})) && !in_ci(&json!({})));
    }

    #[test]
    fn a_job_github_has_ended_and_still_calls_running_is_over() {
        let of = |line: &str| runs_of(line).unwrap().into_iter().next().unwrap();
        let stage = |status: &str, conclusion: &str, end: i64| {
            of(&format!("5\tpage\t{status}\t{conclusion}\t\t100\t{end}\t9"))
        };
        // A conclusion and an end: over, whatever the status says.
        let done = stage("in_progress", "success", 160);
        assert!(done.2 == Stage::Ended);
        assert_eq!(
            stand_of(&[
                done.clone(),
                of("6\tunit\tcompleted\tsuccess\t\t100\t160\t9")
            ]),
            Stage::Ended
        );
        let bad = stage("in_progress", "failure", 160);
        assert!(bad.2 == Stage::Ended);
        let jobs = [bad.clone(), done];
        let (own, echoes) = failed_apart(&jobs);
        assert_eq!((own.len(), echoes.len()), (1, 0));
        assert_eq!(own[0].3, "failure");
        // Only one of them: by its status, as before.
        for ((status, conclusion, end), to) in [
            (("in_progress", "success", 0), Stage::Runs),
            (("in_progress", "", 160), Stage::Runs),
            (("in_progress", "", 0), Stage::Runs),
            (("queued", "", 0), Stage::Waits),
        ] {
            assert_eq!(
                stage(status, conclusion, end).2,
                to,
                "{status} {conclusion} {end}"
            );
        }
    }

    #[test]
    fn only_what_the_code_can_have_caused_goes_back_as_a_failure() {
        let of = |name: &str, end: &str, times: (i64, i64), suite: i64| {
            (
                1,
                name.to_string(),
                Stage::Ended,
                end.to_string(),
                String::new(),
                (times.0, times.1, suite),
            )
        };
        let at = |name: &str, end: &str, times: (i64, i64)| of(name, end, times, 7);
        let run = |name: &str, end: &str| at(name, end, (0, 0));
        let (state, why) = verdict(&[
            run("lint", "success"),
            run("page", "failure"),
            run("flow", "cancelled"),
        ]);
        assert_eq!(state, "failed");
        assert!(why.contains("1 of 3 checks did not pass (page)"), "{why}");
        for end in NOT_RUN {
            let (state, why) = verdict(&[run("lint", "success"), run("page", end)]);
            assert_eq!(state, "error", "{end}");
            assert!(
                why.contains(&format!("page {end}"))
                    && why.contains("nothing was sent to the agent"),
                "{why}"
            );
        }
        assert_eq!(
            verdict(&[run("a", "skipped"), run("b", "neutral")]).0,
            "error"
        );
        assert_eq!(
            verdict(&[run("a", "skipped"), run("b", "success")]),
            ("passed", String::new())
        );
        assert_eq!(verdict(&[run("a", "timed_out")]).0, "failed");

        // A job that only reports on the others began when the cancelled one was over, and failed within seconds:
        // nothing of the commit's code failed.
        let cancelled = at("unit tests", "cancelled", (100, 1300));
        let passed = at("page", "success", (100, 700));
        let (state, why) = verdict(&[
            cancelled.clone(),
            passed.clone(),
            at("checks", "failure", (1303, 1306)),
        ]);
        assert_eq!(state, "error", "{why}");
        assert!(
            why.contains("1 of 3 checks did not run to an end (unit tests cancelled), and 1 failed once the others were over (checks), which Workroom takes to be only a report of that: nothing was sent to the agent"),
            "{why}"
        );
        let jobs = [cancelled.clone(), run("page", "cancelled"), passed.clone()];
        assert_eq!(
            cancelled_words(&jobs, &jobs).as_deref(),
            Some("unit tests, cancelled after 20 minutes; page, cancelled")
        );
        assert_eq!(cancelled_words(&jobs[2..], &jobs[2..]), None);
        // The borders: it began in the second the other ended, and it took exactly the longest an echo takes.
        for echo in [(1300, 1300), (1300, 1300 + ECHO_SECS)] {
            let (state, _) = verdict(&[cancelled.clone(), at("checks", "failure", echo)]);
            assert_eq!(state, "error", "{echo:?}");
        }
        // One that failed while the other still ran, one that took long after it, and one whose times are not
        // known are failures of their own.
        for own in [
            (900, 905),
            (1303, 1303 + ECHO_SECS + 1),
            (0, 0),
            (1303, 0),
            (1299, 1301),
        ] {
            let (state, why) = verdict(&[cancelled.clone(), at("lint", "failure", own)]);
            assert_eq!(state, "failed", "{own:?}");
            assert!(why.contains("1 of 2 checks did not pass (lint)"), "{why}");
        }
        // So are one of another workflow's run, one whose run is not known, one after a check that only waits for
        // an approval (no job of a workflow ends so), and one that has not ended though it says it failed.
        let quick = (1303, 1306);
        for runs in [
            [cancelled.clone(), of("lint", "failure", quick, 8)],
            [
                of("unit tests", "cancelled", (100, 1300), 0),
                of("lint", "failure", quick, 0),
            ],
            [
                at("deploy", "action_required", (100, 1300)),
                at("lint", "failure", quick),
            ],
        ] {
            assert_eq!(verdict(&runs).0, "failed", "{runs:?}");
        }
        // Nor is there an echo of a cancelled check whose end is not known, or while another check of the same run
        // of the workflow had not ended when it began; one that was skipped, or that failed too, does not count.
        let late = at("page", "success", (100, 1305));
        for (runs, state) in [
            (
                vec![
                    at("unit tests", "cancelled", (100, 0)),
                    at("checks", "failure", quick),
                ],
                "failed",
            ),
            (
                vec![cancelled.clone(), late, at("checks", "failure", quick)],
                "failed",
            ),
            (
                vec![
                    cancelled.clone(),
                    at("phone", "skipped", (1304, 1304)),
                    at("checks", "failure", quick),
                ],
                "error",
            ),
            (
                vec![
                    cancelled.clone(),
                    at("all", "failure", (1303, 1308)),
                    at("checks", "failure", quick),
                ],
                "error",
            ),
        ] {
            assert_eq!(verdict(&runs).0, state, "{runs:?}");
        }
        let said =
            echoes_words(&failed_apart(&[cancelled.clone(), at("checks", "failure", quick)]).1);
        assert!(
            said.contains("== checks: ended 3 s after it began") && said.contains("look here"),
            "{said}"
        );
        let mut open = at("lint", "failure", (0, 0));
        open.2 = Stage::Runs;
        assert_eq!(
            verdict(&[open, at("page", "success", (100, 700))]).0,
            "failed"
        );
        // An echo ends no wait for what still runs elsewhere (another workflow, another CI): only a failure of its
        // own does. While a check of its own run of the workflow still runs, a failure is no echo.
        let mut going = of("phone", "", (100, 0), 8);
        going.2 = Stage::Runs;
        let mut beside = at("phone", "", (100, 0));
        beside.2 = Stage::Runs;
        assert_eq!(
            failed_apart(&[
                cancelled.clone(),
                at("checks", "failure", (1303, 1306)),
                beside
            ])
            .0
            .len(),
            1
        );
        let echo = at("checks", "failure", (1303, 1306));
        assert!(
            failed_apart(&[cancelled.clone(), echo.clone(), going.clone()])
                .0
                .is_empty()
        );
        let with_own = [
            cancelled.clone(),
            echo,
            at("lint", "failure", (100, 400)),
            going,
        ];
        let own: Vec<&str> = failed_apart(&with_own)
            .0
            .iter()
            .map(|r| r.1.as_str())
            .collect();
        assert_eq!(own, ["lint"]);
        // With a failure of its own beside it, an echo is named with it.
        let (state, why) = verdict(&[
            cancelled,
            at("lint", "failure", (100, 400)),
            at("checks", "failure", (1303, 1306)),
        ]);
        assert!(
            state == "failed" && why.contains("2 of 3 checks did not pass (lint, checks)"),
            "{why}"
        );
    }

    #[test]
    fn a_failure_is_the_changes_when_its_lines_name_a_changed_file() {
        let files: Vec<String> = [
            "crates/workroom/src/engine/check_ci.rs",
            "tests/flow_net.py",
            "web/page.mjs",
            "docs/a.md",
        ]
        .map(String::from)
        .to_vec();
        let named = |words: &str| names_changed(words, &files);
        // By its whole name, with or without the folders before it.
        assert_eq!(
            named("  File \"/work/tests/flow_net.py\", line 12, in fetch"),
            Some("tests/flow_net.py")
        );
        assert_eq!(named("at page.mjs:83:5"), Some("web/page.mjs"));
        // By its name without the ending, when that is long enough to say something.
        assert_eq!(
            named("test engine::check_ci::tests::a_log ... FAILED"),
            Some("crates/workroom/src/engine/check_ci.rs")
        );
        assert_eq!(named("the page did not open, see a and b"), None);
        // Never as a part of a longer name.
        assert_eq!(
            named("FAILED tests/flow_net2.py and quick_check_ci.rs"),
            None
        );
        assert_eq!(
            named("engine::check_ci_again::tests and my-flow_net-x"),
            None
        );
        assert_eq!(
            named("FAILED tests/test_other.py::test_fetch - timed out"),
            None
        );
        assert_eq!(names_changed("anything", &[]), None);
    }

    #[test]
    fn an_ordinary_word_in_a_line_does_not_name_the_file_called_so() {
        let files: Vec<String> = [
            "docs/record.md",
            "docs/agents.md",
            "crates/workroom/src/engine/restart.rs",
            "web/src/task/TaskView.tsx",
        ]
        .map(String::from)
        .to_vec();
        let named = |words: &str| names_changed(words, &files);
        // Seen on a real check: lines of tests that passed, which hold the word and not the file.
        assert_eq!(
            named("ok   every step of a person in h-check-ci's record says which person"),
            None
        );
        assert_eq!(named("ok   the agents of a project are listed"), None);
        assert_eq!(
            named("the restart waited for the check, then it failed"),
            None
        );
        // The file by its whole name, and the word in a path of code, still name it.
        assert_eq!(named("see docs/record.md, line 40"), Some("docs/record.md"));
        assert_eq!(
            named("test engine::restart::tests::it_waits ... FAILED"),
            Some("crates/workroom/src/engine/restart.rs")
        );
        assert_eq!(
            named("thread 'record::tests::a' panicked"),
            Some("docs/record.md")
        );
        // A made-up name is no ordinary word: it names its file wherever it stands.
        assert_eq!(
            named("Error: TaskView did not render"),
            Some("web/src/task/TaskView.tsx")
        );
        // Joined to another name, as paths are written in other languages' output too.
        for line in [
            "FAIL src/restart.test.ts",
            "ModuleNotFoundError: No module named 'app.restart'",
            "FAIL: test_waits (tests.restart.Waits)",
            "FAIL example.com/x/restart 0.01s",
            "Cannot find module './restart'",
        ] {
            assert_eq!(
                named(line),
                Some("crates/workroom/src/engine/restart.rs"),
                "{line}"
            );
        }
        // A full stop at a sentence's end joins nothing, nor does one with a blank after it.
        assert_eq!(named("it waited for the restart."), None);
        assert_eq!(named("after the restart. Then it failed"), None);
        for (stem, is) in [
            ("check_ci", true),
            ("pages-task", true),
            ("TaskView", true),
            ("HTTPServer", true),
            ("step22", true),
            ("record", false),
            ("Record", false),
            ("README", false),
        ] {
            assert_eq!(made_up(stem), is, "{stem}");
        }
    }

    #[test]
    fn only_a_job_of_github_actions_has_a_workflow_run() {
        let run = |id: i64, ended: bool, page: &str| -> Run {
            (
                id,
                "job".into(),
                if ended { Stage::Ended } else { Stage::Waits },
                String::new(),
                page.into(),
                (0, 0, 0),
            )
        };
        let runs = [
            run(
                1,
                true,
                "https://github.com/acme/widget/actions/runs/77/job/1",
            ),
            run(
                2,
                false,
                "https://github.com/acme/widget/actions/runs/77/job/2",
            ),
            run(
                3,
                false,
                "https://github.com/acme/widget/actions/runs/78/job/3",
            ),
            run(4, false, "https://ci.example/4"),
            run(
                5,
                false,
                "https://github.com/acme/widget/actions/runs/x/job/5",
            ),
        ];
        assert_eq!(workflow_run(&runs[0]), Some("77"));
        assert_eq!(workflow_run(&runs[3]), None);
        assert_eq!(workflow_run(&runs[4]), None);
        assert_eq!(workflow_runs(runs.iter()), ["77", "78"]);
        assert_eq!(unfinished_runs(&runs), ["77", "78"]);
        assert_eq!(unfinished_runs(&runs[..1]), Vec::<String>::new());
    }
}
