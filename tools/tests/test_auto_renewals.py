# SPDX-License-Identifier: GPL-3.0-or-later
"""The recorder of Koha's automatic renewals
(docs/specs/circulation/automatic-renewal.md, item 21)."""
import importlib.util
import io
import json
from pathlib import Path
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("auto_renewals", ROOT / "tools/koha-parity/auto_renewals.py")
auto_renewals = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(auto_renewals)


def answers(sql):
    if "FROM branches" in sql:
        return [["MAIN", "Main@Example.org"], ["NONE", None]]
    if "FROM issues" in sql:
        return [
            ["1", "7", None, "2026-12-17 23:59:00", "1"],
            ["4", "7", "auto_too_soon", "2026-12-13 23:59:00", "0"],
        ]
    assert "time_queued >= '2026-12-03 15:00:00'" in sql, sql
    return [
        ["7", "AUTO_RENEWALS", "email", "main@example.org", "1 "],
        ["8", "AUTO_RENEWALS_DGST", "email", "main@example.org", "9  7 "],
        ["9", "AUTO_RENEWALS", "sms", "main@example.org", "x"],
    ]


class RecorderTests(unittest.TestCase):
    def record(self, run_at):
        out = io.StringIO()
        with mock.patch.object(auto_renewals, "query", lambda _db, sql: answers(sql)), \
                mock.patch("sys.argv", ["auto_renewals.py", "koha", run_at]), \
                mock.patch("sys.stdout", out):
            auto_renewals.main()
        return json.loads(out.getvalue())

    def test_numbers_dates_and_codes_only_and_sms_counted(self):
        recorded = self.record("2026-12-03 15:00:00")
        self.assertEqual(recorded["run_at"], "2026-12-03 15:00:00")
        self.assertEqual(recorded["not_by_email"], 1)
        self.assertEqual(
            recorded["loans"],
            [
                {"itemnumber": 1, "borrowernumber": 7, "result": None,
                 "due": "2026-12-17 23:59:00", "renewals": 1},
                {"itemnumber": 4, "borrowernumber": 7, "result": "auto_too_soon",
                 "due": "2026-12-13 23:59:00", "renewals": 0},
            ],
        )
        self.assertEqual(
            recorded["notices"],
            [
                {"borrowernumber": 7, "letter_code": "AUTO_RENEWALS", "branchcode": "MAIN", "itemnumbers": [1]},
                {"borrowernumber": 8, "letter_code": "AUTO_RENEWALS_DGST", "branchcode": "MAIN", "itemnumbers": [7, 9]},
            ],
        )

    def test_a_start_that_is_not_a_moment_is_refused(self):
        with self.assertRaises(SystemExit):
            self.record("2026-12-03'; DROP TABLE issues; --")


if __name__ == "__main__":
    unittest.main()
