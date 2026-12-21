# Keep category selection on library refresh

- Goal. Continue typing at the same position when a preference refreshes the library.
- Done. Delayed a favorite request in disposable Portuguese Chromium. Focus and text survived but a backward selection at 2–6 collapsed to 14.
- Next. Exercise typing during category save in English and fix selection restoration.
- Decisions. Restore only for unchanged text on the same field. Keep the existing fallback for removed rows.
- Dead ends. None.
- How to check. Run the Report Studio journey plus the delayed favorite scenario.
- Browser coverage after e9af54a0c. Delay the category save, select backward in the next draft, then type over it. Share request timing with the favorite test.
