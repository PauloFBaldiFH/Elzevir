# Preserve focus after removing a measure

- Goal. Keep keyboard users in the editor after removing the last listed measure.
- Done. Reproduced on dbb5b17be in Portuguese Chromium. Focus fell to BODY when the replacement selector was disabled.
- Next. Check disabled and enabled targets, then fix focus restoration.
- Decisions. Keep the current query and focus its input only when the selector cannot take focus.
- Dead ends. None.
- How to check. Run the Studio browser journey. PR #1368 changes separate grouping assertions.
- Tests after 12e00c4ea. Cover a match already in use, Escape, undo, and an enabled replacement.
- Implementation after 1ea9e3d04. Reuse the existing search fallback for the disabled column selector. Bump the editor script URL. Run both browser checks and repository gates.
- Verification on 55f810b6f passed both browser journeys, repository gates and 4,925 nextest cases (9 skipped). Incorporated #1368 at 51eb0f433 with independent assertions intact. Repeat verification.
