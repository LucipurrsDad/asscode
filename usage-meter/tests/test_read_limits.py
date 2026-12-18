"""Claude plan limits come only from Claude Code's status-line report. No network, no credentials.
Run: python3 -m unittest discover -s usage-meter/tests"""
import importlib.util
import json
import os
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
HELPER = os.path.join(HERE, "..", "package", "contents", "helper")
spec = importlib.util.spec_from_file_location("usage_meter_helper", os.path.join(HELPER, "usage_meter_helper.py"))
helper = importlib.util.module_from_spec(spec)
spec.loader.exec_module(helper)


class ReadLimits(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        os.environ["XDG_RUNTIME_DIR"] = self.dir
        os.makedirs(os.path.join(self.dir, "usage-meter"), mode=0o700)
        self.now = time.time()

    def report(self, updated, five=2.0, week=81.0, resets=3600):
        with open(os.path.join(self.dir, "usage-meter", "limits-claude.json"), "w") as f:
            json.dump({"tool": "claude", "source": "Claude Code status line (rate_limits)", "updated": updated,
                       "windows": {"five_hour": {"used_percentage": five, "resets_at": self.now + resets},
                                   "seven_day": {"used_percentage": week, "resets_at": self.now + 4 * 86400}}}, f)

    def claude(self):
        return next(t for t in helper.read_limits(self.now)["tools"] if t["key"] == "claude")

    def test_no_report_gives_explicit_unavailable_row(self):
        entry = self.claude()
        self.assertEqual(entry["windows"], [])
        self.assertIn("Claude Code", entry["unavailable"])
        self.assertTrue(entry["error"])          # AssCode admission refuses with this reason (fail closed)

    def test_fresh_report(self):
        self.report(self.now - 60)
        entry = self.claude()
        self.assertEqual([w["key"] for w in entry["windows"]], ["five_hour", "seven_day"])
        self.assertEqual(entry["windows"][0]["remaining"], 98.0)
        self.assertFalse(entry["stale"])
        self.assertNotIn("error", entry)

    def test_old_report_is_stale(self):
        self.report(self.now - 16 * 60)
        self.assertTrue(self.claude()["stale"])

    def test_passed_window_dropped(self):
        self.report(self.now - 60, resets=-10)
        self.assertEqual([w["key"] for w in self.claude()["windows"]], ["seven_day"])

    def test_statusline_writes_what_reader_reads(self):
        import subprocess, sys
        payload = {"rate_limits": {"five_hour": {"used_percentage": 12, "resets_at": self.now + 999},
                                   "seven_day": {"used_percentage": 40, "resets_at": self.now + 9999}},
                   "model": {"display_name": "Opus"}}
        out = subprocess.run([sys.executable, os.path.join(HELPER, "claude_statusline.py")], input=json.dumps(payload),
                             capture_output=True, text=True, env=dict(os.environ), check=True).stdout
        self.assertIn("5h 88% left", out)
        self.assertEqual(self.claude()["windows"][0]["remaining"], 88.0)

    def test_helper_never_reads_claude_login(self):
        with open(os.path.join(HELPER, "usage_meter_helper.py")) as f:
            source = f.read()
        for needle in (".credentials.json", "accessToken", "api.anthropic.com", "oauth"):
            self.assertNotIn(needle, source)


if __name__ == "__main__":
    unittest.main()
