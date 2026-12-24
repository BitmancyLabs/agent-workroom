"""The short list of services on the Tools page (known-services.json): each entry is whole, in plain words, with an
address Workroom takes. Nothing here asks a service."""
# seconds: 1
import datetime
import importlib.util
import json
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("known_services", ROOT / "scripts" / "known_services.py")
ks = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ks)
LIST = json.loads(ks.LIST.read_text())


class TestKnownServices(unittest.TestCase):
    def test_every_entry_is_whole(self):
        for s in LIST:
            with self.subTest(s.get("id")):
                self.assertEqual(set(s) - {"how"}, {"id", "name", "group", "can", "url", "needs", "page", "read"})
                self.assertRegex(s["id"], r"^[a-z0-9]+(-[a-z0-9]+)*$")
                self.assertLessEqual(len(s["name"]), 60)
                self.assertIn(s["needs"], ("nothing", "key", "sign-in"))
                self.assertEqual("how" in s, s["needs"] != "nothing", "says where to get a key, or what to mind about signing in, exactly when it needs that")
                # As the settings take a remote tool: https, and nothing but a host and a path.
                self.assertRegex(s["url"], r"^https://[a-z0-9.-]+\.[a-z]+(/[A-Za-z0-9._/-]*)?$")
                self.assertRegex(s["page"], r"^https://")
                self.assertLessEqual(datetime.date.fromisoformat(s["read"]), datetime.datetime.now(datetime.timezone.utc).date())

    def test_it_reads_as_plain_words(self):
        for s in LIST:
            with self.subTest(s["id"]):
                # It ends a sentence of the form: "With it, your agents can ...".
                self.assertRegex(s["can"], r"^[A-Z].*[^.]$")
                self.assertLessEqual(len(s["can"]), 90)
                if "how" in s:
                    self.assertRegex(s["how"], r"\.$")
                # But for the words on the service's own button, in quotes, and an address.
                ours = re.sub(r"“[^”]*”|\S+\.com\b", "", f"{s['can']} {s.get('how', '')}")
                self.assertNotRegex(ours, r"(?i)\b(mcp|oauth|bearer|endpoint|header)\b")

    def test_no_entry_is_put_before_another(self):
        groups = list(dict.fromkeys(s["group"] for s in LIST))
        self.assertEqual([(s["group"], s["name"].lower()) for s in LIST],
                         [(g, n) for g in groups for n in sorted(s["name"].lower() for s in LIST if s["group"] == g)])
        for field in ("id", "name", "url"):
            self.assertEqual(len({s[field].lower() for s in LIST}), len(LIST), f"two entries with one {field}")

    def test_what_the_script_says_of_an_answer(self):
        for got in (200, 400, 401, 403, 405, 406):
            self.assertTrue(ks.verdict(got).startswith("answers"), got)
        for got in (301, 404, 410, 503, "timed out"):
            self.assertTrue(ks.verdict(got).startswith("look"), got)


if __name__ == "__main__":
    unittest.main()
