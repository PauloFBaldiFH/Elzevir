# Handoff: W4-08, part 1 (preferences row, first screen, density)

- **Goal:** `docs/specs/interface/account-preferences.md`, items 1 to 15. Done when the checks pass and the pull request is open, ready.
- **Next:** app port, store and migration, web page, tests, `e2e/staff-entries.mjs`, migration number from the queue file.
- **Decisions:** preferences live in the session (loaded at sign-in, updated on saving in every session of the account), because every page reads them. The first screen is checked by its own access test at sign-in.
- **After this part:** part 2 (columns and order of lists), part 3 (sound and language, with the Koha starting values, one choice for each pull request).
