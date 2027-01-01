//! Why GitHub refused a push or a pull request, in plain words, read from what git or gh printed. Git says it as
//! `remote: Permission to OWNER/REPO.git denied to USER.` and `The requested URL returned error: 403`, gh as
//! `Resource not accessible by personal access token (HTTP 403)`: true, but it does not say what to do. The
//! explanation is added below what the command printed, which is kept as it was.

/// Plain words for a refusal by GitHub found in `output`, ending with how to fix it and then `again` (what the person
/// presses to try once more, such as "press Run it again"). None when the output shows no such refusal.
pub(super) fn explain(output: &str, again: &str) -> Option<String> {
    let lower = output.to_lowercase();
    let denied = denied_to(output);
    // Only GitHub's own refusals (git's "Permission to ... denied to ..." is GitHub's words): a 403 or 401 from another
    // host, such as another forge or a build cache, is not about a GitHub token.
    if denied.is_none() && !lower.contains("github") {
        return None;
    }
    let no_access = denied.is_some()
        || lower.contains("write access to repository not granted")
        || lower.contains("resource not accessible by")
        || lower.contains("the requested url returned error: 403")
        || lower.contains("http 403");
    let no_sign_in = lower.contains("invalid username or token")
        || lower.contains("invalid username or password")
        || lower.contains("the requested url returned error: 401")
        || lower.contains("bad credentials")
        || lower.contains("authentication failed for")
        || lower.contains("could not read username");
    let repo = denied
        .as_ref()
        .map(|(repo, _)| repo.clone())
        .or_else(|| repo_in(output));
    let owner = repo
        .as_deref()
        .and_then(|r| r.split('/').next())
        .map(str::to_string);
    let place = repo.as_deref().unwrap_or("this repository");
    let make = match owner.as_deref() {
        Some(o) => format!(
            "a fine-grained token whose resource owner is {o}, with Contents and Pull requests set to Read and write"
        ),
        None => "a fine-grained token whose resource owner is the account or organization that owns the repository, \
                 with Contents and Pull requests set to Read and write"
            .to_string(),
    };
    if no_access {
        let who = match denied.as_ref().map(|(_, user)| user.as_str()) {
            Some(u) if !u.is_empty() => format!(", signed in as {u},"),
            _ => String::new(),
        };
        return Some(format!(
            "GitHub refused it because the token this machine uses for github.com{who} has no write access to {place}. \
             To fix it: make a token that can write there ({make}), set git and gh on this machine to use it for \
             {place}, then {again}."
        ));
    }
    if no_sign_in {
        return Some(format!(
            "GitHub did not accept the sign-in: this machine has no token for github.com, or the one it has expired or \
             was revoked. To fix it: make a new token ({make}), set git and gh on this machine to use it for {place}, \
             then {again}."
        ));
    }
    None
}

/// Did a check of the person's own that runs before every push (a pre-push hook, such as a leak gate) stop this one?
/// Plain words for what it found, when its words say (an address, a private name, a secret), else None for "a hook
/// stopped it" with nothing more known; the outer None when no such check refused. Its own words stay below.
pub(super) fn hook_refused(output: &str) -> Option<Option<&'static str>> {
    let lower = output.to_lowercase();
    // A hook of the remote's (GitHub's "pre-receive hook declined") is not the person's own check.
    let refused = output.lines().map(str::trim).any(|l| {
        let l = l.to_lowercase();
        !l.starts_with("remote:")
            && !l.contains("remote rejected")
            && (l.starts_with("pre-push")
                || l.starts_with("push-check: refused")
                || l.contains("hook declined")
                || l.contains(": refuse"))
    });
    if !refused {
        return None;
    }
    Some(
        if lower.contains("[identity]") || lower.contains("not on your list") {
            Some("an email address on the commits is not on its allowed list")
        } else if lower.contains("[name]") || lower.contains("private name") {
            Some("a private name is in what would be sent")
        } else if lower.contains("leak") || lower.contains("secret") || lower.contains("[token]") {
            Some("what would be sent seems to hold a secret or a private detail")
        } else {
            None
        },
    )
}

/// One plain sentence for a push the person's own pre-push check refused, starting in lower case (it follows "could
/// not run:" or "Not done:"); None when no such check refused.
pub(super) fn hook_words(output: &str) -> Option<String> {
    let found = hook_refused(output)?;
    Some(match found {
        Some(what) => format!(
            "your push check on this computer stopped it and nothing was sent: {what}. Its words are under Details"
        ),
        None => "your push check on this computer stopped it and nothing was sent. Its words are under Details"
            .to_string(),
    })
}

/// `why` for a place that has no Details to look under: without the half sentence that points there, here and in
/// `check_ci::push_refused_words`.
pub(super) fn without_details(why: &str) -> String {
    why.replace(". Its words are under Details", "")
        .replace(". What git said is under Details", "")
}

/// `OWNER/REPO` and `USER` from git's `Permission to OWNER/REPO.git denied to USER.`
fn denied_to(output: &str) -> Option<(String, String)> {
    output.lines().find_map(|line| {
        let rest = &line[line.find("Permission to ")? + "Permission to ".len()..];
        let (repo, user) = rest.split_once(" denied to ")?;
        let repo = repo.trim().trim_end_matches(".git");
        let user = user.trim().trim_end_matches('.');
        plain_repo(repo).then(|| (repo.to_string(), user.to_string()))
    })
}

