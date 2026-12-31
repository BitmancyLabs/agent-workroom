#!/usr/bin/env python3
"""Say which of the page's npm packages their makers gave up: every release in the lock file that the registry marks
`deprecated`, with the maker's words, and whether we chose it ourselves or which package brings it. Needs the network.

An exception is an entry in given_up_allowed.json, beside this file, with a last day at most 90 days ahead:
  {"name": "@a/b", "version": "1.2.3", "reason": "why it can wait", "until": "YYYY-MM-DD"}

Exit 1: a release is marked, or an exception is refused. Otherwise 2: the registry did not tell of every release, or a
file here could not be read. 0: every release was asked, and none is marked but those with an exception."""
import concurrent.futures
import datetime
import http.client
import json
import pathlib
import sys
import time
import urllib.parse
import urllib.request

HERE = pathlib.Path(__file__).resolve().parent
LOCK = HERE.parent / "crates/workroom/web-app/package-lock.json"
ALLOWED = HERE / "given_up_allowed.json"
REGISTRY = "https://registry.npmjs.org"
AT_ONCE = 12
TRIES = 3
TIMEOUT = 5  # seconds without a word from the registry
PAUSE = 1  # seconds before the second try, twice that before the third
MOST_DAYS = 90


def releases(packages):
    """Each (name, version) in the lock file's packages, with who asks for it: "we chose it" or "NAME VERSION"."""
    def release(where):
        p = packages[where]
        return p.get("name") or where.rsplit("node_modules/", 1)[-1], p["version"]

    found = {release(where): set() for where in packages if where}
    for where, p in packages.items():
        kinds = ["dependencies", "optionalDependencies", "peerDependencies"] + ([] if where else ["devDependencies"])
        for name in {n for kind in kinds for n in p.get(kind, {})}:
            # As Node.js looks for it: in the package's own node_modules, then in that of each folder above.
            at = where
            while f"{at}/node_modules/{name}".lstrip("/") not in packages and at:
                at = at.rpartition("node_modules/")[0].rstrip("/")
            place = f"{at}/node_modules/{name}".lstrip("/")
            if place in packages:
                found[release(place)].add(" ".join(release(where)) if where else "we chose it")
    return found


def ask(registry, name, version):
    """(the maker's words or None, None), or (None, why the registry could not be asked)."""
    url = f"{registry}/{urllib.parse.quote(name, safe='@/')}/{urllib.parse.quote(version)}"
    for n in range(TRIES):
        time.sleep(PAUSE * n)
        try:
            with urllib.request.urlopen(url, timeout=TIMEOUT) as r:
                answer = json.load(r)
            if isinstance(answer, dict) and answer.get("version") == version:
                return answer.get("deprecated") or None, None
            why = "the answer is not about this release"
        except (OSError, http.client.HTTPException, ValueError) as e:
            why = str(e) or type(e).__name__
    return None, why


def exceptions(entries, today):
    """The releases that may stay for now, and what is wrong with each entry that is refused."""
    good, refused = {}, []
    for e in entries:
        try:
            name, version, reason, until = (e[k].strip() for k in ("name", "version", "reason", "until"))
            left = (datetime.date.fromisoformat(until) - today).days
        except (KeyError, TypeError, AttributeError, ValueError):
            name = version = reason = ""
        if not (name and version and reason):
            refused.append(f"{e}: it needs a name, a version, a reason and until (YYYY-MM-DD)")
        elif left < 0:
            refused.append(f"{name} {version}: it ran out on {until}")
        elif left > MOST_DAYS:
            refused.append(f"{name} {version}: {until} is more than {MOST_DAYS} days ahead")
        else:
            good[name, version] = f"until {until}: {reason}"
    return good, refused


def main(registry=REGISTRY, lock=LOCK, allowed=ALLOWED, today=None):
    try:
        asked = releases(json.loads(lock.read_text())["packages"])
        good, refused = exceptions(json.loads(allowed.read_text()), today or datetime.date.today())
    except (OSError, ValueError, KeyError, TypeError) as e:
        print(f"given_up: could not read the lock file or the exceptions: {e!r}")
        return 2
    for text in refused:
        print(f"REFUSED exception {text}")
    with concurrent.futures.ThreadPoolExecutor(AT_ONCE) as pool:
        answers = dict(zip(asked, pool.map(lambda r: ask(registry, *r), asked)))
    marked = {r: words for r, (words, _) in answers.items() if words}
    for r, words in marked.items():
        print(f"{'allowed' if r in good else 'GIVEN UP'} {' '.join(r)}: {words}")
        print(f"  from: {', '.join(sorted(asked[r])) or 'not known'}")
        if r in good:
            print(f"  exception {good[r]}")
    unasked = {r: why for r, (_, why) in answers.items() if why}
    for r, why in list(unasked.items())[:5]:
        print(f"NOT ASKED {' '.join(r)}: {why}")
    bad = len(marked.keys() - good.keys())
    print(f"given_up: {len(asked)} npm releases, {bad} given up, {len(marked) - bad} allowed for now")
    if unasked:
        print(f"given_up: {len(unasked)} of {len(asked)} releases could not be asked ({TRIES} tries each)")
    return 1 if bad or refused else 2 if unasked else 0


if __name__ == "__main__":
    sys.exit(main())
