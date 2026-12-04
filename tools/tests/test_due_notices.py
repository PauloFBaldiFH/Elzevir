# SPDX-License-Identifier: GPL-3.0-or-later
"""The recorder of Koha's notices before and on the due date
(docs/specs/circulation/due-notices.md, item 18)."""
import importlib.util
import io
import json
from pathlib import Path
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("due_notices", ROOT / "tools/koha-parity/due_notices.py")
due_notices = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(due_notices)


def answers(sql):
    if sql.startswith("SELECT CURDATE()"):
        return [["2026-12-03"]]
    if "FROM branches" in sql:
        return [["MAIN", "Main@Example.org"], ["EAST", "east@example.org"], ["NONE", None]]
    if "FROM borrowers" in sql:
        return [["1", "MAIN"], ["2", "EAST"]]
    return [
        ["1", "PREDUE", "email", "east@example.org", "14 "],
        ["2", "DUEDGST", "email", "main@example.org", "9  8 "],
        ["1", "PREDUE", "sms", "main@example.org", "14"],
        ["1", "PREDUE", "phone", "main@example.org", "x"],
    ]


class RecorderTests(unittest.TestCase):
    def test_numbers_branches_and_transports_and_phone_counted(self):
        out = io.StringIO()
        with mock.patch.object(due_notices, "query", lambda _db, sql: answers(sql)), \
                mock.patch("sys.argv", ["due_notices.py", "koha"]), mock.patch("sys.stdout", out):
            due_notices.main()
        recorded = json.loads(out.getvalue())
        self.assertEqual(recorded["day"], "2026-12-03")
        self.assertEqual(recorded["not_compared"], 1)
        self.assertEqual(
            recorded["notices"],
            [
                # One loan: the branch that sent it.
                {"borrowernumber": 1, "letter_code": "PREDUE", "branchcode": "EAST", "itemnumbers": [14],
                 "message_transport_type": "email"},
                # A digest: the patron's home branch, whatever branch sent it.
                {"borrowernumber": 2, "letter_code": "DUEDGST", "branchcode": "EAST", "itemnumbers": [8, 9],
                 "message_transport_type": "email"},
                # By SMS too, each transport its own notice (message-preferences.md, item 28).
                {"borrowernumber": 1, "letter_code": "PREDUE", "branchcode": "MAIN", "itemnumbers": [14],
                 "message_transport_type": "sms"},
            ],
        )


if __name__ == "__main__":
    unittest.main()
