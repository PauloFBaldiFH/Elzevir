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
9. **The home branch is not changed by a course**, and neither is the holding one ([section 6](#6-deviations)).
10. **The module** `course_reserves` ([modules](../operations/modules.md)) starts off. Switching it off with a rule in force is refused, with how many Items would change rule, and while it is off no course rule is in force. A loan, a renewal or a return costs one more read by the Item's number, which finds nothing in a library without courses.

## 2. Courses, periods, and the Items set aside (pull request 2)

11. **A course** has a **name** of 1 to 200 characters, and may have a **department** and a **number** ("MAT 101") of at most 100 each. Two courses may have the same name: the number, the department and the period tell them apart. Koha keeps the departments in a list of authorized values; here the form proposes the ones in use, so nobody has to fill a list before the first course.
12. **An offering** is the course in one period. It has the **first day**, the **last day** or none, and may have the **term** ("2026/1"), the **class**, how many **places**, one to twenty **instructors** by name, a **note for the staff** and one **for the public** of at most 1,000 characters each. Terms in use are proposed, as departments.
13. **An instructor is a name**, of at most 200 characters, and nothing else. Koha ties it to a patron, and uses the tie only to write the name; here no patron record says who teaches, and a public page never leads to one.
14. **Switched off by hand.** An offering may be switched off before its last day, as Koha's course, and on again. While it is off none of its rules is in force, and it holds no Item from another course.
15. **Setting an Item aside** takes its barcode and what changes: the circulation policy, the location, the collection, at least one. The choice stays for the next barcode, so a pile is read one after the other. A location or a collection must belong to the home branch of the Item, and the refusal says which branch it is of. Where the library keeps the Items of each branch apart ([staff profiles](../operations/staff-profiles.md), item 42e), an account sets aside, edits and takes out only the Items of the branches where it works.
16. **What is said of each Item:** its own value and the course's side by side, and until when. An Item is edited in the list, and **taken out** of the course, which gives its own values back at once.
17. **The days and the switch are checked for every Item.** Changing the days of an offering, or switching it on, is refused when one of its Items would then disagree with another course (item 8). The refusal names the first Item, the other course, its days, and the value.
18. **Deleting** an offering takes its Items out of it, after a confirmation that says how many are aside. A course that still has offerings is not deleted: the refusal says how many. Their History stays.
19. **A change made over an older version** of a course or an offering is refused.
20. **Three permissions**, divided as in Koha: **course reserves** (`course_reserves`; `manage_courses`) keeps the courses and the offerings, **set aside for courses** (`course_items_add`; `add_reserves`) sets Items aside and edits their rule, and **take out of courses** (`course_items_remove`; `delete_reserves`) takes them out. Any of the three opens the pages. The migration gives them to who had the back office of circulation, which moves Items between shelves today.
21. **Screens.** `/equipe/circulacao/cursos` lists the courses, by name, number, department or instructor, 50 to a page, with the periods in force first shown. The page of a course has its offerings, and the page of an offering its Items, 50 to a page, and the field of the barcode.
22. **History.** The course and the offering have a History each, and what was done to an Item shows in the Item's.
23. **Where the book stands today.** The list of holds to pull, the Item grid, the list of Items, the record in the OPAC and the next shelf show the **current** location. In the grid the own values stay in the fields, and under the grid one line for each Item in a course says the course, its days, and what it changes; the rows stay one to an Item, for the keyboard and for pasting. The search and its filters go by the Item's **own** place: the index is written when the catalog changes, and a course begins and ends by the date alone, with nothing written.
24. **The home branch of an Item** set aside with a location or a collection does not change while the Item is in the offering: both belong to the branch it would leave. The days are not asked, because a period that ended may be made longer. The grid, the list of Items, the batch, an import over the Item and the undoing of one refuse it and say why, and the Item is taken out first.

## 3. The reading list, the portal and the API (pull request 3)

25. **An entry of the list** is one title the course asks for, in one of three ways:
    - **this edition**: an Instance;
    - **any edition**: a Work, whose Instances all serve;
    - **not in the catalog yet**: only a text, as the syllabus writes it, of 1 to 1,000 characters.

    Each entry is **basic** or **complementary**, may have a **note for the staff** and one **for the public** of at most 1,000 characters each, and has its place in the order of its kind. An offering has at most 500 entries. Koha has one kind, no order, and names a record or an Item.

    a. **Adding** takes what the person has at hand in one field: the barcode of a copy, an ISBN, or the number of the record. "Any edition" or "this edition", and basic or complementary, stay chosen for the next one. What is found nowhere is refused and what was typed stays, with the way to add it as a text. The card of an Instance in the catalog has "Add to a reading list", with the offerings that did not end.
    b. The same Instance, or the same Work, is not added twice to one offering: the refusal says where it is. An offering may ask for a Work and for one of its Instances.
    c. **The entry keeps the title** it had when it was added. When the record is deleted, the entry stays as a text, since the course still asks for the book, and the page says that the library no longer has it. When the record comes back from the bin, the entry points at it again.
    d. **A merge** of two Instances or of two Works takes the entries to the one that stays, and undoing it takes them back. If the offering had both, both entries stay, each with its note, and the page marks them as repeated. An Instance moved to another Work takes with it the "any edition" entries of a Work that ends with that move.
    e. **Editing** an entry changes its kind, its edition, its notes and its place (up, down). An entry that was only a text is tied to a record later, by the same field.
    f. The permission is the one of courses (`course_reserves`). Setting an Item aside for the course ([section 2](#2-courses-periods-and-the-items-set-aside-pull-request-2)) and asking for its title in the list are independent: a list may have titles with no copy aside, and the page of the Items offers to add to the list a title that is not there.

26a. **In the portal**, `GET /bibliografias` shows the lists of the offerings that are on and did not end by today, by course name, 20 to a page, with a search by course, number, department, term and instructor. One that did not begin says its first day. The page of a list has 50 titles, and the course, the term, the class, the days, the instructors, and the note for the public; then the basic and the complementary entries, in their order. Each title has the row of a search result, with its availability and its online access; one of any edition has a row for each edition the public sees, up to 5, and a link to the others. A title hidden from the public, or not in the catalog yet, shows as its text, with nothing said of why. The bar of the portal has "Reading lists" while the module is on and one is open.

26b. **On the record**, "In the reading list of" names the open lists that ask for that edition or for any edition of its Work.

26c. **Two choices**, among those of the portal: **who sees the reading lists**, anyone (default) or only who signs in; and whether **the names of the instructors** show (default yes, as Koha). With the second off they are not in the page, in the search or in the API.

26d. **The API** has `GET /api/v1/reading-lists` and `GET /api/v1/reading-lists/{id}`, with the same lists, search, order and choices as the portal. When only who signs in sees them, they ask for the token of a patron.

26e. **With the module off**, none of these addresses answers, and the bar, the record and the card say nothing.

## 3a. What the last pull requests bring

26. **The end of a period**: the notice days before, the Items to put back on their shelf, the copy to the next period, and the copies and online access against the places.
27. **The reports of the courses.**

## 3b. What comes from Koha (pull request 4)

28. **The courses.** Each row of `courses` becomes a period of a course: two rows with the same department, number and name are two periods of one. The department and the term take their names from the lists `DEPARTMENT` and `TERM`, `section` is the class, and `students_count` the places, when it is a number. A course without a name goes by its number.
    a. **Koha gives a course no days.** Each arrives with the day of the switch as its first and no last day, and the report lists the ones that are on, for the library to give one. One that is off in Koha is off here.
    b. **The instructors** come by name (item 13). A course with none comes with none, and editing its period asks for one.
    c. A text past its limit is cut, and the report says how many were.
29. **The Item's own value is the stored one.** For an Item whose `course_items.enabled` is `yes`, the row of `items` holds the course's values in each field marked `_enabled`, and `_storage` holds the own ones. The catalog is read with the stored type, collection, location and home branch, and what the Item has now becomes the rule of the course, of any course that has it. So nothing changes for the book on the day of the switch, and it goes back by itself when the library ends the period.
    a. When no course that is on has the Item, its row is its own, and the rule is what `course_items` asks for, held by a period that is off.
    b. **The branch.** The home branch goes back to the Item's own and no rule keeps the course's (item 9). The holding branch stays, since it says where the book is today. The report says how many Items a course had sent to another branch.
    c. An Item in `CART` or `PROC` keeps the location the course asks for as the rule, and the stored one as its own.
    d. A course that empties a type, a location or a collection changes nothing here, and the report counts it.
    e. A location or a collection only the course gives is made in the home branch of the Item, and an Item type only a course gives becomes a circulation policy as those of the rules do.
30. **The reading list.** Every record of a course becomes a basic entry, for that edition, with the notes for the staff and for the public of its reserves: a course item with no Item (`itemnumber` empty), and the Items too, since the list is what readers see. Two copies of one title are one entry with both notes.
    a. **The module** is on after the switch when `UseCourseReserves` is, and also when a course has Items under its rule: Koha goes on lending them by it with the preference off.
    b. The three permissions come with the staff accounts (item 20).
    c. A record or an Item that did not come leaves its course, and the report says how many.

## 4. What Koha does, recorded

`tools/koha-parity/course_reserves.pl` recorded 19 steps on the oracle, in `crates/elzevir-domain/tests/data/koha-course-reserves-oracle.tsv`:

- the Item is rewritten when it enters a course that is on, and gets its values back when the last course that has it is switched off, or when it leaves the course;
- the values an Item without collection or location had come back empty;
- the second course that asks for other values **changes them for the first one too**, and they stay when the second is switched off;
- an edit made to the Item while a course is on is **lost** in the fields the course changes, and stays in the others;
- a course that is off changes nothing.

`crates/elzevir-domain/tests/course_rules.rs` replays them: the current values are Koha's in every step but those of the first two deviations.

## 5. Edge cases

1. The first and the last day are the same: the rule holds for that one day. A last day before the first is refused.
2. No last day: the rule holds until somebody gives it one.
3. A policy, a location or a collection that a course rule names is in use and is not deleted.
4. An Item that is deleted takes its course rules with it, and they come back with it from the bin. One whose offering is gone, or that another course disagrees with by then, stays out, and the restoration says so.
5. A loan by the hour made on the last day keeps its due time on the day after.
6. The same Item twice in one offering: the second rule is refused, the first one is edited.

## 6. Deviations

Approved with ADR 0039 (2026-12-24) and registered in [known deviations](../../known-deviations.md), DEV-0043 to DEV-0045:

- An edit to the Item during a course is kept (item 3). Koha overwrites it with what it had stored.
- Two courses that disagree about one Item are refused (item 8). In Koha the last one to be saved decides for both.
- A course does not change the home or the holding branch (item 9). Koha can, which moves the ownership of the Item in every count. A location and a transfer give the same service.

## 7. Origin in Koha

- `C4/CourseReserves.pm`: `ModCourse`, `ModCourseItem`, `ModCourseReserve`, `EnableOrDisableCourseItem`, `_SwapAllFields`, `_RevertFields`.
- `course_reserves/*.pl`, `opac/opac-course-reserves.pl`, `opac/opac-course-details.pl`; preference `UseCourseReserves`; permissions `manage_courses`, `add_reserves`, `delete_reserves`.
- Tests: `t/db_dependent/CourseReserves.t`, `t/db_dependent/CourseReserves/CourseItems.t`.
