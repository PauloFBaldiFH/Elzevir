# Circulation feedback (item 4)

## Goal
Show gaps in overdue rules by branch, warn at the desk when an owed suspension has no end date available and clarify the three debt limit questions. Keep return, notices, prices and debt decisions intact.

## Done
Started at main 08a3c806e2. Reproduced the gaps and the missing warning in Chromium on fictional data and checked all three strict debt comparisons. PR 2206 touches separate messages and section 46 of notices.

## Next
Write the specifications and reproduce in regression tests, implement, check both languages and rerun the probes and repository checks. Wait for approval before opening a ready PR.

## Decisions and dead ends
An overdue item alone does not prove a suspension is owed. Keep an eligible overdue day and compare a calendar with and without a future opening. No database or parity rule changes.

## How to check
Use Administration to save a general rule for one category and a branch rule only for another. Return a late daily loan with a day of suspension due and no future opening. Check the three questions about limits in Administration.
