# Course reserves and reading lists

> Status: v0, evolution roadmap item `W6-01` ([doc 03](../../architecture/03-reconstruction-strategy.md)), in five pull requests. Decision: [ADR 0039](../../adr/0039-course-rules-as-an-overlay.md). Study: [Koha modules left out of the roadmap](../../architecture/koha-modules-study.md), section 4. Based on Koha 26.05.06 `C4/CourseReserves.pm`.

A teacher asks for ten books to stay on the short-loan shelf during the term. While the course runs, those Items follow another loan rule, and may stand in another location and belong to another collection. When the course ends, each Item is what it was, with nobody having to remember it.

## 1. What changes about an Item, and for how long (pull request 1)

1. **A course rule is a row of its own**, never a change to the Item. It has the Item, the offering of the course it comes from, and what changes: the circulation policy, the location, the collection. At least one of the three is said. What is not said stays the Item's own. The first and the last day are those of the offering, written once, so all its Items end together.
2. **The date decides.** A course rule is in force on every day from the first to the last, both included, in the library's time zone. On the day after the last one the Item's own values answer. No task has to run for that, so a server that was off that night lends nothing by the wrong rule.
3. **Own and current value.** The *own* value is what the Item's record keeps. The *current* one is the course's, when a rule in force says it, or else the own one. An edit to the Item changes the own value, at any time, and shows when the course no longer says otherwise.
4. **One function answers** which values are current, from the own values, the Item's course rules, and today (`elzevir_domain::course_rule::in_force`). Nothing else compares these dates.
5. **What reads the current policy:** all that the desk, the OPAC, the terminals and the tasks decide about a loan or a hold: whether the Item is lent, for how long and until when, the limits it counts in, renewals, fines, loan and hold fees, transfers between branches, and the status changes at the desk. The Items whose loans are not renewed by their location or collection ([renewal](renewal.md), item 9b) are read by the current ones.
6. **What reads the own policy:** the Item's record and its editing, exports, the counts of the collection by policy, the default replacement price and the processing fee of a lost Item (what the book is worth does not change with a course), and the Items a check-in or a checkout moves to another location ([lost, damaged and withdrawn Items](lost-items.md), item 2b), since that move writes the Item itself. The comparison of loans, fines and holds with Koha uses the current one, which is what Koha has in the Item then.
7. **Each act uses the rule of its own day.** A loan keeps the due date it was given, whatever happens to the course. A renewal, a fine and a limit are worked out with the policy that is current when they are worked out, as Koha does with the Item as it is then.
8. **Two courses, one Item.** Rules of two offerings may cover the same day only when they say the same about each value that both change. A value that only one of them changes is no disagreement. Otherwise the second one is refused, and the refusal names the other offering, its days, and the value in question.
9. **The home branch is not changed by a course**, and neither is the holding one ([section 5](#5-deviations)).
10. **The module** `course_reserves` ([modules](../operations/modules.md)) starts off. It enters with its first screen, in pull request 2: until then nothing can write a course rule. Switching it off with a rule in force is refused, with how many Items would change rule, and while it is off no course rule is in force. A loan, a renewal or a return costs one more read by the Item's number, which finds nothing in a library without courses.

## 2. What the next pull requests bring

11. **Courses, offerings and lists** (2): a course (department, number, name), its offerings (a period with first and last day, class, places, instructors, staff and public note), and the entries of the list, of a Work ("any edition"), an Instance, or neither yet, each basic or complementary, in an order, with notes. An Item enters when it is set aside, by its barcode. Three permissions, as Koha: manage the courses, add entries, remove them. The list of holds to pull and the Item grid show the current location, so nobody looks for a book on the shelf it left.
12. **OPAC and API** (3): the open lists by course and by instructor, each title with its availability and its online access.
13. **The end of a period** (4): the notice days before, the Items to put back on their shelf, the copy to the next period, and the copies and online access against the places.
14. **From Koha, and the reports** (5): items 15 to 17.
15. A course of Koha has no days. Each arrives with the day of the switch as its first and no last day, and the switch lists them, for the library to give one.
16. **The Item's own value is the stored one.** For an Item whose `course_items.enabled` is `yes`, the row of `items` holds the course's values in each field marked `_enabled`, and `_storage` holds the own ones. The switch reads the stored one as the own, and what the Item has now as the course rule.
17. A course item with no Item (`itemnumber` empty) is an entry of its record.

## 3. What Koha does, recorded

`tools/koha-parity/course_reserves.pl` recorded 19 steps on the oracle, in `crates/elzevir-domain/tests/data/koha-course-reserves-oracle.tsv`:

- the Item is rewritten when it enters a course that is on, and gets its values back when the last course that has it is switched off, or when it leaves the course;
- the values an Item without collection or location had come back empty;
- the second course that asks for other values **changes them for the first one too**, and they stay when the second is switched off;
- an edit made to the Item while a course is on is **lost** in the fields the course changes, and stays in the others;
- a course that is off changes nothing.

`crates/elzevir-domain/tests/course_rules.rs` replays them: the current values are Koha's in every step but those of the two deviations.

## 4. Edge cases

1. The first and the last day are the same: the rule holds for that one day. A last day before the first is refused.
2. No last day: the rule holds until somebody gives it one.
3. A policy, a location or a collection that a course rule names is in use and is not deleted.
4. An Item that is deleted takes its course rules with it, and they come back with it from the bin. One whose offering is gone, or that another course disagrees with by then, stays out, and the restoration says so.
5. A loan by the hour made on the last day keeps its due time on the day after.
6. The same Item twice in one offering: the second rule is refused, the first one is edited.

## 5. Deviations

Proposed, to be registered with the pull request that brings each, after Paulo's approval of the first two in ADR 0039:

- An edit to the Item during a course is kept (item 3). Koha overwrites it with what it had stored.
- Two courses that disagree about one Item are refused (item 8). In Koha the last one to be saved decides for both.
- A course does not change the home or the holding branch (item 9). Koha can, which moves the ownership of the Item in every count. A location and a transfer give the same service.

## 6. Origin in Koha

- `C4/CourseReserves.pm`: `ModCourse`, `ModCourseItem`, `ModCourseReserve`, `EnableOrDisableCourseItem`, `_SwapAllFields`, `_RevertFields`.
- `course_reserves/*.pl`, `opac/opac-course-reserves.pl`, `opac/opac-course-details.pl`; preference `UseCourseReserves`; permissions `manage_courses`, `add_reserves`, `delete_reserves`.
- Tests: `t/db_dependent/CourseReserves.t`, `t/db_dependent/CourseReserves/CourseItems.t`.
