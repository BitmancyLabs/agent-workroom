#!/usr/bin/env python3
"""A stand-in for gh and GitHub's pull requests, for the repository acme/widget, whose copy online is DIR/online.git.
`fake_gh_pulls.py DIR gh ARGS...` answers what gh would; a test puts a small program on the PATH that calls it so.
A test acts as the people there with:
  DIR merge N [merge|squash|rebase] [WHO]   merge pull request N
  DIR close N [WHO]                         close it
  DIR say N KEY VALUE                       what GitHub says of it (mergeStateStatus, reviewDecision, checks, isInMergeQueue,
                                            mergeCommit: none)
  DIR ran N JOBS [STATE]                    the jobs of GitHub's own on the commit it is at now, as JSON: each [NAME, END, LOG],
                                            END empty while it runs, LOG null where it cannot be read, and a fourth, `last`, for one
                                            that began when the others were over and took 3 s, or `elsewhere` for a check of
                                            another service's; and the STATE that another service says of it. What `checks` says is said apart
  DIR again N JOBS                          the same jobs at the second time of their run, with new numbers. Asked to run what
                                            failed once more, GitHub shows the old ones until a test says this, as it does at first
  DIR add N FILE TEXT                       somebody adds a commit to its branch
  DIR update N                              GitHub's button: bring the base into its branch
  DIR onto N BRANCH                         it is to go into this branch now, made from main where it is not there
  DIR back N COMMIT                         somebody sets its branch back to a commit
  DIR push FILE TEXT                        somebody else's work goes into main
  DIR met N                                 the repository's rules are met: GitHub merges it, where it was told to
  DIR off N WORDS                           GitHub does not merge it by itself any more, for this reason
  DIR out N WORDS                           GitHub takes it out of its line for merging, for this reason
  DIR line N ON JOBS                        a run in that line, begun now, with these JOBS (as for `ran`): of N put on ON, `main`
                                            for the newest version, `others` for somebody's work, else what stands there in the
                                            name of its branch
GitHub merges by itself (`gh pr merge --auto`) at once where mergeStateStatus is CLEAN, as it is until a test says other.
A file DIR/state holds it for each one that is opened.
With a file DIR/no-auto the repository does not allow that; DIR/rules holds the kinds of rules its branch has, as JSON.
DIR/log holds each request; with a file DIR/down every request fails with its words, and a line `WORDS\\tPART` in it only
those that contain PART. DIR/reader: the person may only read there. With a file DIR/key only a request with the sign-in it
holds (GH_TOKEN) may change something there, and with DIR/none gh has no sign-in of its own; DIR/keys holds who asked: git's or its own."""
import fcntl, json, os, re, subprocess, sys, tempfile, time

here, what, args = sys.argv[1], sys.argv[2], sys.argv[3:]
online, kept = os.path.join(here, "online.git"), os.path.join(here, "pulls.json")
who = {**os.environ, "GIT_AUTHOR_NAME": "Ann", "GIT_AUTHOR_EMAIL": "ann@example.invalid", "GIT_COMMITTER_NAME": "Ann",
       "GIT_COMMITTER_EMAIL": "ann@example.invalid", "GIT_CONFIG_GLOBAL": "/dev/null"}

def git(*a, ok=False, cwd=online, **more):
    done = subprocess.run(["git", "-C", cwd, *a], capture_output=True, text=True, env=who, **more)
    if done.returncode and not ok:
        sys.exit(f"git {a}: {done.stderr}{done.stdout}")
    return done.stdout.strip() if done.returncode == 0 else ""

# One at a time: Workroom may ask in the moment in which a test acts.
alone = open(os.path.join(here, "alone"), "w"); fcntl.flock(alone, fcntl.LOCK_EX)
pulls = json.load(open(kept)) if os.path.exists(kept) else []

def save():
    with open(kept + ".new", "w") as f:
        json.dump(pulls, f)
    os.replace(kept + ".new", kept)

def tip(p):
    now = git("rev-parse", "--verify", "-q", "refs/heads/" + p["branch"], ok=True) if p["state"] == "OPEN" else ""
    if now and now != p["head"]:
        p["head"] = now
        git("update-ref", f"refs/pull/{p['number']}/head", now)
    return p["head"]

def of(number):
    return next(p for p in pulls if p["number"] == int(number))

def runs_of(p):
    """What ran on its own commit, then each run it had in the line for merging."""
    return [p.get("ran", {}), *p.get("line", [])]

def line(p):
    state = {"OPEN": "open", "CLOSED": "closed", "MERGED": "merged"}[p["state"]]
    print("\t".join([str(p["number"]), p["url"], state, tip(p), p.get("merged_as", "")]))

