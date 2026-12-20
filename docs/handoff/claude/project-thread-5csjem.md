# Handoff: T-E8, final slice (version mentions)

- **Goal:** close card `T-E8`: every mention of the pinned Koha version says 26.05.06, and each 26.05.06 change in a parity area has a written destination.
- **Done:** PRs 1278, 1285, 1289 and 1293 are on `main` (pin, re-recorded scenarios, ported rule of bug 43803, SIP2 recording).
- **Next:** this pull request only. Delete this file in its last commit.
- **Decisions:** dated statements ("Based on Koha 26.05.05", "Recorded on ... with Koha 26.05.05") stay, since they record what was read or recorded then.
- **Dead ends:** none.
- **How to check:** `cargo xtask ci`.
