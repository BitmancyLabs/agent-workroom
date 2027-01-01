//! What is asked of the host a project's pull requests are on, and nothing more: whether the person may send work there,
//! to open one, to find one by its branch, how several stand, and to close one. GitHub (github.com) is the only host so
//! far; another one is another set of these.
//!
//! All of it goes through `gh`, with the person's own sign-in there, or the one git uses for the repository where the
//! project says so (`pull_key.rs`), in the project's folder, and asks no question (`Engine::ci_run`). The repository is named in each request, never left to `gh` to find: in a copy with several remotes
//! it would take another. What comes back are names and words other people wrote: they are shown as text, never run, and
//! no agent is told them.
//!
//! Area: Finish.

use super::pull_key::Key;
use super::*;

/// A repository on GitHub, and the sign-in it is asked with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Repo {
    pub owner: String,
    pub name: String,
    pub key: Key,
}

impl Repo {
    pub fn words(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

/// Where a pull request is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Is {
    #[default]
    Open,
    Merged,
    Closed,
}

/// What is known of one pull request.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Pull {
    pub number: i64,
    pub url: String,
    pub is: Is,
    /// The commit its branch is at.
    pub head: String,
    /// The commit it was merged as.
    pub merged_as: String,
    /// Who merged or closed it, where that was asked for.
    pub by: String,
    /// What is in its way, where it is open: `clash`, `check`, `review`, `behind`; empty for nothing.
    pub in_the_way: &'static str,
    /// It waits in the repository's own merge queue.
    pub queued: bool,
    /// The host's own name for it, for what is told to it.
    pub id: String,
    /// GitHub merges it by itself once its rules are met; and where that stopped, the reason it gave last.
    pub by_itself: bool,
    pub stopped: String,
    /// GitHub itself took it out of its merge queue last, as checks failed there or did not end in time (`late`); no
    /// person did, and no other program.
    pub thrown_out: bool,
    pub late: bool,
    /// Its checks have not all ended; somebody has to look at it first.
    pub checks_run: bool,
    pub asks_review: bool,
    /// All its checks passed; it has none so far, or none that this sign-in may see and GitHub would merge it.
    pub passed: bool,
    pub no_checks: bool,
    /// This sign-in may not see its checks.
    pub unseen: bool,
}

/// What a repository says of merging by itself.
#[derive(Debug, Default)]
pub(super) struct Rules {
    /// It can.
    pub by_itself: bool,
    /// What it waits for there: `checks`, `review`, `queue`.
    pub waits_for: Vec<&'static str>,
}

/// One pull request a line: for [`Engine::pull_find`].
const FOUND: &str = r#".[] | [.number, .html_url, (if .merged_at then "merged" else .state end), .head.sha, (.merge_commit_sha // "")] | @tsv"#;
/// How many are asked about at once.
const AT_ONCE: usize = 50;

fn of_line(line: &str) -> Option<Pull> {
    let mut parts = line.split('\t');
    let mut next = || parts.next().unwrap_or("").to_string();
    let (number, url, is) = (next().parse().ok()?, next(), next());
    let (head, merged_as) = (next(), next());
    let is = match is.as_str() {
        "merged" => Is::Merged,
        "closed" => Is::Closed,
        _ => Is::Open,
    };
    Some(Pull {
        number,
        url: shown_link(&url),
        is,
        head,
        // GitHub names a commit of its own trial merge here while it is open.
        merged_as: if is == Is::Merged {
            merged_as
        } else {
            String::new()
        },
        ..Pull::default()
    })
}

/// An address of the host's, or nothing: the page makes a link of it.
fn shown_link(url: &str) -> String {
    let fine = url.starts_with("https://github.com/") && !url.contains(|c: char| c.is_whitespace());
    if fine {
        url.to_string()
    } else {
        String::new()
    }
}

