# Lane 30 (W3-10, W3-17, W3-19)

- **Goal:** `W3-10` PR 1: paste from a spreadsheet into the item grid, with the reason of each refused cell.
- **Done:** see `git log origin/main..`.
- **Next:** run the checks, wait for #1620 (the grid has one open pull request at a time), merge `main`, delete this file, open the pull request ready.
- **Decisions:** in `docs/specs/catalog/items.md`, items 36 to 43.
- **Dead ends:** none yet.
- **How to check:** `node e2e/item-grid-batch.mjs target/debug/elzevir chromium`.
