# Find comparisons by field

- Goal. Restrict the palette to comparisons on an explicit source field without editing the draft until applied.
- Done. Read the catalog and keyboard path. Based on #1318 at 02e0a7d60 for shared script versioning.
- Next. Exercise field choice, keyboard focus after history, drag and reset. Implement and validate.
- Decisions. Use the current dictionary and eligible operators. Keep the chooser outside revisions.
- Dead ends. None.
- How to check. Run e2e/report-studio.mjs with a disposable English institution and inspect Portuguese labels.
