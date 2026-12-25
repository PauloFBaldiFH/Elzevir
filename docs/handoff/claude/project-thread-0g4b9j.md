# Handoff: W6-02, offline circulation by file, pull request 1 of 3

- **Goal:** read both files (`.koc` 1.0 and the spreadsheet), give each line its
  identity, and record what Koha does. Done when the specification, the reader with
  its property tests, and the recording are on `main`.
- **Done:** recorder and recording; the specification; domain and application code.
- **Next:** checks, then the pull request. Then pull request 2 (one migration: tables,
  permission, receiving, applying, contradictions) and 3 (module, screens, History,
  options, refusal to switch off, Koha switch report, browser script).
- **Decisions:** no migration here; the module enters `modules.json` only when it can
  apply (pull request 3), so nothing half-made is offered. A payment equal to another
  in the same file waits for a person, so that a file joined to itself pays once.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-domain offline`, `cargo test -p elzevir-app
  offline_file`, `cargo xtask ci`.