/// What is asked besides of those that GitHub is to merge by itself.
const BY_ITSELF: &str = "id autoMergeRequest { enabledAt } \
    stopped: timelineItems(last: 1, itemTypes: [AUTO_MERGE_DISABLED_EVENT, REMOVED_FROM_MERGE_QUEUE_EVENT]) { nodes { \
    ... on AutoMergeDisabledEvent { reason } ... on RemovedFromMergeQueueEvent { reason actor { __typename login } } } }";

/// The reason GitHub gives where the checks in its merge queue did not end in the time that the queue allows. Its
/// documentation lists no reasons for this event: the word is from what others publish of GitHub's answers (the event for
/// webhooks says `CI_TIMEOUT`), and was not seen here.
const TIME_WAS_UP: &str = "checks_timed_out";

/// The question about several, by number. `more` asks for what a sign-in with few rights may not see.
fn question(repo: &Repo, numbers: &[i64], more: bool, rules: bool) -> String {
    let rules = if rules { BY_ITSELF } else { "" };
    let checks = if more {
        "commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }"
    } else {
        ""
    };
    let each: String = numbers
        .iter()
        .map(|n| {
            format!(
                "p{n}: pullRequest(number: {n}) {{ number url state headRefOid mergeable mergeStateStatus \
                 reviewDecision isInMergeQueue mergeCommit {{ oid }} mergedBy {{ login }} \
                 timelineItems(last: 1, itemTypes: [CLOSED_EVENT]) {{ nodes {{ ... on ClosedEvent {{ actor {{ login }} }} }} }} \
                 {checks} {rules} }} "
            )
        })
        .collect();
    // Both names hold letters, digits, dots, dashes and underscores only (`check_ci::github_repo`).
    format!(
        "query {{ repository(owner: \"{}\", name: \"{}\") {{ {each}}} }}",
        repo.owner, repo.name
    )
}

/// One pull request as the answer to [`question`] has it.
fn of_answer(p: &Value) -> Option<Pull> {
    let word = |v: &Value| v.as_str().unwrap_or("").to_string();
    let number = p["number"].as_i64()?;
    let is = match p["state"].as_str()? {
        "OPEN" => Is::Open,
        "MERGED" => Is::Merged,
        _ => Is::Closed,
    };
    let checks = &p["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"];
    let stands = p["mergeStateStatus"].as_str().unwrap_or("");
    let in_the_way = match is {
        Is::Open if p["mergeable"] == "CONFLICTING" || stands == "DIRTY" => "clash",
        Is::Open if ["FAILURE", "ERROR"].contains(&checks.as_str().unwrap_or("")) => "check",
        Is::Open if p["reviewDecision"] == "CHANGES_REQUESTED" => "review",
        Is::Open if stands == "BEHIND" => "behind",
        _ => "",
    };
    let stopped = word(&p["stopped"]["nodes"][0]["reason"]);
    let late = stopped.eq_ignore_ascii_case(TIME_WAS_UP);
    Some(Pull {
        number,
        url: shown_link(p["url"].as_str().unwrap_or("")),
        is,
        head: word(&p["headRefOid"]),
        merged_as: word(&p["mergeCommit"]["oid"]),
        by: match is {
            Is::Merged => word(&p["mergedBy"]["login"]),
            Is::Closed => word(&p["timelineItems"]["nodes"][0]["actor"]["login"]),
            Is::Open => String::new(),
        },
        in_the_way,
        queued: is == Is::Open && p["isInMergeQueue"] == true,
        id: word(&p["id"]),
        by_itself: is == Is::Open && p["autoMergeRequest"].is_object(),
        thrown_out: {
            let last = &p["stopped"]["nodes"][0];
            last["actor"]["__typename"] == "Bot"
                && word(&last["actor"]["login"]).starts_with("github-merge-queue")
                && (late || stopped.eq_ignore_ascii_case("failed_checks"))
        },
        late,
        stopped,
        checks_run: ["PENDING", "EXPECTED"].contains(&checks.as_str().unwrap_or("")),
        asks_review: ["REVIEW_REQUIRED", "CHANGES_REQUESTED"]
            .contains(&p["reviewDecision"].as_str().unwrap_or("")),
        passed: checks == "SUCCESS",
        no_checks: checks.is_null()
            && (p["commits"].is_object() || ["CLEAN", "HAS_HOOKS"].contains(&stands)),
        unseen: p["commits"].is_null(),
    })
}