def commit(branch, message, change):
    """A commit on a branch online, made in a folder of its own."""
    at = os.path.join(here, "somebody")
    subprocess.run(["rm", "-rf", at]); git("worktree", "prune")
    git("worktree", "add", "-q", "--detach", at, branch)
    change(at)
    if message:
        git("add", "-A", cwd=at); git("commit", "-q", "--allow-empty", "-m", message, cwd=at)
    sha = git("rev-parse", "HEAD", cwd=at)
    git("worktree", "remove", "--force", at); git("update-ref", "refs/heads/" + branch, sha)
    return sha

def clashes(p, head):
    """Whether its branch and the one it goes into changed the same lines: tried in a folder of its own, as `git merge-tree`
    merges only since git 2.38 and Ubuntu 22.04 has 2.34. Kept with it until one of the two moves."""
    both = [git("rev-parse", "refs/heads/" + p["base"]), head]
    if p.get("tried", [])[:2] != both:
        with tempfile.TemporaryDirectory(dir=here, ignore_cleanup_errors=True) as at:
            git("worktree", "add", "-q", "--detach", at, both[0])
            git("merge", "-q", "--no-commit", "--no-ff", head, ok=True, cwd=at)
            p["tried"] = [*both, bool(git("ls-files", "--unmerged", cwd=at))]
            git("worktree", "remove", "--force", at)
    return p["tried"][2]

def write(file, text):
    return lambda at: open(os.path.join(at, file), "w").write(text + "\n")

def merge(p, how, by):
    head, base = tip(p), p["base"]
    title = f"{p['title']} (#{p['number']})"
    if how == "squash":
        sha = commit(base, title, lambda at: git("merge", "--squash", "-q", head, cwd=at))
    elif how == "rebase":
        commits = git("rev-list", "--reverse", "--no-merges", f"{base}..{head}").split()
        sha = commit(base, "", lambda at: git("cherry-pick", *commits, cwd=at))
    else:
        sha = commit(base, "", lambda at: git("merge", "-q", "--no-ff", "-m", "Merge pull request #%d" % p["number"], head, cwd=at))
    git("update-ref", "-d", "refs/heads/" + p["branch"])
    p.update(state="MERGED", merged_as=sha, by=by, auto=None)

if what == "merge":
    merge(of(args[0]), args[1] if len(args) > 1 else "merge", args[2] if len(args) > 2 else "ann"); save()
elif what == "met":
    p = of(args[0]); p["says"]["mergeStateStatus"] = "CLEAN"
    if p.get("auto"):
        merge(p, p["auto"], "me")
    save()
elif what == "off":
    of(args[0]).update(auto=None, stopped=args[1], bot=False); save()
elif what == "out":
    of(args[0]).update(auto=None, stopped=args[1], bot=True); save()
elif what == "close":
    p = of(args[0]); tip(p)
    p.update(state="CLOSED", by=args[1] if len(args) > 1 else "ann"); save()
elif what == "say":
    of(args[0])["says"][args[1]] = args[2]; save()
elif what == "ran":
    p = of(args[0]); p["ran"] = {"at": tip(p), "jobs": json.loads(args[1]), "other": args[2] if len(args) > 2 else ""}; save()
elif what == "again":
    of(args[0])["ran"].update(jobs=json.loads(args[1]), time=2); save()
elif what == "line":
    p, all_runs = of(args[0]), sum(len(p.get("line", [])) for p in pulls)
    on = {"main": git("rev-parse", "main"), "others": "ab" * 20}.get(args[1], args[1])
    p.setdefault("line", []).append({"branch": f"gh-readonly-queue/{p['base']}/pr-{p['number']}-{on}", "at": f"{all_runs + 1:040x}",
                                     "made": int(time.time()), "jobs": json.loads(args[2]), "other": ""}); save()
elif what == "add":
    commit(of(args[0])["branch"], "somebody's own", write(args[1], args[2]))
elif what == "update":
    p = of(args[0])
    commit(p["branch"], "", lambda at: git("merge", "-q", "--no-ff", "-m", "Merge branch 'main'", p["base"], cwd=at))
elif what == "onto":
    if not git("rev-parse", "--verify", "-q", "refs/heads/" + args[1], ok=True):
        git("branch", args[1], "main")
    of(args[0])["base"] = args[1]; save()
elif what == "back":
    git("update-ref", "refs/heads/" + of(args[0])["branch"], args[1])
elif what == "push":
    commit("main", "somebody else's", write(args[0], args[1]))
