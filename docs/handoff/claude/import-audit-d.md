# Import audit part D · revised roadmap proposal

## Goal

Add part D of the universal import audit: a proposed change to the
"Universal import v4" track in doc 03, with steps, entry and exit criteria,
dependencies, likely PRs and risks, and the holdout request to Paulo.
Docs only. Doc 03 itself is not edited here; Paulo records the approved
roadmap there.

## Done

Branch from `main`. Parts A, B and C are in PRs #1018, #1019 and #1020.

## Next

1. Write `docs/evidence/import-v4/audit/part-d-roadmap.md`.
2. Run `cargo xtask ci`, open the draft PR, delete this file last.
3. Stop. No architectural change (new crate, new detector contract, new
   write path) until Paulo approves the roadmap in doc 03.

## Decisions

Each audit part has its own branch (Paulo, 2026-12-16). The proposal puts
the security fixes from part B (B-01, B-03, B-04) before any new step,
because they fix existing behavior and need no roadmap approval beyond
Paulo's yes to each PR.

## Dead ends

None.

## How to check

```sh
cargo xtask ci
```

## Approved plan and context (2026-12-16)

This section exists only here. A later agent cannot read the chat, so it is
copied in English. Carry it into the handoff file of every later branch of
this task until the audit and roadmap are on `main`.

- Codex stopped in the middle of phase 4h. Paulo merged #1009 at 15:58 UTC
  before it was finished, so its handoff file reached `main` and its "Next"
  items were never done.
- Paulo sent the Codex continuation prompt (about 2,900 lines). Claude wrote a
  shorter revised version ("v5") that defers to the rules already in the
  repository, and Paulo answered **"Seguir pela v5"** (follow v5). The plan
  below is that version, condensed.

#### Approved plan (v5)

Authority order: `CLAUDE.md` > docs 04 and 05 > doc 03 ("Universal import v4"
track) > `samples-import-tool/PROMPT-MESTRE-IMPORTACAO-UNIVERSAL-ELZEVIR-v4.md`
(sections 6, 6.7, 13, 14) > specs `universal-import-v4.md`,
`structural-inventory.md`, `cross-source-relationships.md` >
`docs/evidence/import-v4/README.md`. If this plan contradicts them, the
repository wins; point out the contradiction.

1. **Close phase 4h** (this branch, one draft PR).
2. **Audit in four parts**, each a docs-only draft PR in
   `docs/evidence/import-v4/audit/` (English), each starting with its own
   handoff file and ending with a short pt-BR summary to Paulo:
   - **A, map and traceability:** data flow of every entry route (CLI, Staff,
     Koha/Biblivre/FOLIO profiles, 4a–4h inspection) to the native model, index,
     audit and export. Matrix: master-prompt requirement → code (file and
     symbol) → test → PR → state. A row is "verified" only with the command run
     and its result.
   - **B, findings P0–P3** with a reproducible scenario, impact and proposed
     fix. At least: duplicated rules across modules; CLI vs Staff and preview vs
     write divergence; routes that skip a validation; what happens to
     `preserve` columns when the batch expires; cataloguer-only access to
     patron data in a mixed backup.
   - **C, focused research:** at most one page per technique family, primary
     link, and the Elzevir decision it changes. Record license and whether it
     runs offline in Rust. Concepts, not dependencies: Metanome UCC/FD/IND
     discovery (HyUCC, HyFD, BINDER, SINDY); schema matching (Cupid, COMA,
     Similarity Flooding); Fellegi-Sunter as in Splink; OpenRefine
     reconciliation; CSV on the Web and Frictionless; PROV-O. Sherlock, Sato,
     Doduo: only their semantic type lists and features. Cite only what was
     opened.
   - **D, revised roadmap** as a proposed change to the v4 track in doc 03:
     steps, entry and exit criteria, dependencies, likely PRs, risks. No
     completion percentages without a denominator. Ask Paulo there for the
     holdout (format and size).
3. **Stop** until Paulo approves the revised roadmap by recording it in doc 03.
   No architectural change before that (new crate, new detector contract, new
   write path).
4. Then follow the roadmap in vertical increments.

Questions the audit must answer:

1. **Detector contract.** `import/identifiers.rs` decides by length and returns
   one hypothesis per value; `evidence/identifiers.rs` grows a counter set and
   a `match` arm per scheme. Propose multiple hypotheses per value,
   counter-evidence and a detector version; migrate ISBN/ISSN/DOI with
   regression tests before adding detectors.
2. **ISMN accepted as ISBN.** `elzevir_domain::catalog::isbn13` accepts any 979
   prefix, including 979-0 (ISMN). Confirm with a test; decide whether the fix
   belongs to the domain (affects cataloguing) or only to inference.
3. **Check digit coincidence.** About 1 in 11 random numbers passes ISBN-10 and
   ISSN mod 11. Measure column false positives on synthetic numeric columns
   (phones, enrolment numbers, 8 and 10 digit accession numbers).
4. **Preservation that expires.** `preserve` (4g) keeps data only in the
   batch's private original, which has a lifecycle. Propose a permanent home or
   an explicit warning before confirmation.
5. **Scale of 4c–4f relations.** Candidate budget for composite keys and
   two-step paths with 100 tables and 1 million rows. Measure.
6. **Joint inference without circular reinforcement.**

Recommended roadmap order (for part D to confirm or refute): detector contract
without new detectors → narrow vertical slice to the catalog write (one
profile-less tabular source, Work/Instance with title and identifiers, reviewed
plan → versioned declarative recipe → native preview → writer confirmation →
reconciliation and re-import without duplicates, reusing the existing executor
and matching) → permanent home for unprojected data → widen (Items and 1:N,
then N:N and authorities by role, then patrons behind the permission boundary)
→ more detectors → holdout evaluation as the Phase 4 exit criterion.

Central gap: phases 4a–4h are read-only. The master prompt's Phase 4 exit
(section 13) requires that a never-seen source can be imported after approval;
the chain inferred plan → executable recipe → preview → confirmation does not
exist yet for sources without a profile.

Holdout: Paulo supplies a data family no agent has seen (or someone else
generates a sealed synthetic schema), with the key and relation oracle kept out
of the repository. Freeze the engine commit and thresholds before receiving it.

PRs: always draft. The repository auto-merges, so marking ready is merging;
the agent never marks ready; it tells Paulo in Portuguese that the PR is ready for him to mark, with the
link. Stop and ask on scope change, new crate, new public contract, database
migration, workflow or ruleset change, oracle use, or real data. Generic
inference does not need the oracle.

Other facts checked on 2026-12-16: PR CI (`ci.yml`) runs only on Linux x86_64;
Linux ARM64 and Windows run after merge (`main.yml`). Import code is about 27k
production lines and 12k test lines in paths containing "import".
