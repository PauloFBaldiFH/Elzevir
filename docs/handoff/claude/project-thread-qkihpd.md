# Handoff: W2-04, PR 1 (sections of the patron record, keys)

- **Goal:** strip of sections (Holds, Account, Notices, History, Registration) in the record's third zone, with addresses and keys. Lane 17, card W2-04.
- **Done:** template, `PatronSection`, `circulation::sections`, script, registry keys, interaction spec 24.2 items 8 and 9, tests.
- **Next:** full checks; delete this file; open the PR ready. Then PR 2 (Loans section: marking, `Ctrl+Up/Down`, `Ctrl+Space`, `F4`, batch renewal), PR 3 (sent notices, cord state), PR 4 (whole script of Pass 3 document 32 and the key count).
- **Decisions:** the fields of Holds and Account name a form written after the wall (`form=`), since forms do not nest. Loans is not a section yet: its cards are already beside the record, and it enters with something to do.
- **How to check:** `cargo nextest run -p elzevir --test patron_enrolment_page`; `node e2e/patron-record-zones.mjs target/debug/elzevir chromium`.
