#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Records Koha's subscription preview (docs/specs/serials/subscriptions.md, items 8 to 11).

Signs in to the oracle's staff interface and asks `serials/showpredictionpattern.pl`, the
page behind the subscription form's "Test prediction pattern", for the preview of each
frequency of the copy (read with `subscription-frequency.pl`), from three first issues,
with a length in issues, weeks and months and with a typed end date, numbered by Koha's
factory "Number" pattern. Both pages only read; nothing is written to Koha. An irregular
frequency is previewed with a length in issues only, the one its form offers.

Credentials come from the environment (ELZEVIR_ORACLE_URL, ELZEVIR_ORACLE_USER,
ELZEVIR_ORACLE_PASSWORD, ELZEVIR_ORACLE_BASIC_USER, ELZEVIR_ORACLE_BASIC_PASSWORD) and
are never printed. Run: `python3 serials_preview.py > koha-preview-oracle.tsv`.
"""

import html
import os
import re
import sys

import requests

FIRST_ISSUES = ["2027-01-15", "2028-02-29", "2027-01-31"]
# subtype, length, typed end date ("" for none)
LENGTHS = [("issues", "7", ""), ("weeks", "6", ""), ("months", "4", ""), ("issues", "30", "2027-06-30")]
NUMBER = {
    "numberingmethod": "No. {X}",
    "add1": "1",
    "every1": "1",
    "whenmorethan1": "99999",
    "setto1": "1",
    "lastvalue1": "1",
    "innerloop1": "0",
}


def session():
    base = os.environ["ELZEVIR_ORACLE_URL"].rstrip("/")
    http = requests.Session()
    http.auth = (os.environ["ELZEVIR_ORACLE_BASIC_USER"], os.environ["ELZEVIR_ORACLE_BASIC_PASSWORD"])
    page = http.get(f"{base}/cgi-bin/koha/mainpage.pl", timeout=60).text
    token = re.search(r'name="csrf_token" value="([^"]*)"', page)
    if token is None:
        sys.exit("no sign-in form")
    signed = http.post(
        f"{base}/cgi-bin/koha/mainpage.pl",
        data={
            "csrf_token": token.group(1),
            "login_op": "cud-login",
            "login_userid": os.environ["ELZEVIR_ORACLE_USER"],
            "login_password": os.environ["ELZEVIR_ORACLE_PASSWORD"],
        },
        timeout=60,
    ).text
    if "logout" not in signed:
        sys.exit("sign-in refused")
    return http, base


def frequencies(http, base):
    found = []
    for frequency_id in range(1, 100):
        answer = http.get(
            f"{base}/cgi-bin/koha/serials/subscription-frequency.pl",
            params={"frequency_id": frequency_id, "ajax": "true"},
            timeout=60,
        ).json()
        if answer is None:
            break
        found.append(answer)
    return found


ROW = re.compile(r"<tr>\s*<td>(.*?)</td>\s*<td>(.*?)</td>(.*?)</tr>", re.S)


def iso(shown):
    text = re.sub(r"<[^>]*>", "", shown).strip()
    match = re.fullmatch(r"(\d\d)/(\d\d)/(\d{4})", text)
    return f"{match.group(3)}-{match.group(2)}-{match.group(1)}" if match else "-"


def preview(http, base, frequency, first, subtype, length, end):
    params = dict(NUMBER, frequency=frequency["id"], firstacquidate=first, subtype=subtype, sublength=length)
    if end:
        params["to"] = end
    page = http.get(f"{base}/cgi-bin/koha/serials/showpredictionpattern.pl", params=params, timeout=60).text
    table = page.split('id="predictionst"', 1)[-1].split("</table>", 1)[0]
    body = table.split("<tbody>", 1)[-1]
    issues = []
    for number, shown, rest in ROW.findall(body):
        box = re.search(r'name="irregularity" value="(\d+)"', rest)
        tick = box.group(1) if box else "-"
        issues.append(f"{iso(shown)}|{html.unescape(number.strip())}|{tick}")
    return issues


def main():
    http, base = session()
    for frequency in frequencies(http, base):
        unit = frequency["unit"] or "-"
        for first in FIRST_ISSUES:
            for subtype, length, end in LENGTHS:
                if unit == "-" and subtype != "issues":
                    # Koha's form offers only a number of issues for an irregular frequency.
                    continue
                issues = preview(http, base, frequency, first, subtype, length, end)
                fields = ["preview", unit, str(frequency["issuesperunit"]), str(frequency["unitsperissue"]),
                          first, subtype, length, end or "-"]
                print("\t".join(fields + issues))


if __name__ == "__main__":
    main()
