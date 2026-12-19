# SPDX-License-Identifier: GPL-3.0-or-later
"""Check release selection against real annotated and lightweight Git tags."""

import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "release-source.sh"
TAG = "v0.1.0-alpha.4"


class ReleaseSource(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.repo = Path(folder.name)
        self.git("init", "-b", "main")
        self.git("config", "user.name", "Release test")
        self.git("config", "user.email", "test@example.org")
        self.git("commit", "--allow-empty", "-m", "candidate")
        self.candidate = self.git("rev-parse", "HEAD")
        self.git("tag", "-a", TAG, "-m", "annotated")
        self.git("tag", "v0.1.0-alpha.5")
        self.git("commit", "--allow-empty", "-m", "later work")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, text=True).strip()

    def select(self, tag, ref="refs/heads/main", event="workflow_dispatch"):
        return subprocess.run(
            ["bash", SCRIPT, event, ref, tag], cwd=self.repo,
            capture_output=True, text=True, check=False,
        )

    def test_retry_pins_the_original_commit(self):
        for tag in [TAG, "v0.1.0-alpha.5"]:
            result = self.select(tag)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, f"tag={tag}\ncommit={self.candidate}\n")

    def test_retry_rejects_invalid_or_unrelated_tags(self):
        self.git("tag", "v0.1.0")
        self.git("checkout", "-q", "-b", "other")
        self.git("commit", "--allow-empty", "-m", "unmerged")
        self.git("tag", "v1.0.0-rc.1")
        self.git("checkout", "-q", "main")
        for tag in ["", "main", TAG + "^{}", TAG + "\ncommit=main", "v0.1.0",
                    "v1.0.0-rc.1", "v1.0.0-missing", "v1.0.0-" + "x" * 40]:
            with self.subTest(tag=tag):
                self.assertNotEqual(self.select(tag).returncode, 0)
        self.assertNotEqual(self.select(TAG, "refs/heads/other").returncode, 0)

    def test_tag_push_still_accepts_stable_and_checks_the_target(self):
        self.git("tag", "v1.0.0")
        ref = "refs/tags/v1.0.0"
        self.assertEqual(self.select("v1.0.0", ref, "push").returncode, 0)
        self.assertNotEqual(self.select(TAG, ref, "push").returncode, 0)
        self.assertNotEqual(self.select(TAG, "refs/tags/" + TAG, "push").returncode, 0)
