#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Records what the Koha oracle does when a hold is confirmed for an Item lent meanwhile.

    python3 -I tools/holds-recorder/on_loan.py > scenarios/circulacao/reservas-exemplar-emprestado.koha.json

Reads the same variables as tools/circ-rules-recorder/record.py and never prints them.

The recorder adds one fictional patron, places a record hold for them on a record with an
Item on the shelf at MAIN and checks the Item in (`circ/returns.pl`), so Koha offers the
hold. Before the hold is confirmed, the sample patron borrows the Item, as another desk
would lend it. Then the recorder confirms the hold as the staff do (`cud-affect_reserve`)
and reads the hold back. Afterwards it returns the Item, cancels the hold, removes the
fictional patron and puts the rules back, checking that they are as they were. Use it only
on the disposable test instance, and only with its sample patron.
"""

import datetime
import json
import os
import sys
import urllib.parse

# `record` is the circulation rules recorder's module, not the one beside this file.
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "circ-rules-recorder"))
sys.path.append(os.path.dirname(os.path.abspath(__file__)))
from record import KOHA_VERSION, Oracle, present  # noqa: E402
from set_aside import BRANCH, CONTEXT, PATRON, PREFERENCES, TOUCHED, Recorder, describe  # noqa: E402

# The fictional patron the hold is for.
HOLDER = {"surname": "Ficticio", "firstname": "Reserva", "cardnumber": "HOLD-ON-LOAN",
          "category_id": "B", "library_id": BRANCH}
REFUSED = "hold-not-confirmed-item-on-loan"


class OnLoan(Recorder):
    def add_holder(self):
        added = json.loads(self.oracle.open("/api/v1/patrons", data=json.dumps(HOLDER).encode(),
                                            method="POST", headers=self.json_headers))
        return added["patron_id"]

    def remove_holder(self, holder):
        self.oracle.open(f"/api/v1/patrons/{holder}", method="DELETE", headers=self.json_headers)

    def holds_of(self, holder):
        return self.oracle.get("/api/v1/holds?" + urllib.parse.urlencode({"patron_id": holder, "_per_page": -1}))

    def place_for(self, holder, item):
        body = {"patron_id": holder, "biblio_id": item["biblio_id"], "pickup_library_id": BRANCH}
        placed = json.loads(self.oracle.open("/api/v1/holds", data=json.dumps(body).encode(),
                                             method="POST", headers=self.json_headers))
        return placed["hold_id"]

    def lend_confirmed(self, item):
        """Lends the Item to the sample patron, confirming what Koha asks about the hold."""
        query = urllib.parse.urlencode({"patron_id": PATRON, "item_id": item["item_id"]})
        answer = self.oracle.get(f"/api/v1/checkouts/availability?{query}")
        # The capital keys are the confirmations; the others describe the hold and its patron.
        confirms = sorted(key for key in answer.get("confirms") or {} if key.isupper())
        body = json.dumps({"item_id": item["item_id"], "patron_id": PATRON}).encode()
        path = "/api/v1/checkouts?" + urllib.parse.urlencode({"confirmation": answer["confirmation_token"]})
        self.oracle.open(path, data=body, method="POST", headers=self.json_headers)
        return confirms

    def confirm(self, item, holder, hold):
        """Confirms the hold as the check-in screen does, and says whether Koha refused."""
        page = self.oracle.open("/cgi-bin/koha/circ/returns.pl")
        token = page.split('name="csrf_token" value="', 1)[1].split('"', 1)[0]
        form = urllib.parse.urlencode({
            "op": "cud-affect_reserve", "csrf_token": token, "itemnumber": item["item_id"],
            "borrowernumber": holder, "reserve_id": hold, "diffBranch": BRANCH,
        }).encode()
        return REFUSED in self.oracle.open("/cgi-bin/koha/circ/returns.pl", data=form)


def steps(recorder, holder):
    (item,) = recorder.shelved(1)
    recorder.oracle.put_rules(CONTEXT, {"reservesallowed": "3", "holds_pickup_period": ""})
    hold = recorder.place_for(holder, item)
    found = recorder.check_in(item)
    confirms = recorder.lend_confirmed(item)
    at = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
    refused = recorder.confirm(item, holder, hold)
    after = next(held for held in recorder.holds_of(holder) if held["hold_id"] == hold)
    return {
        "item": describe(item),
        "rules": recorder.rules({item["item_type_id"]}),
        "found": found == hold,
        "lent_confirms": confirms,
        "at": at,
        "refused": refused,
        "status": after["status"],
        "priority": after["priority"],
        "item_set": after["item_id"] == item["item_id"],
        "waiting_date": after["waiting_date"],
        "on_loan": len(recorder.loans()) == 1,
    }


def main():
    oracle = Oracle()
    oracle.log_in()
    recorder = OnLoan(oracle)
    for name, value in PREFERENCES.items():
        if recorder.preference(name) != value:
            sys.exit(f"{name} is not {value!r} on the oracle")
    before_rules = oracle.get("/api/v1/circulation_rules?effective=false")
    library, category, item_type = CONTEXT
    before = next((present(raw) for raw in before_rules
                   if raw["context"] == {"library_id": library, "patron_category_id": category, "item_type_id": item_type}), {})
    if recorder.holds() or recorder.loans():
        sys.exit("the sample patron already has holds or loans: clear them first")
    holder = recorder.add_holder()
    try:
        record = steps(recorder, holder)
    finally:
        for loan in recorder.loans():
            # The check-in offers the hold again; nobody confirms it.
            recorder.check_in(oracle.get(f"/api/v1/items/{loan['item_id']}"))
        for hold in recorder.holds_of(holder):
            recorder.cancel(hold["hold_id"])
        oracle.put_rules(CONTEXT, {name: before.get(name) for name in TOUCHED})
        recorder.remove_holder(holder)
        if recorder.loans():
            sys.exit("the sample patron still has loans: return them by hand")
        if oracle.get("/api/v1/circulation_rules?effective=false") != before_rules:
            sys.exit("the oracle's rules did not come back as they were: check them by hand")
    json.dump({
        "koha_version": KOHA_VERSION,
        "spec": ["docs/specs/circulation/holds.md"],
        "recorder": "tools/holds-recorder/on_loan.py",
        "patron": {"category": "B", "library": BRANCH},
        "pickup": BRANCH,
        "preferences": PREFERENCES,
        **record,
    }, sys.stdout, indent=1, ensure_ascii=False)
    print()


if __name__ == "__main__":
    main()
