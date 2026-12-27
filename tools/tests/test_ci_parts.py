# SPDX-License-Identifier: GPL-3.0-or-later
"""The browser checks of ci.yml are split into parts: none may name a part that never runs."""

import pathlib
import re
import unittest

WORKFLOW = pathlib.Path(__file__).parents[2] / ".github/workflows/ci.yml"


class BrowserParts(unittest.TestCase):
    def test_every_check_names_a_part_that_runs(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        job = text.split("\n  e2e-part:\n", 1)[1].split("\n  e2e:\n", 1)[0]
        parts = re.search(r"part: \[([\d, ]+)\]", job)[1].split(", ")
        conditions = re.findall(r"^        if: (.+)$", job, re.MULTILINE)
        self.assertEqual({f"matrix.part == {part}" for part in parts}, set(conditions))
        self.assertIn(f"of {len(parts)}\n", job)


if __name__ == "__main__":
    unittest.main()
