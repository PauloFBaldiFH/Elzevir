# Handoff: study of the Koha modules left out of the roadmap

**Goal:** stage 1 of Paulo's request (2026-12-24): one documentation-only pull request with
`docs/architecture/koha-modules-study.md`, the proposed cards in doc 03, the draft ADRs (marked
proposed) and a suggested destination for each affected preference. No product code before he
answers "Aprovo"; the merge of this pull request is not the approval.

**Done:** `reference/koha` read for interlibrary loan, course reserves, recalls, bookings and the
offline tools. The oracle answers, runs the version of `koha-lock.json`, and was only looked at.

**Next:** read cash registers, EDIFACT, ERM and the five evaluation fronts; write the study, one
section per commit; then cards, ADRs, checks, delete this file, open the pull request ready.

**Decisions:** do not touch `tools/sysprefs-triage.json`; complete `W6-01` to `W6-03` and `H-01` to
`H-03` instead of new cards; the ERM is the subscribed side only.

**Dead ends:** none yet.

**How to check:** `cargo xtask ci`.