impl Engine {
    /// `gh api` with these words, in the project's folder and with the repository's sign-in.
    pub(super) fn pull_ask(
        &self,
        dir: &Path,
        repo: &Repo,
        args: &[&str],
    ) -> Result<String, String> {
        self.pull_gh(dir, repo, &[&["api"], args].concat())
    }

    fn pull_gh(&self, dir: &Path, repo: &Repo, args: &[&str]) -> Result<String, String> {
        let key = self.pull_sign_in(dir, repo)?;
        let (gh, max) = (self.pulls.gh(), crate::ask::MAX_ANSWER * 4);
        self.ci_run_with(dir, &gh, args, max, key.as_deref())
    }

    /// Whether the person may send work there. An error: they are not signed in, or cannot see the repository.
    pub(super) fn pull_may_send(&self, dir: &Path, repo: &Repo) -> Result<bool, String> {
        let at = format!("repos/{}", repo.words());
        let said = self.pull_ask(dir, repo, &[&at, "--jq", ".permissions.push // false"])?;
        Ok(said.trim() == "true")
    }

    /// The pull requests of a branch, in every state, the newest first.
    pub(super) fn pull_find(
        &self,
        dir: &Path,
        repo: &Repo,
        branch: &str,
    ) -> Result<Vec<Pull>, String> {
        let at = format!("repos/{}/pulls", repo.words());
        let head = format!("head={}:{branch}", repo.owner);
        let args = [
            "-X",
            "GET",
            at.as_str(),
            "-f",
            &head,
            "-f",
            "state=all",
            "--jq",
            FOUND,
        ];
        Ok(self
            .pull_ask(dir, repo, &args)?
            .lines()
            .filter_map(of_line)
            .collect())
    }

    /// Open one, ready for review.
    pub(super) fn pull_open(
        &self,
        dir: &Path,
        repo: &Repo,
        (branch, base): (&str, &str),
        (title, body): (&str, &str),
    ) -> Result<Pull, String> {
        let at = format!("repos/{}/pulls", repo.words());
        let given = [
            ("title", title),
            ("head", branch),
            ("base", base),
            ("body", body),
        ]
        .map(|(k, v)| format!("{k}={v}"));
        let one = format!("[.] | {FOUND}");
        let mut args = vec!["-X", "POST", at.as_str(), "--jq", &one];
        for g in &given {
            args.extend(["-f", g]);
        }
        let said = self.pull_ask(dir, repo, &args)?;
        said.lines()
            .find_map(of_line)
            .ok_or_else(|| "GitHub gave no pull request back".to_string())
    }

    /// Close one that is open.
    pub(super) fn pull_close(&self, dir: &Path, repo: &Repo, number: i64) -> Result<(), String> {
        let at = format!("repos/{}/pulls/{number}", repo.words());
        self.pull_ask(
            dir,
            repo,
            &["-X", "PATCH", &at, "-f", "state=closed", "--jq", ".state"],
        )
        .map(|_| ())
    }

