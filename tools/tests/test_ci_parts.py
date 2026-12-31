# SPDX-License-Identifier: GPL-3.0-or-later
"""What the workflows must keep: the parts of the browser checks, the keys of the caches, and
the check of the desktop window that a ruleset can require."""

import hashlib
import json
import os
import pathlib
import re
import subprocess
import textwrap
import tomllib
import unittest

ROOT = pathlib.Path(__file__).parents[2]
WORKFLOW = ROOT / ".github/workflows/ci.yml"


class BrowserParts(unittest.TestCase):
    def test_every_check_names_a_part_that_runs(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        job = text.split("\n  e2e-part:\n", 1)[1].split("\n  e2e:\n", 1)[0]
        parts = re.search(r"part: \[([\d, ]+)\]", job)[1].split(", ")
        conditions = re.findall(r"^        if: (.+)$", job, re.MULTILINE)
        self.assertEqual({f"matrix.part == {part}" for part in parts}, set(conditions))
        self.assertIn(f"of {len(parts)}\n", job)


class CacheKeys(unittest.TestCase):
    def test_the_caches_change_with_the_build_profiles(self):
        profiles = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["profile"]
        digest = hashlib.sha256(json.dumps(profiles, sort_keys=True).encode()).hexdigest()[:8]
        for name in ("ci.yml", "main.yml", "public-servers.yml"):
            text = (ROOT / ".github/workflows" / name).read_text(encoding="utf-8")
            self.assertIn(f'RUST_PROFILE_DIGEST: "{digest}"', text, name)


class DesktopWindow(unittest.TestCase):
    def setUp(self):
        self.text = (ROOT / ".github/workflows/desktop.yml").read_text(encoding="utf-8")

    def test_every_pull_request_gets_the_check(self):
        # With `paths` here, a pull request that leaves the window alone would wait forever.
        event = self.text.split("\n  pull_request:\n", 1)[1].split("  workflow_dispatch:", 1)[0]
        self.assertNotIn("paths", event)

    def test_the_paths_of_a_push_are_those_looked_for_in_a_pull_request(self):
        pushed = json.loads(re.search(r"^    paths: (\[.+\])$", self.text, re.MULTILINE)[1])
        looked = re.search(r"HEAD\^1 HEAD -- (.+)\)$", self.text, re.MULTILINE)[1].split()
        self.assertEqual([path.removesuffix("/**") for path in pushed], looked)

    def test_the_check_fails_unless_the_systems_passed_or_had_nothing_to_check(self):
        script = self.text.split("\n  window:\n", 1)[1].split("        run: |\n", 1)[1]
        for changed, result, passes in (
            ("true", "success", True),
            ("true", "failure", False),
            ("true", "cancelled", False),
            ("true", "skipped", False),
            ("false", "skipped", True),
            ("", "skipped", False),
        ):
            with self.subTest(changed=changed, result=result):
                run = subprocess.run(
                    ["bash", "-e", "-c", textwrap.dedent(script)],
                    env={"CHANGED": changed, "RESULT": result, "PATH": os.environ["PATH"]},
                    capture_output=True,
                    check=False,
                )
                self.assertEqual(run.returncode == 0, passes)


if __name__ == "__main__":
    unittest.main()
