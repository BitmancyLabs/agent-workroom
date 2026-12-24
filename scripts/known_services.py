#!/usr/bin/env python3
"""Do the services of the Tools page's short list still answer at their addresses?

Asks each address of web-app/src/pages/known-services.json once, with no key and nothing of this machine, and says what
came back. For whoever changes the list: no test and no part of Workroom runs it, because it goes out to other people's
services. A "look" is no proof that an address is gone; read the service's own help page (the entry's `page`) then.

    python3 scripts/known_services.py [ID ...]
"""
import json
import pathlib
import sys
import urllib.error
import urllib.request

LIST = pathlib.Path(__file__).resolve().parents[1] / "crates/workroom/web-app/src/pages/known-services.json"


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """Workroom follows none either: an address that sends on to another one is not the one to list."""

    def redirect_request(self, *args):
        return None


def answer(url):
    """The status `url` answers a plain GET with, or why there is none."""
    ask = urllib.request.Request(url, headers={"Accept": "application/json, text/event-stream", "User-Agent": "mcp-address-check"})
    try:
        with urllib.request.build_opener(NoRedirect).open(ask, timeout=15) as reply:
            return reply.status
    except urllib.error.HTTPError as e:
        return e.code
    except OSError as e:
        return str(getattr(e, "reason", e))


def verdict(got):
    """A service of this kind takes a POST, so a GET is often refused: only what says "nothing here" is worth a look."""
    if not isinstance(got, int):
        return f"look: no answer ({got})"
    if 300 <= got < 400:
        return f"look: it sends on to another address ({got})"
    if got in (404, 410) or got >= 500:
        return f"look: {got}"
    return f"answers ({got})"


def main(ids):
    services = json.loads(LIST.read_text())
    unknown = set(ids) - {s["id"] for s in services}
    if unknown:
        sys.exit(f"known_services: not on the list: {', '.join(sorted(unknown))}")
    bad = 0
    for s in services:
        if ids and s["id"] not in ids:
            continue
        said = verdict(answer(s["url"]))
        bad += said.startswith("look")
        print(f"{s['id']:<18}{said}  {s['url']}" + (f"  help: {s['page']}" if said.startswith("look") else ""))
    return 1 if bad else 0


if __name__ == "__main__":
    if any(a.startswith("-") for a in sys.argv[1:]):
        print(__doc__)
        sys.exit(0 if sys.argv[1] in ("-h", "--help") else 2)
    sys.exit(main(sys.argv[1:]))
