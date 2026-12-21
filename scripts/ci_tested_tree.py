#!/usr/bin/env python3
"""For CI in the merge queue: say whether the code it is about to test already passed every check.

The merge queue tests a pull request on top of main. When main has not moved since the pull request's own CI ran, that
is the same code, file for file: the same git tree. Testing it again only costs time (about half of the way from a
pull request to main). So the pull request's CI, once every job passed, keeps an artifact named after the tree it
tested (`passed-tree-TREE`), and the queue's CI looks for one with its own tree before the long jobs start. A tree
that differs in any file, main having moved in between included, finds nothing and is tested in full.

An artifact counts only when it was made by a run in this repository (not from a fork) for the head commit the queue
holds for that pull request: a run of another branch cannot vouch for this one. On a push to main, which the rules
allow only through the queue, the tree was tested there, so the long jobs are not run again. A push to any other
branch (a Workroom task's workroom-check/ branch) is tested in full.

usage: ci_tested_tree.py
       reads GITHUB_EVENT_NAME, GITHUB_REPOSITORY, GITHUB_SHA and GITHUB_REF (gh-readonly-queue/main/pr-N-...) and,
       through `gh api` with GH_TOKEN, the commit, the pull request and the artifacts; writes `skip=true|false` and
       `tree=TREE` to GITHUB_OUTPUT and says why. Any failure to read leaves skip=false: test in full.
"""
import json, os, re, subprocess, sys

PREFIX = "passed-tree-"


def artifact_name(tree):
    return PREFIX + tree


def pull_number(ref):
    """The pull request a merge queue branch is for (its last, when it holds several), or None."""
    m = re.search(r"gh-readonly-queue/[^ ]+/pr-(\d+)-[0-9a-f]+$", ref)
    return int(m.group(1)) if m else None


def vouching_artifact(artifacts, tree, head_sha, repository_id):
    """The first artifact of `artifacts` (the API's list) that shows `tree` passed in a run of this repository for
    `head_sha`, or None."""
    for a in artifacts:
        run = a.get("workflow_run") or {}
        if (
            a.get("name") == artifact_name(tree)
            and not a.get("expired")
            and run.get("head_sha") == head_sha
            and run.get("repository_id") == repository_id
            and run.get("head_repository_id") == repository_id
        ):
            return a
    return None


def gh(path):
    out = subprocess.run(["gh", "api", path], check=True, capture_output=True, text=True).stdout
    return json.loads(out)


def decide(env, api=gh):
    """(skip, tree, why) for the run that `env` describes."""
    repo, sha, event = env["GITHUB_REPOSITORY"], env["GITHUB_SHA"], env["GITHUB_EVENT_NAME"]
    tree = api(f"repos/{repo}/git/commits/{sha}")["tree"]["sha"]
    if event == "push" and env.get("GITHUB_REF") == "refs/heads/main":
        return True, tree, "main moves only through the merge queue, which tested this tree"
    if event != "merge_group":
        return False, tree, f"a {event} run tests in full"
    number = pull_number(env.get("GITHUB_REF", ""))
    if number is None:
        return False, tree, f"no pull request in {env.get('GITHUB_REF')!r}"
    head = api(f"repos/{repo}/pulls/{number}")["head"]["sha"]
    repository_id = api(f"repos/{repo}")["id"]
    found = api(f"repos/{repo}/actions/artifacts?name={artifact_name(tree)}&per_page=100").get("artifacts", [])
    a = vouching_artifact(found, tree, head, repository_id)
    if a is None:
        return False, tree, f"no passed run of pull request {number} at {head[:12]} tested tree {tree[:12]}"
    return True, tree, f"pull request {number}'s CI run {a['workflow_run']['id']} passed on this very tree {tree[:12]}"


def main():
    try:
        skip, tree, why = decide(os.environ)
    except Exception as e:  # noqa: BLE001 - anything unread means: test in full
        skip, tree, why = False, "", f"could not tell ({e}); testing in full"
    print(("Not testing again: " if skip else "Testing in full: ") + why)
    with open(os.environ["GITHUB_OUTPUT"], "a") as f:
        f.write(f"skip={'true' if skip else 'false'}\ntree={tree}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
