# Copy cataloging, PR 1.1: client fixes

- **Goal:** the Z39.50 and SRU clients bring the whole page when a server sends it in parts, read indefinite BER lengths, and keep the name lookup inside the deadline.
- **Done:** code, tests and specifications are in this branch.
- **Next:** run the checks of `CLAUDE.md`, delete this file, open the pull request ready.
- **Decisions:** `SourceOutcome::Found` gained `missing`; what already came is kept when the rest fails.
- **How to check:** `cargo test -p elzevir-sources`.
