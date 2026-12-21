# Handoff: Coverflow as the default home carousel

- **Goal:** a library that never saved the carousel gets Coverflow turning by itself (Paulo, 2026-12-21); a saved choice stays. Done when merged as migration 239.
- **Done:** default, migration (one UPDATE), tests, specification and browser check, on top of `claude/project-thread-vaqyzh` (migrations 234 and 235, not on `main` yet).
- **Next:** when the lane coordination says `claude/project-thread-tgh4nj` (238) is pushed, merge it, keep this migration last in `MIGRATIONS` and first in both `rewind_*.sql` headers, run every check, delete this file, and open the pull request ready, naming in its first line the pull requests it contains.
- **Decisions:** the audit log says whether a library chose (`appearance.carousel`), so the old default saved on purpose is kept.
- **Dead ends:** none.
- **How to check:** `cargo nextest run -p elzevir-store -E 'test(/appearance|digest|rewind|migrat/)'`; `node e2e/home-carousel.mjs target/debug/elzevir chromium`.
