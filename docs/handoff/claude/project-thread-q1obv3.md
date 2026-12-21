# Handoff: home carousel defaults, one cover shape, cover sources

- **Goal:** (Paulo, 2026-12-21) Coverflow that turns by itself as the default for a library that never chose; every carousel cover in one 2:3 shape; covers from every source, not only Open Library.
- **Done:** see the commits of this branch: `look_up` and `search` pass over a source that fails (`StoppedSources`), partial misses are retried after a day, `CoverLibrary::tally` and its line on the appearance page, Amazon's large picture, `frameCover` in `elzevir-opac.js`, migration 235 (provisional number), specs `covers.md` and `cover-carousel.md`.
- **Next:** run the checks; confirm the migration number with the thread that coordinates the lanes; delete this file; open the pull request ready.
- **Decisions:** a picture that would lose more than a fifth is framed over its blurred copy, never stretched. No new source: BrasilAPI and the Internet Archive had no cover for the 21 of 50 sampled ISBNs that the three sources miss. Google Books with a key and Amazon's Creators API need an account.
- **How to check:** `cargo nextest run -p elzevir-app -p elzevir-store -p elzevir -E 'test(cover) | test(carousel) | test(appearance)'`; `cd e2e && node home-carousel.mjs ../target/debug/elzevir chromium`.