    /// Whether the repository merges by itself, and what `base` waits for there.
    pub(super) fn pull_repo_rules(
        &self,
        dir: &Path,
        repo: &Repo,
        base: &str,
    ) -> Result<Rules, String> {
        // The branch's name goes beside the question, never into it.
        let query = "query=query($owner: String!, $name: String!, $ref: String!, $base: String!) { \
            repository(owner: $owner, name: $name) { autoMergeAllowed mergeQueue(branch: $base) { id } \
            ref(qualifiedName: $ref) { refUpdateRule { requiredApprovingReviewCount requiredStatusCheckContexts } \
            rules(first: 100) { nodes { type parameters { ... on PullRequestParameters { requiredApprovingReviewCount } } } } } } }";
        let given = [
            format!("owner={}", repo.owner),
            format!("name={}", repo.name),
            format!("ref=refs/heads/{base}"),
            format!("base={base}"),
        ];
        let mut args = vec!["graphql", "-f", query];
        for g in &given {
            args.extend(["-f", g]);
        }
        let said: Value = serde_json::from_str(&self.pull_ask(dir, repo, &args)?)
            .map_err(|_| "GitHub's answer could not be read".to_string())?;
        let said = &said["data"]["repository"];
        let by_itself = said["autoMergeAllowed"]
            .as_bool()
            .ok_or("GitHub's answer names no repository")?;
        let (old, new) = (
            &said["ref"]["refUpdateRule"],
            &said["ref"]["rules"]["nodes"],
        );
        let has = |kind: &str| {
            new.as_array()
                .is_some_and(|all| all.iter().any(|r| r["type"] == kind))
        };
        let checks = old["requiredStatusCheckContexts"]
            .as_array()
            .is_some_and(|c| !c.is_empty());
        let look = |r: &Value| r["requiredApprovingReviewCount"].as_i64().unwrap_or(0) > 0;
        let reviews = look(old)
            || new
                .as_array()
                .is_some_and(|all| all.iter().any(|r| look(&r["parameters"])));
        let mut waits_for = Vec::new();
        if checks || has("REQUIRED_STATUS_CHECKS") || has("WORKFLOWS") {
            waits_for.push("checks");
        }
        if reviews {
            waits_for.push("review");
        }
        if said["mergeQueue"].is_object() || has("MERGE_QUEUE") {
            waits_for.push("queue");
        }
        Ok(Rules {
            by_itself,
            waits_for,
        })
    }

    /// Have GitHub merge it by itself once its rules are met: this commit of it and no other, in the way that the person
    /// merges there otherwise. Where nothing is in its way it is merged at once.
    pub(super) fn pull_merge_by_itself(
        &self,
        dir: &Path,
        repo: &Repo,
        p: &Pull,
    ) -> Result<(), String> {
        let query = format!(
            "query={{ repository(owner: \"{}\", name: \"{}\") {{ viewerDefaultMergeMethod squashMergeAllowed \
             mergeCommitAllowed rebaseMergeAllowed }} }}",
            repo.owner, repo.name
        );
        let said: Value =
            serde_json::from_str(&self.pull_ask(dir, repo, &["graphql", "-f", &query])?)
                .map_err(|_| "GitHub's answer could not be read".to_string())?;
        let said = &said["data"]["repository"];
        let ways = [
            ("SQUASH", "squashMergeAllowed", "--squash"),
            ("MERGE", "mergeCommitAllowed", "--merge"),
            ("REBASE", "rebaseMergeAllowed", "--rebase"),
        ];
        let may = |w: &&(&str, &str, &str)| said[w.1] == true;
        let how = ways
            .iter()
            .filter(may)
            .find(|w| said["viewerDefaultMergeMethod"] == w.0)
            .or_else(|| ways.iter().find(may))
            .ok_or("the repository allows no way to merge")?
            .2;
        let (number, at) = (p.number.to_string(), repo.words());
        let args = [
            "pr",
            "merge",
            &number,
            "--repo",
            &at,
            "--auto",
            how,
            "--match-head-commit",
            &p.head,
        ];
        self.pull_gh(dir, repo, &args).map(|_| ())
    }

    /// Have GitHub not merge it by itself any more, nor in its own line.
    pub(super) fn pull_merge_not(&self, dir: &Path, repo: &Repo, p: &Pull) -> Result<(), String> {
        let id = format!("id={}", p.id);
        let tell = |what: &str| {
            let query = format!("query=mutation($id: ID!) {{ {what} {{ clientMutationId }} }}");
            self.pull_ask(dir, repo, &["graphql", "-f", &query, "-f", &id])
                .map(|_| ())
        };
        if p.by_itself {
            tell("disablePullRequestAutoMerge(input: {pullRequestId: $id})")?;
        }
        if p.queued {
            tell("dequeuePullRequest(input: {id: $id})")?;
        }
        Ok(())
    }

