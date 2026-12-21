# Preserve pending library filters

- Goal. Keep unsent filters across a favorite or category refresh.
- Done. Delayed the favorite POST in Portuguese Chromium. The pending query disappeared, favorites reset and page size changed from 50 to 20.
- Next. Add regression coverage and preserve focus, selection and valid filter choices.
- Decisions. Use the server response for rows, paging and available categories. Apply filter edits only on explicit search. Sharing (#1409) is independent.
- Dead ends. The library appears on the new report page, not the saved editor.
- How to check. Run the Studio browser journey and the delayed response check.
- Coverage after 42c473441. Check category refresh, delayed favorite response, pending controls, text selection and later search.
- Implementation after fa7d35f98. Carry controls into the server form, retain only offered options, and restore active filter focus and search selection. Script version 34.
