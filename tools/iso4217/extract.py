#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Extract the ISO 4217 currency codes into data/iso/iso4217.json.

Input: "List one" (current currencies and funds) published by the ISO 4217
maintenance agency at
https://www.six-group.com/dam/download/financial-information/data-center/iso-currrency/lists/list-one.xml

Usage: python3 -I tools/iso4217/extract.py list-one.xml > data/iso/iso4217.json

The output keeps each code once, with its English name, number and minor
unit. Funds (IsFund="true") and codes without a minor unit (precious metals,
bond units, testing, "no currency") are left out, since a library never
prices a book in them (docs/specs/acquisitions/budgets.md, item 1).
`cargo xtask codegen` turns the JSON into Rust.
"""

import json
import sys
import xml.etree.ElementTree as ET

SOURCE = (
    "https://www.six-group.com/dam/download/financial-information/"
    "data-center/iso-currrency/lists/list-one.xml"
)


def main(path):
    root = ET.parse(path).getroot()
    currencies = {}
    for entry in root.iter("CcyNtry"):
        code = entry.findtext("Ccy")
        name = entry.find("CcyNm")
        units = entry.findtext("CcyMnrUnts")
        if not code or name is None or name.get("IsFund") == "true":
            continue
        if units is None or not units.isdigit():
            continue
        found = {
            "code": code,
            "name": name.text.strip(),
            "number": entry.findtext("CcyNbr"),
            "minor_units": int(units),
        }
        if currencies.setdefault(code, found) != found:
            sys.exit(f"{code} appears with different names, numbers or minor units")
    out = {
        "source": SOURCE,
        "published": root.get("Pblshd"),
        "currencies": [currencies[code] for code in sorted(currencies)],
    }
    json.dump(out, sys.stdout, ensure_ascii=False, indent=2)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main(sys.argv[1])