/// The first `OWNER/REPO` in a GitHub address in the output (an API address first: its path starts with `repos/`).
fn repo_in(output: &str) -> Option<String> {
    ["api.github.com/repos/", "github.com/", "repos/"]
        .iter()
        .find_map(|mark| {
            output.match_indices(mark).find_map(|(at, _)| {
                let rest = &output[at + mark.len()..];
                let end = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || "-_./".contains(c)))
                    .unwrap_or(rest.len());
                let mut parts = rest[..end].split('/');
                let (owner, name) = (parts.next()?, parts.next()?.trim_end_matches(".git"));
                let repo = format!("{owner}/{name}");
                plain_repo(&repo).then_some(repo)
            })
        })
}

/// A name GitHub could have given: `OWNER/REPO`, letters, digits and `-_.` only.
fn plain_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let ok = |p: Option<&str>| {
        p.is_some_and(|p| {
            !p.is_empty()
                && p != "."
                && p != ".."
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        })
    };
    ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_push_git_refused_for_want_of_access_names_the_repository_the_user_and_the_fix() {
        let said = "workroom-self-ship: pushing the task's work as one commit 8820377 on claude/x\n\
                    remote: Permission to acme/app.git denied to someone.\n\
                    fatal: unable to access 'https://github.com/acme/app/': The requested URL returned error: 403\n";
        let text = explain(said, "press Run it again").expect("a refusal");
        assert!(text.contains("no write access to acme/app."), "{text}");
        assert!(text.contains("signed in as someone,"), "{text}");
        assert!(text.contains("resource owner is acme"), "{text}");
        assert!(
            text.contains("Contents and Pull requests set to Read and write"),
            "{text}"
        );
        assert!(text.ends_with("then press Run it again."), "{text}");
    }

    #[test]
    fn a_pull_request_gh_refused_finds_the_repository_in_the_address() {
        let said = "HTTP 403: Resource not accessible by personal access token \
                    (https://api.github.com/repos/acme/app/pulls)\n";
        let text = explain(said, "press Open draft PR again").expect("a refusal");
        assert!(text.contains("no write access to acme/app."), "{text}");
        assert!(!text.contains("signed in as"), "no user was named: {text}");
    }

    #[test]
    fn a_refusal_that_names_no_repository_says_this_repository() {
        let said = "remote: Write access to repository not granted.\n\
                    fatal: unable to access 'https://github.com/': The requested URL returned error: 403\n";
        let text = explain(said, "try again").expect("a refusal");
        assert!(
            text.contains("no write access to this repository."),
            "{text}"
        );
        assert!(text.contains("owns the repository"), "{text}");
    }

    #[test]
    fn a_token_github_does_not_accept_is_said_as_a_sign_in_problem() {
        let said = "remote: Invalid username or token. Password authentication is not supported for Git operations.\n\
                    fatal: Authentication failed for 'https://github.com/acme/app.git/'\n";
        let text = explain(said, "press Push branch again").expect("a refusal");
        assert!(
            text.starts_with("GitHub did not accept the sign-in"),
            "{text}"
        );
        assert!(text.contains("for acme/app"), "{text}");
    }

    #[test]
    fn a_push_the_persons_own_check_refused_is_said_plainly_with_what_it_found() {
        let identity = "push-check: refused, nothing was pushed (acme/app is public).\n  \
                        commit a1b2c3d author: [identity] an address that is not on your list (not shown)\n\
                        Change the commits (git commit --amend, git rebase) and push again.\n\
                        error: failed to push some refs to 'https://github.com/acme/app'\n";
        let words = hook_words(identity).expect("a refusal");
        assert!(words.starts_with("your push check on this computer stopped it and nothing was sent: an email address"), "{words}");
        assert!(
            !words.contains('\n')
                && !words.contains("4a27d0a")
                && !words.contains("git ")
                && words.len() < 200,
            "{words}"
        );
        let leak =
            "leak-gate: REFUSE\npre-push: refused; fix the findings above (nothing was pushed)\n";
        assert!(hook_words(leak)
            .unwrap()
            .contains("a secret or a private detail"));
        assert!(
            hook_words(identity).unwrap().len() <= 160,
            "short enough to follow \"Not done: \" in one line"
        );
        let plain = "pre-push: refused; a stand-in check\n";
        assert!(hook_words(plain)
            .unwrap()
            .ends_with("nothing was sent. Its words are under Details"));
        for other in [
            "! [rejected] main -> main (non-fast-forward)\n",
            " ! [remote rejected] main -> main (pre-receive hook declined)\n",
            "fatal: Could not resolve host: github.com\n",
            "",
        ] {
            assert_eq!(hook_words(other), None, "{other}");
        }
    }

    #[test]
    fn other_failures_get_no_explanation() {
        for said in [
            "",
            "error: failed to push some refs: a pre-push check refused it\n",
            "fatal: unable to access 'https://github.com/acme/app/': Failed to connect to github.com port 443\n",
            "make: *** [deploy] Error 2\nHTTP 403 from the build cache\n",
            "! [rejected]        main -> main (non-fast-forward)\n",
            "fatal: unable to access 'https://forge.example/acme/app/': The requested URL returned error: 403\n",
            "fatal: Authentication failed for 'https://forge.example/acme/app.git/'\n",
        ] {
            assert_eq!(explain(said, "try again"), None, "{said}");
        }
    }

    #[test]
    fn only_names_github_could_have_given_are_taken() {
        assert_eq!(
            denied_to("remote: Permission to a b/c.git denied to x."),
            None
        );
        assert_eq!(repo_in("see https://github.com/acme"), None);
        assert_eq!(
            repo_in("to https://github.com/acme/app.git/"),
            Some("acme/app".into())
        );
    }
}
