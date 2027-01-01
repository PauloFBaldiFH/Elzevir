# The ages of a patron category

> Status: draft, item `W2-24` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [patrons](patrons.md), [changing many patrons at once](patron-batches.md) and [guarantors](guarantors.md). Based on Koha 26.05.06.

A library has "Child" until 12, "Youth" until 17 and "Adult" from 18 on. Children grow, and someone has to notice. The category says from which age to which age it goes and what comes next, registering someone in the wrong one is refused, and Elzevir shows who has grown past their category, for the staff to change all of them at once. The library may also let Elzevir change them by itself.

- **PR 1:** the ages of a category, the check at a registration and the warning at the desk (items 1 to 9).
- **PR 2:** who is outside the ages of their category, and changing them at once (items 10 to 15).
- **PR 3:** the change made by itself, when the library chooses it (items 16 to 21).

## 1. Behavior

### The ages

1. **By category**, on a page of its own, "Ages" (`/equipe/leitores/categorias/{id}/idades`), linked from the category on the list of categories, with the permission to register and edit patrons. Ages someone else changed while the page was open are not saved over ([interaction patterns](../interface/interaction-patterns.md), 1.10, item 7).

   | Field | Koha | Empty means |
   |---|---|---|
   | From this age, in whole years | `dateofbirthrequired` | no least age |
   | To this age, that age included | `upperagelimit` | no greatest age |
   | Who grows past it goes to | the `--to` of `update_patrons_category.pl`, typed at each run | nobody is proposed another category |

2. **Limits.** From 0 to 150 years, the least not above the greatest. The next category needs a greatest age. It is not the category itself, nor the one registrations wait in ([patron account](../opac/patron-account.md), item 40). A category that another one names as its next cannot be deleted, and the refusal says which one names it.
3. **History.** The change shows in the History of the category.
4. **The age** is the number of whole years completed on a day, by the rule of the age limit ([patrons](patrons.md), item 64). With "to 12", who completes 13 today is outside today.

### Registering

5. **At the desk** a patron whose age on the day of the enrolment is outside the ages of the category is refused. The form says the ages beside the name of each category, and the refusal says that they do not fit, and that the category or the date of birth has to change; what was typed stays.
6. **A patron on file stays.** Growing older never stops an edit. The ages are checked again only when the category or the date of birth changes, against today. A change of category made by a batch is not refused: the preview counts who would be outside the ages of the new category.
7. **Without a date of birth** nobody is refused. A library that depends on the ages requires that field ([patron form](patron-form.md)).
8. **On the portal** a registration is checked against the ages of the category registrations wait in, before any e-mail goes out, and so is a patron's request to change their date of birth against their own category.
9. **At the desk, a warning.** The situation of a patron outside the ages of their category says so: "18 years old: Child goes from 0 to 12", with a link that opens the edit of the record for who may edit patrons. It stops nothing: no loan, renewal or hold asks for the age of the category (Koha: `is_valid_age`, a message on the same screens).

### Who has grown

10. **The page** "Outside the ages of the category" (`/equipe/leitores/idades`), linked from Patrons, with the permission to register and edit patrons. It has one line for each category with ages, with how many of its patrons are over and how many are under, at the active branch, and how many have no date of birth, whom no age reaches.
11. **To the work.** "Change them" beside those over opens the change of many patrons with the filter filled in: the branch, the category, "over the greatest age", and the next category as the new one. Those under open it without a new category. Nothing is changed before its preview.
12. **The filter** of the change of many patrons gains "over the greatest age of their category" and "under the least age" (Koha: `--too_old`, `--too_young`), which add up with the others. The day is the day of the preview.
13. **The hub** of Patrons and the staff home count the patrons over the greatest age of a category that has a next one, at the active branch, for who may do the work. With none there is no line.
14. An anonymized patron and a registration that waits for acceptance count nowhere.
15. A patron with a guarantor does not go by a batch to a category that never has guarantors ([patron batches](patron-batches.md), item 22): the preview says how many, and the change is made on their record. A library whose adults may have a guarantor does not meet it.

### By itself

16. **A choice of the library**, `circulation.enrolment.category_change_by_age` in the group "Enrolment" of the [policy choices](../operations/policy-choices.md): Elzevir only tells who has grown (the page and the count of items 10 and 13, the value of a new library) or **changes them by itself**. The preview of the choice says how many patrons the next run would change.
17. **Once a day**, with the choice on, the scheduler moves the patrons of every branch who are over the greatest age of a category to its next one, one numbered batch for each category, with no staff member. A batch takes at most 20,000 patrons; the next run takes the others. The page of item 10 says that the library chose it, and who stays there for the staff. The batches show in the list of batches, each with its button to undo.
18. **What the patron takes from the new category** follows the two choices of the library ([patrons](patrons.md), items 57 to 60). Where the library asks each time there is nobody to ask, and the patron keeps the end of the enrolment and the notices they have, as in Koha.
19. **Undone means undone.** A patron taken back by undoing a batch, of the staff or of Elzevir, is not moved again by itself out of the same category. They stay on the page of item 10.
20. **One step a day.** Who goes from Child to Youth and is already over the ages of Youth goes on to Adult on the next day. The same holds for who a batch of the staff moved today.
21. **The run** writes in the operations log how many patrons changed and how many stay over the ages for the staff, and nothing when nobody changed.

### From Koha

22. **The switch** brings the two ages with the category. A category found by name keeps its own ages unless Koha has one. Koha keeps the next category in the command line of its job, outside the database, so the library chooses it on the page of the ages. A least age above the greatest is left out, both of them.

## 2. Edge cases

1. "To 12": 12 years and 364 days is inside; the thirteenth birthday is outside.
2. Born on 29 February 2012, "to 12": outside from 1 March 2025 on.
3. From 0 is the same as no least age.
4. The next category has ages that the patron does not meet either (Child to 12, next Adult from 18, a patron of 15): the preview of the batch counts them, and the change by itself leaves them, since it would only move the problem.
5. Two categories that name each other: allowed, since the ages decide, and one step a day cannot turn without end inside one run.
6. A category deleted while a page is open: not found.

## 3. Origin in Koha

- `Koha::Patron::is_valid_age`, `Koha::Patrons::search_patrons_to_update_category` and `update_category_to`, `misc/cronjobs/update_patrons_category.pl`, `members/memberentry.pl`, `opac/opac-memberentry.pl`, `circ/circulation.pl`, `members/moremember.pl`, `admin/categories.pl`.

## 4. Deviations and choices

- **The birthday counts.** Koha's job takes who was born *before* the day that makes the age, so a patron stays one more day in the old category, while its own screens already say that the age is wrong. Here both use the same rule.
- **An edit is not refused** because of a birthday (item 6). Koha checks on every save, so the phone number of a child who turned 13 cannot be corrected before the category changes.
- **The next category is part of the category.** Koha's is an argument of the job, one line of `cron` for each pair.
- **A patron who does not fit the next category** is not moved by itself (edge case 4). Koha moves everyone.
- **Money** is not a filter here (Koha: `--finesover`, `--finesunder`): the situation of the patron follows them to the new category.

## 5. Parity

Rules read in Koha's source and in its tests (`t/db_dependent/Koha/Patrons.t`, subtest `search_patrons_to_update_category tests`, and `t/db_dependent/Patrons.t`), whose cases of too young and too old are tests here.
