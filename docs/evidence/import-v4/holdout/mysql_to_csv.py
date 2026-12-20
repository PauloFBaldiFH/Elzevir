# SPDX-License-Identifier: GPL-3.0-or-later
"""Turn the INSERT statements of a mysqldump file into one CSV per table.

The header comes from each statement's column list; when statements for one
table name different columns, the header is their union in first-seen order.
An INSERT without a column list, the form mysqldump writes by default, takes
the column names of the table's CREATE TABLE in the same file; without one the
statement is skipped and the script prints how many it skipped per table. NULL becomes a blank cell. A value that is neither
a quoted string nor a plain number (for example NOW()) also becomes blank, and
the script prints how many such cells it blanked. Only column names are read
from CREATE TABLE: types, keys and indexes are ignored, so no declared key can
reach key discovery. A dump with no INSERT stops with an error instead of
writing nothing.

Usage: python3 -I mysql_to_csv.py OUT_DIR DUMP.sql [DUMP.sql ...]
"""
import csv
import re
import sys
from pathlib import Path

HEAD = re.compile(
    r"INSERT\s+(?:IGNORE\s+)?INTO\s+`?(\w+)`?\s*(?:\(([^)]*)\)\s*)?VALUES\s*", re.I
)
CREATE = re.compile(
    r"CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?`?(\w+)`?\s*\((.*?)\n\)", re.I | re.S
)
DEFINITION = re.compile(r"^\s*`(\w+)`", re.M)
NUMBER = re.compile(r"-?\d+(\.\d+)?")
ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0"}
SPACE = " \n\r\t"


class Dump:
    """A cursor over one dump's text."""

    def __init__(self, text):
        self.text = text
        self.at = 0
        self.blanked = 0

    def skip(self, chars=SPACE):
        while self.text[self.at] in chars:
            self.at += 1

    def quoted(self):
        text, out = self.text, []
        self.at += 1
        while True:
            char = text[self.at]
            if char == "\\":
                following = text[self.at + 1]
                out.append(ESCAPES.get(following, following))
                self.at += 2
            elif char == "'" and text[self.at + 1] == "'":
                out.append("'")
                self.at += 2
            elif char == "'":
                self.at += 1
                return "".join(out)
            else:
                out.append(char)
                self.at += 1

    def bare(self):
        text, end, depth = self.text, self.at, 0
        while depth or text[end] not in ",)":
            depth += (text[end] == "(") - (text[end] == ")")
            end += 1
        token = text[self.at:end].strip()
        self.at = end
        if token.upper() == "NULL":
            return ""
        if NUMBER.fullmatch(token):
            return token
        self.blanked += 1
        return ""

    def row(self):
        values = []
        self.at += 1
        while True:
            self.skip()
            values.append(self.quoted() if self.text[self.at] == "'" else self.bare())
            self.skip()
            closing = self.text[self.at] == ")"
            self.at += 1
            if closing:
                return values

    def rows(self, start):
        self.at = start
        while True:
            self.skip(SPACE + ",")
            if self.text[self.at] != "(":
                return
            yield self.row()


def main(out, paths):
    tables, blanked, skipped = {}, 0, {}
    for path in paths:
        dump = Dump(Path(path).read_text(encoding="utf-8"))
        declared = {
            m.group(1): DEFINITION.findall(m.group(2)) for m in CREATE.finditer(dump.text)
        }
        for match in HEAD.finditer(dump.text):
            if match.group(2) is not None:
                columns = [c.strip().strip("`") for c in match.group(2).split(",")]
            elif declared.get(match.group(1)):
                columns = declared[match.group(1)]
            else:
                skipped[match.group(1)] = skipped.get(match.group(1), 0) + 1
                continue
            header, records = tables.setdefault(match.group(1), ([], []))
            header.extend(c for c in columns if c not in header)
            records.extend(dict(zip(columns, r)) for r in dump.rows(match.end()))
        blanked += dump.blanked
    if not tables:
        sys.exit("no INSERT statements found; nothing was converted")
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    for name, (header, records) in sorted(tables.items()):
        with open(out / f"{name}.csv", "w", newline="", encoding="utf-8") as file:
            writer = csv.writer(file)
            writer.writerow(header)
            writer.writerows([r.get(c, "") for c in header] for r in records)
        print(name, len(records))
    print("expressions blanked", blanked)
    for name, count in sorted(skipped.items()):
        print("skipped", name, count, "INSERT without column list or CREATE TABLE")


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2:])
