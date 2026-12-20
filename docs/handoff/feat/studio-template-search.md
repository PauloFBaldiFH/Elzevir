# Find a Studio template

- Goal. Find an allowed template by words in its displayed title and reach it from the keyboard.
- Done. Inspected the rendered list, existing script, staff entry and #1351.
- Done. 13f87b40f specifies the feature. Chromium found zero template search boxes before implementation.
- Next. Implement, then verify the keyboard and block-only paths.
- Decisions. Use only the current page. Keep server authorization and avoid new reads.
- Dead ends. None.
- How to check. Run the Studio browser journey, then test Portuguese with a block-only account.
