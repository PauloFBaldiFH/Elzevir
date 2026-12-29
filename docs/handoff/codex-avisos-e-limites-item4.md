# Circulation feedback (item 4)

## Goal
Show gaps in overdue rules by branch, warn at the desk when an owed suspension has no end date available and clarify the three debt limit questions. Keep return, notices, prices and debt decisions intact.

## Done
4e3640f0f7 started at main 08a3c806e2. Reproduced the gaps and the missing warning in Chromium on fictional data and checked all three strict debt comparisons. PR 2206 touches separate messages and section 46 of notices. Its change to decimal imports in the policy spec is separate from the three questions.

51cce2289d wrote the specifications and three regression tests, all failing as expected on main.

Implemented the three approved changes. All 11 focused tests passed. Chromium verified the three questions, gaps in two branches, the return warning, normal suspension if one day opens, no warning when no days count, and the barcode ready for another reading. Formatting passed.

## Next
Collect the broader suite and static checks. The dependency check reported an advisory in a dependency already on main. Keep dependency work separate and wait for instructions on it. Wait for approval before opening a ready PR.

## Decisions and dead ends
An overdue item alone does not prove a suspension is owed. Keep an eligible overdue day and compare a calendar with and without a future opening. No database or parity rule changes.

## How to check
Use Administration to save a general rule for one category and a branch rule only for another. Return a late daily loan with a day of suspension due and no future opening. Check the three questions about limits in Administration.

`cargo nextest run --workspace --lib --test patrons --test circulation_rules -E "test(no_open_day_warns_at_the_desk) | test(overdue_notice_gaps_follow) | test(portuguese_debt_questions_say)"`
