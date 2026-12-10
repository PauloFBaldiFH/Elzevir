#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Records the notices before and on the due date Koha queued on the oracle's copy
(docs/specs/circulation/due-notices.md, item 18).

    sudo python3 -I tools/koha-parity/due_notices.py koha_library > koha-notices.json

Run on the copy after `due-notices-setup.sql` and
`advance_notices.pl -c --itemscontent itemnumber`, which leave in each e-mail and SMS
letter only its Items, one `itemnumber` per line. It only reads `message_queue`, `branches` and
`borrowers`, with the `mysql` client, and writes numbers and codes: no name, address,
card number or barcode.

The branch of a notice of one loan is the one whose e-mail Koha sent it from, the loan's;
for a digest it is the patron's home branch, which Koha's letter names (`send_digests`).
"""

import json
import re
import subprocess
import sys

LETTERS = ("PREDUE", "PREDUEDGST", "DUE", "DUEDGST")
# The Elzevir's e-mail and mobile transports; Koha's phone and print are counted only.
COMPARED = ("email", "sms")
DIGESTS = ("PREDUEDGST", "DUEDGST")


def query(database, sql):
    """The rows of `sql`, as lists of text; NULL is None."""
    out = subprocess.run(
        ["mysql", "--batch", "--skip-column-names", "--raw", database, "-e", sql],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return [
        [None if cell == "NULL" else cell for cell in line.split("\t")]
        for line in out.splitlines()
    ]


def main():
    database = sys.argv[1]
    (day,) = query(database, "SELECT CURDATE()")[0]
    senders = {
        email.lower(): code
        for code, email in query(database, "SELECT branchcode, branchemail FROM branches")
        if email
    }
    homes = dict(query(database, "SELECT borrowernumber, branchcode FROM borrowers"))
    codes = ", ".join(f"'{code}'" for code in LETTERS)
    rows = query(
        database,
        "SELECT borrowernumber, letter_code, message_transport_type, from_address, "
        "REPLACE(REPLACE(content, '\\r', ' '), '\\n', ' ') FROM message_queue "
        f"WHERE letter_code IN ({codes}) AND DATE(time_queued) = CURDATE() "
        "ORDER BY message_id",
    )
    notices, not_compared = [], 0
    for borrowernumber, letter, transport, sender, content in rows:
        if transport not in COMPARED:
            not_compared += 1
            continue
        branch = homes.get(borrowernumber) if letter in DIGESTS else senders.get((sender or "").lower())
        notices.append(
            {
                "borrowernumber": int(borrowernumber),
                "letter_code": letter,
                "branchcode": branch or "",
                "itemnumbers": sorted(int(n) for n in re.findall(r"\d+", content or "")),
                "message_transport_type": transport,
            }
        )
    json.dump({"day": day, "notices": notices, "not_compared": not_compared}, sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main()
