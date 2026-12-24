# Handoff: Q-01 part 3 (closing and reversal of a discharge)

- **Goal:** items 12 to 19 of docs/specs/circulation/discharge.md, with permission `reverse_discharges`, no migration.
- **Decisions:** `patron_restrictions.kind` allows only four values, so the closing's restriction is stored as `MANUAL` and is known by `patron_discharges.restriction_id`; the reader gives it a cause of its own (`RestrictionCause::Discharge`). The staff's "Lift" refuses it and leads to the reversal. A reversed statement is not printed.
- **Next:** domain/app, store, web, texts, tests, docs (deviation, status, 43m), checks, PR.
