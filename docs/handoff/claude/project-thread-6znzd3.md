# RS2-04, parts of a day

- **Goal:** group by year, month, week, day, and weekday; a count per weekday in the library's time zone across a change of its clock.
- **Done:** `DayPart` in the model, `Reach::part` and `Reach::kind`; compiled in `FieldSql::part`; a day compared with a month or a week stands for the one it is in (`filter.rs::within`); names and cells in `report_studio/lines.rs`.
- **Next:** open after `RS2-03` is on `main`; full checks; remove this file. Then `RS2-05`.
- **Decisions:** a part is a field (`last_seen.month`), not an option of a group, so it also filters and sorts (corpus `C-19` asks for "weekdays only"). Months and weeks are held as their first day, so they sort and compare as days. Weeks start on Sunday, as in the calendar of the library. The day itself is the field with no part.
- **To say in the pull request:** no entity of the model has a time yet; loans (`RS4-01`) bring the first. The proof uses the day an inventory writes from moments around the change of the clock.
- **How to check:** `cargo test -p elzevir-app --lib reports`, `cargo test -p elzevir-store --lib reports`, `cargo test -p elzevir --test patrons report_`.
