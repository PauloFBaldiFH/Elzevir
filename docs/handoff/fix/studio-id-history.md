# Keep history when typing returns to the original IDs

- Goal. Preserve both stacks for an unchanged ID editing session.
- Done. Reproduced in Portuguese Chromium on 2e2b711a3. After undo, typing and deleting a digit permanently disabled redo.
- Next. Add coverage for undo, redo and editing after returning to the original value.
- Decisions. Exact text, one focus session. Keep the history cap. #1381 changes the private library independently.
- Dead ends. None.
- How to check. Browser journey plus a full stack of 40 edits on a disposable institution.
- Regression after 86acc954f. Check exact restoration, retained focus, Tab, redo and continued typing before blur.
- English regression d903a7d11 confirmed a spurious undo step. Keep shallow snapshots of both bounded stacks during typing and release on revert or blur. Test with script version 31.
- Browser and gates passed for 7eac8971e, including 40 undo steps in Portuguese. Incorporated #1381, which refreshes the favorites list independently. Repeat the journey on the combined code.