elif what == "gh":
    with open(os.path.join(here, "log"), "a") as f:
        f.write(json.dumps(args) + "\n")
    down = os.path.join(here, "down")
    if os.path.exists(down):
        words, _, part = open(down).read().strip().partition("\t")
        if part in " ".join(args):
            sys.stderr.write(words + "\n"); sys.exit(1)
    given = dict(a.split("=", 1) for f, a in zip(args, args[1:]) if f == "-f")
    text = " ".join(args)
    # A machine's own GH_TOKEN counts as the sign-in of gh.
    key, wanted = os.environ.get("GH_TOKEN", ""), os.path.join(here, "key")
    wanted = open(wanted).read().strip() if os.path.exists(wanted) else ""
    changes = re.search("-X (POST|PATCH|PUT)|^pr merge", text) or "mutation" in given.get("query", "")
    if wanted:
        with open(os.path.join(here, "keys"), "a") as f:
            f.write(("git" if key == wanted else "own") + (" changes\n" if changes else " looks\n"))
    if (not wanted or key != wanted) and os.path.exists(os.path.join(here, "none")):
        sys.stderr.write("To get started with GitHub CLI, please run:  gh auth login\n"); sys.exit(4)
    if wanted and key != wanted and changes:
        # A test's own is said back, to see that it is taken out; a real one, which the machine may have, is not.
        said = key if re.fullmatch("[a-z-]+", key) else ""
        sys.stderr.write(f"gh: Resource not accessible by personal access token (HTTP 403) {said}\n"); sys.exit(1)
    if "autoMergeAllowed" in given.get("query", ""):
        rules = os.path.join(here, "rules")
        kinds = json.load(open(rules)) if os.path.exists(rules) else []
        assert (given["owner"], given["name"], given["ref"]) == ("acme", "widget", "refs/heads/" + given["base"]), given
        print(json.dumps({"data": {"repository": {"autoMergeAllowed": not os.path.exists(os.path.join(here, "no-auto")), "mergeQueue": None,
            "ref": {"refUpdateRule": None, "rules": {"nodes": [{"type": k, "parameters": {"requiredApprovingReviewCount": 1 if k == "PULL_REQUEST" else None}} for k in kinds]}}}}}))
    elif "viewerDefaultMergeMethod" in given.get("query", ""):
        print(json.dumps({"data": {"repository": {"viewerDefaultMergeMethod": "MERGE", "squashMergeAllowed": True,
            "mergeCommitAllowed": False, "rebaseMergeAllowed": True}}}))
    elif "mutation" in given.get("query", ""):
        p = of(given["id"].removeprefix("PR_"))
        if "disablePullRequestAutoMerge(" in given["query"]:
            if not p.get("auto"):
                sys.stderr.write("gh: Can't disable auto-merge for this pull request.\n"); sys.exit(1)
            p["auto"] = None
        elif "dequeuePullRequest(" in given["query"]:
            p["says"]["isInMergeQueue"] = "no"
        else:
            sys.exit("the stand-in knows no such change")
        print("{}")
    elif args[:2] == ["pr", "merge"]:
        p, state = of(args[2]), of(args[2])["says"].get("mergeStateStatus", "CLEAN")
        assert args[3:6] == ["--repo", "acme/widget", "--auto"] and args[6] == "--squash" and args[7] == "--match-head-commit", args
        if args[8] != tip(p) or os.path.exists(os.path.join(here, "no-auto")):
            sys.stderr.write("GraphQL: Head branch was modified, or auto merge is not allowed for this repository\n"); sys.exit(1)
        if state == "CLEAN":
            merge(p, "squash", "me")
        else:
            p["auto"] = "squash"
    elif "-X PUT" in text and "/update-branch" in text:
        p = of(re.search(r"pulls/(\d+)/", text).group(1))
        if given["expected_head_sha"] != tip(p):
            sys.stderr.write("gh: expected head sha didn't match current head ref. (HTTP 422)\n"); sys.exit(1)
        commit(p["branch"], "", lambda at: git("merge", "-q", "--no-ff", "-m", "Merge branch 'main'", p["base"], cwd=at))
        p["says"]["mergeStateStatus"] = "BLOCKED"; print("Updating pull request branch.")
    elif "graphql" in args:
        out = {}
        for n in re.findall(r"pullRequest\(number: (\d+)\)", given["query"]):
            p = of(n); says = p["says"]; head = tip(p)
            clash = p["state"] == "OPEN" and clashes(p, head)
            out["p" + n] = {"number": p["number"], "url": p["url"], "state": p["state"], "headRefOid": head,
                "mergeable": "CONFLICTING" if clash else "MERGEABLE", "mergeStateStatus": says.get("mergeStateStatus", "CLEAN"),
                "reviewDecision": says.get("reviewDecision"), "isInMergeQueue": says.get("isInMergeQueue") == "yes",
                "mergeCommit": {"oid": p["merged_as"]} if p.get("merged_as") and says.get("mergeCommit") != "none" else None,
                "mergedBy": {"login": p["by"]} if p["state"] == "MERGED" else None,
                "timelineItems": {"nodes": [{"actor": {"login": p["by"]}}] if p["state"] == "CLOSED" else []}}
            if "statusCheckRollup" in given["query"]:
                out["p" + n]["commits"] = {"nodes": [{"commit": {"statusCheckRollup": {"state": says["checks"]} if "checks" in says else None}}]}
            if "autoMergeRequest" in given["query"]:
                out["p" + n] |= {"id": "PR_" + n, "autoMergeRequest": {"enabledAt": "2026-01-01T00:00:00Z"} if p.get("auto") else None,
                                 "stopped": {"nodes": [{"reason": p["stopped"], "actor": {"__typename": "Bot", "login": "github-merge-queue"} if p.get("bot") else {"__typename": "User", "login": "ann"}}] if p.get("stopped") else []}}
        print(json.dumps({"data": {"repository": out}}))
    elif "-X PATCH" in text:
        p = of(re.search(r"repos/acme/widget/pulls/(\d+)", text).group(1)); tip(p)
        p.update(state="CLOSED", by="me"); print("closed")
    elif "-X POST repos/acme/widget/git/refs" in text:
        assert given["sha"] == "0" * 40, given
        sys.stderr.write("gh: Object does not exist (HTTP 422)\n"); sys.exit(1)
    elif "-X POST repos/acme/widget/pulls" in text and given["head"] == given["base"]:
        sys.stderr.write("gh: Validation Failed (HTTP 422)\nNo commits between main and main\n"); sys.exit(1)
    elif "-X POST repos/acme/widget/pulls" in text:
        head = git("rev-parse", "--verify", "-q", "refs/heads/" + given["head"], ok=True)
        if not head or any(p["state"] == "OPEN" and p["branch"] == given["head"] for p in pulls):
            sys.stderr.write("gh: Validation Failed (HTTP 422)\n"); sys.exit(1)
        n, first = 7 + len(pulls), os.path.join(here, "state")
        p = {"number": n, "url": f"https://github.com/acme/widget/pull/{n}", "state": "OPEN", "branch": given["head"],
             "base": given["base"], "title": given["title"], "body": given["body"], "head": "", "says": {"mergeStateStatus": open(first).read()} if os.path.exists(first) else {}}
        pulls.append(p); line(p)
    elif "-X GET repos/acme/widget/pulls" in text and given.get("state") == "all":
        for p in reversed(pulls):
            if "acme:" + p["branch"] == given["head"]:
                line(p)
    elif asked := re.search(r"repos/acme/widget/(?:commits/(\w+)/(check-runs|status)|actions/(runs)\?head_sha=(\w+))", text):
        at, kind = asked.group(1) or asked.group(4), asked.group(2) or asked.group(3)
        for p, r, run in ((p, r, run) for p in pulls for r, run in enumerate(runs_of(p)) if run.get("at") == at):
            if kind == "status" and run["other"]:
                print(run["other"])
            for n, (name, end, _, *last) in enumerate(run["jobs"] if kind != "status" else []):
                times = "2003\t2006" if last == ["last"] else "1000\t2000"
                if last == ["elsewhere"]:
                    if kind != "runs":
                        print(f"{p['number'] * 100 + r * 10 + n}\t{name}\tcompleted\t{end}\thttps://scan.example.invalid/{n}\t{times}\t1")
                    continue
                state, job = "completed" if end else "in_progress", p["number"] * 100 + r * 10 + n + 5 * (run.get("time", 1) - 1)
                print(state if kind == "runs" else f"{job}\t{name}\t{state}\t{end}\thttps://github.com/acme/widget/actions/runs/{p['number']}/job/{job}\t{times}\t1")
    elif "repos/acme/widget/actions/runs?event=merge_group&" in text:
        for run in (run for p in pulls for run in p.get("line", [])):
            print(f"{run['branch']}\t{run['at']}\t{run['made']}")
    elif asked := re.search(r"repos/acme/widget/actions/jobs/(\d+)/logs", text):
        job = int(asked.group(1)); log = runs_of(of(job // 100))[job // 10 % 10]["jobs"][job % 5][2]
        if log is None:
            sys.stderr.write("gh: Resource not accessible by integration (HTTP 403)\n"); sys.exit(1)
        print(log)
    elif asked := re.search(r"repos/acme/widget/actions/runs/(\d+)(/rerun-failed-jobs)?( |$)", text):
        run = of(asked.group(1)).get("ran", {})
        if asked.group(2):
            assert changes and run.get("time", 1) == 1 and all(j[1] for j in run["jobs"]), run
            print("{}")
        else:
            over = all(j[1] for j in run["jobs"])
            print(f"{run.get('time', 1)}\t{'completed' if over else 'in_progress'}")
    elif args[:2] == ["api", "repos/acme/widget"]:
        print("false" if os.path.exists(os.path.join(here, "reader")) else "true")
    else:
        sys.stderr.write("the stand-in knows no such request\n"); sys.exit(1)
    save()
