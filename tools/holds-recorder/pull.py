#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Records the list of holds to pull of the Koha oracle (task 7.3b).

    python3 -I tools/holds-recorder/pull.py FIRST LAST > koha-pull.json

FIRST and LAST are days (YYYY-MM-DD) given to `circ/pendingreserves.pl` as `from` and
`to`. Reads the same variables as tools/circ-rules-recorder/record.py and never prints
them. It only reads: the state is set up on a copy beforehand
(docs/specs/circulation/holds-to-pull.md, section 4).

For each row of Koha's own page the output keeps only numbers and keys: the
`biblionumber`, the numbers to pull, available and of patrons, the `borrowernumber` and
`reserve_id` of the first hold, its day and the name of its pickup branch. No patron name,
card number or barcode.
"""

import html.parser
import json
import os
import re
import sys
import urllib.parse

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "circ-rules-recorder"))
from record import KOHA_VERSION, Oracle  # noqa: E402

DAY = re.compile(r"^\d{4}-\d{2}-\d{2}$")


class Table(html.parser.HTMLParser):
    """The cells of `#holdst`'s body: text, links, `data-order` and hidden inputs."""

    def __init__(self):
        super().__init__()
        self.depth = 0
        self.in_body = False
        self.rows = []
        self.cell = None

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "table" and attrs.get("id") == "holdst":
            self.depth = 1
        elif tag == "table" and self.depth:
            self.depth += 1
        elif self.depth == 1 and tag == "tbody":
            self.in_body = True
        elif self.in_body and self.depth == 1 and tag == "tr":
            self.rows.append([])
        elif self.in_body and self.depth == 1 and tag == "td":
            self.cell = {"text": "", "links": [], "order": attrs.get("data-order"), "inputs": {}}
            self.rows[-1].append(self.cell)
        elif self.cell is not None and tag == "a" and attrs.get("href"):
            self.cell["links"].append(attrs["href"])
        elif self.cell is not None and tag == "input" and attrs.get("type") == "hidden":
            self.cell["inputs"][attrs.get("name")] = attrs.get("value")

    def handle_endtag(self, tag):
        if tag == "table" and self.depth:
            self.depth -= 1
        elif tag == "tbody" and self.depth == 1:
            self.in_body = False
        elif tag == "td" and self.depth == 1:
            self.cell = None

    def handle_data(self, data):
        if self.cell is not None:
            self.cell["text"] += data


def key(links, name):
    for link in links:
        query = urllib.parse.parse_qs(urllib.parse.urlparse(link).query)
        if name in query:
            return int(query[name][0])
    raise ValueError(f"no {name} in {links}")


def number(cell):
    return int(" ".join(cell["text"].split()))


def rows(page):
    table = Table()
    table.feed(page)
    found = []
    for cells in table.rows:
        # Pull, available, patrons, first patron, title, ... earliest date (13), notes,
        # pickup (15), action (16): the columns of `circ/pendingreserves.tt`.
        if len(cells) != 17:
            raise ValueError(f"a row has {len(cells)} cells, not 17: the page changed")
        found.append({
            "biblionumber": key(cells[4]["links"], "biblionumber"),
            "pull": number(cells[0]),
            "available": number(cells[1]),
            "patrons": number(cells[2]),
            "borrowernumber": key(cells[3]["links"], "borrowernumber"),
            "reserve_id": int(cells[16]["inputs"]["reserve_id"]),
            "placed_on": (cells[13]["order"] or "")[:10],
            "pickup": " ".join(cells[15]["text"].split()),
        })
    return sorted(found, key=lambda row: row["biblionumber"])


def main():
    if len(sys.argv) != 3 or not all(DAY.match(day) for day in sys.argv[1:]):
        sys.exit("usage: pull.py FIRST LAST (days as YYYY-MM-DD)")
    first, last = sys.argv[1:]
    oracle = Oracle()
    oracle.log_in()
    page = oracle.open("/cgi-bin/koha/circ/pendingreserves.pl?" + urllib.parse.urlencode({"from": first, "to": last}))
    json.dump({"koha": KOHA_VERSION, "first": first, "last": last, "rows": rows(page)}, sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main()
