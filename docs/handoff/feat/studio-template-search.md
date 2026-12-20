# Find a Studio template

- Goal. Find an allowed template by words in its displayed title and reach it from the keyboard.
- Done. Inspected the rendered list, existing script, staff entry and #1351.
- Done. 13f87b40f specifies the feature. Chromium found zero template search boxes before implementation.
- Done. add8d62be covers search and no-script behavior. Filter the server-rendered choices locally and retain the branch selector.
- Next. Check Portuguese and English in Chromium and verify the workspace after #1351.
- Decisions. Use only the current page. Keep server authorization and avoid new reads.
- Dead ends. None.
- How to check. Run the Studio browser journey, then test Portuguese with a block-only account.
