# ADR 0039: A course rule is an overlay with dates

- **Status:** proposed (draft of 2026-12-24, stage 1 of Paulo's request to bring
  in the Koha modules left out of the roadmap). It decides nothing until he
  answers "Aprovo". The merge of the pull request that adds it is not the
  approval.
- **Study:** [Koha modules left out of the roadmap](../architecture/koha-modules-study.md),
  section 4.
- **Cards:** `W6-01`. Roadmap work `T-ADR-09`.

## Context

A teacher asks for ten books to stay on the short-loan shelf during the term.
Koha rewrites the Item with the course values and keeps the originals beside it
(`course_items`, `C4/CourseReserves.pm`). They go back when somebody disables the
course. There are no dates and no task. An edit made to the Item meanwhile is
lost when the originals are written back.

Paulo's condition: the temporary rule of the Item goes back by itself at the end
of the period.

## Decision

1. **The Item is not rewritten.** The overlay is a row with the Item, the
   offering of the course, the first and the last day, and what changes: loan
   rule, location, collection. What it leaves empty stays the Item's own.
2. **The date decides.** The one function that resolves the rule (ADR 0021)
   receives today and the overlays of the Item, and picks the one valid today.
   After the last day the Item's own value answers, whether or not a task ran.
3. **The daily task does the rest:** it refreshes the index and lists the Items
   to put back on their shelf.
4. **A loan keeps the due date it was given.** The end of the course does not
   change a loan in progress, and a renewal uses the rule of its own day.
5. **One rule at a time.** Two offerings may share an Item when they ask for the
   same values, or on different days. Different values on the same day are
   refused, with both named.
6. **Editing the Item** during the period changes its own value and says when it
   will show.
7. **The list is of Works or Instances**, basic or complementary. An Item enters
   only when it is set aside for the course.

## Alternatives considered

**A. Rewrite and restore**, as Koha. Simple to read, and wrong whenever the task,
the edit, or the second course arrives out of order. **B. A copy of the policy for
each course.** It puts the exception among the permanent rules and leaves rubbish
there. **C. The overlay (recommended).**

## Consequences

- Every reader of an Item's location or collection must say whether it wants the
  *own* or the *current* value. The Item grid shows both; counts by collection use
  the own value.
- The policy cached for the desk must notice midnight in the library's time zone.
- One migration: courses, offerings, instructors, entries, overlays.
- Changing the home branch for a course does not come: a deviation to register.

## Proof required

On the oracle: a course on and off, one Item in two courses, an Item edited
meanwhile. In the domain: a property test, that on the day after the last one the
resolved rule equals the one of an Item without overlay. In the store: the same with
no task run for a week.
