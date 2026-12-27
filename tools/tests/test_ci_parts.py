# SPDX-License-Identifier: GPL-3.0-or-later
"""What the workflows must keep: the parts of the browser checks, and the keys of the caches."""

import hashlib
import json
import pathlib
import re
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


if __name__ == "__main__":
    unittest.main()