    /// Have GitHub bring what is newer in its base into its branch, as its own button does.
    pub(super) fn pull_bring_up(&self, dir: &Path, repo: &Repo, p: &Pull) -> Result<(), String> {
        let at = format!("repos/{}/pulls/{}/update-branch", repo.words(), p.number);
        let head = format!("expected_head_sha={}", p.head);
        self.pull_ask(
            dir,
            repo,
            &["-X", "PUT", &at, "-f", &head, "--jq", ".message"],
        )
        .map(|_| ())
    }

    /// How these stand, by number. One that GitHub said nothing of is not in the answer. `rules`: also what is asked of
    /// one that it is to merge by itself.
    pub(super) fn pulls_look(
        &self,
        dir: &Path,
        repo: &Repo,
        numbers: &[i64],
        rules: bool,
    ) -> Result<HashMap<i64, Pull>, String> {
        let mut found = HashMap::new();
        for some in numbers.chunks(AT_ONCE) {
            let ask = |more| {
                let query = format!("query={}", question(repo, some, more, rules));
                self.pull_ask(dir, repo, &["graphql", "-f", &query])
            };
            // One part that the sign-in may not see fails the whole answer: the checks are the one that needs a right.
            let said = ask(true).or_else(|_| ask(false))?;
            let said: Value = serde_json::from_str(&said)
                .map_err(|_| "GitHub's answer could not be read".to_string())?;
            let all = said["data"]["repository"].as_object();
            let all = all.ok_or("GitHub's answer names no repository")?;
            found.extend(all.values().filter_map(of_answer).map(|p| (p.number, p)));
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stands(p: Value) -> Pull {
        let mut whole = json!({"number": 7, "url": "https://github.com/o/r/pull/7", "state": "OPEN", "headRefOid": "h",
            "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN", "reviewDecision": null, "isInMergeQueue": false,
            "mergeCommit": null, "mergedBy": null, "timelineItems": {"nodes": []}});
        for (k, v) in p.as_object().unwrap() {
            whole[k] = v.clone();
        }
        of_answer(&whole).unwrap()
    }

    #[test]
    fn what_is_in_a_pull_requests_way_is_read_from_the_answer() {
        assert_eq!(stands(json!({})).in_the_way, "");
        assert_eq!(
            stands(json!({"mergeable": "CONFLICTING"})).in_the_way,
            "clash"
        );
        assert_eq!(
            stands(json!({"mergeStateStatus": "BEHIND"})).in_the_way,
            "behind"
        );
        let failed = json!({"commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE"}}}]}});
        assert_eq!(stands(failed).in_the_way, "check");
        let asked = json!({"reviewDecision": "CHANGES_REQUESTED"});
        assert_eq!(stands(asked).in_the_way, "review");
        assert!(stands(json!({"isInMergeQueue": true})).queued);
    }

    #[test]
    fn who_ended_it_and_as_which_commit_is_read_from_the_answer() {
        let merged = json!({"state": "MERGED", "mergeCommit": {"oid": "m"}, "mergedBy": {"login": "ann"},
            "mergeStateStatus": "DIRTY"});
        let p = stands(merged);
        assert_eq!(
            (p.is, p.merged_as.as_str(), p.by.as_str(), p.in_the_way),
            (Is::Merged, "m", "ann", "")
        );
        let closed =
            json!({"state": "CLOSED", "timelineItems": {"nodes": [{"actor": {"login": "bob"}}]}});
        let p = stands(closed);
        assert_eq!((p.is, p.by.as_str()), (Is::Closed, "bob"));
    }

    #[test]
    fn a_link_that_is_not_the_hosts_is_none() {
        let line = "7\tjavascript:alert(1)\topen\th\tm";
        let p = of_line(line).unwrap();
        assert_eq!((p.url.as_str(), p.merged_as.as_str()), ("", ""));
        let line = "7\thttps://github.com/o/r/pull/7\tmerged\th\tm";
        let p = of_line(line).unwrap();
        assert_eq!((p.is, p.merged_as.as_str()), (Is::Merged, "m"));
    }
}
