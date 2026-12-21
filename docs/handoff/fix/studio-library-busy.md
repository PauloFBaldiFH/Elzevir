# Report overlapping library actions

- Goal. Make it clear when a favorite or category change is pending and another submission is ignored.
- Done. Portuguese Chromium on 271ed03cb left status empty and actions enabled during a delayed favorite POST. Enter in a category produced no feedback.
- Next. Exercise overlap, failure, recovery and continued editing.
- Decisions. Keep one write in flight, no queue or automatic retries. Preserve focus and editable controls. #1438 changes recent runs. #1439 changes the staff header.
- Dead ends. None.
- How to check. Delayed local responses in the Studio browser journey.
- Coverage after 92c5e8e66. Count category POSTs during a delayed request. Check status and available actions after refresh, a simulated 503 and explicit retry.
- Implementation after c13ce7221. Keep the live region separate from list refresh. Mark buttons unavailable without dropping focus and retain the unsent notice. Version 36.
