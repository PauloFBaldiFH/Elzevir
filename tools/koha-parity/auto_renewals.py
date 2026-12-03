#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Records the automatic renewals Koha made on the oracle's copy
(docs/specs/circulation/automatic-renewal.md, item 21).

    sudo python3 -I tools/koha-parity/auto_renewals.py koha_library '2026-12-03 15:00:00' > koha-run.json

Run on the copy after `auto-renewals-setup.sql` and `automatic_renewals.pl -c`, whose start
is the second argument; the setup leaves in each e-mail letter only its Items, one
`itemnumber` per line. It only reads `issues`, `message_queue` and `branches`, with the
`mysql` client, and writes numbers, dates and codes: no name, address, card number or
barcode.

Both letters come from the patron's home branch (`from_email_address` of the patron's
library), which the recorder finds by the branch's e-mail.
"""

import json
import re
import subprocess
import sys

LETTERS = ("AUTO_RENEWALS", "AUTO_RENEWALS_DGST")
MOMENT = re.compile(r"^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$")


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
    database, run_at = sys.argv[1], sys.argv[2]
    if not MOMENT.match(run_at):
        sys.exit("the start of the run is YYYY-MM-DD HH:MM:SS")
    senders = {
        email.lower(): code
        for code, email in query(database, "SELECT branchcode, branchemail FROM branches")
        if email
    }
    loans = [
        {
            "itemnumber": int(itemnumber),
            "borrowernumber": int(borrowernumber),
            "result": result,
            "due": due,
            "renewals": int(renewals),
        }
        for itemnumber, borrowernumber, result, due, renewals in query(
            database,
            "SELECT itemnumber, borrowernumber, auto_renew_error, date_due, renewals_count "
            "FROM issues WHERE auto_renew = 1 ORDER BY itemnumber",
        )
    ]
    codes = ", ".join(f"'{code}'" for code in LETTERS)
    rows = query(
        database,
        "SELECT borrowernumber, letter_code, message_transport_type, from_address, "
        "REPLACE(REPLACE(content, '\\r', ' '), '\\n', ' ') FROM message_queue "
        f"WHERE letter_code IN ({codes}) AND time_queued >= '{run_at}' ORDER BY message_id",
    )
    notices, not_by_email = [], 0
    for borrowernumber, letter, transport, sender, content in rows:
        if transport != "email":
            not_by_email += 1
            continue
        notices.append(
            {
                "borrowernumber": int(borrowernumber),
                "letter_code": letter,
                "branchcode": senders.get((sender or "").lower(), ""),
                "itemnumbers": sorted(int(n) for n in re.findall(r"\d+", content or "")),
            }
        )
    json.dump(
        {"run_at": run_at, "loans": loans, "notices": notices, "not_by_email": not_by_email},
        sys.stdout,
        indent=1,
    )
    print()


if __name__ == "__main__":
    main()
