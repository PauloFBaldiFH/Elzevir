# Each account's interface preferences

Status: evolution roadmap item `W4-08`. Basis: Pass 3, document 72, section 7 (S-OPE-04) and document 40, section 6. The pinned screens, their letters and the order of the modules came with `W2-10` ([personal navigation](personal-navigation.md)) and stay there.

Two people who share a desk do not read a screen in the same way: one wants tight tables, another wants room between the lines, and each starts the day on another screen. In Koha these choices belong to the installation, or to one browser. Here they belong to the account, so they follow the person to any computer and change nothing for anyone else. **No preference changes a permission, a rule, or what a screen does.**

## The page

1. **Where.** `GET /equipe/preferencias`, "My preferences", a screen of the home that every staff account may open. It is reached by the user menu, by "My navigation", by "Go to" and by the system map, and it returns to the home.
2. **Saving.** One form, one `POST`, with the session's token. "Back to the standard" clears every preference, and the fields of the last search ([advanced search](../catalog/advanced-search.md), items 64 to 67). Leaving the page with changes not saved asks first. A form drawn before another window or another computer saved is refused: it says so, keeps what was chosen, and saving again puts it in place of the other.
3. **Stored on the server, by account** (table `staff_preferences`, one typed row, written by the writer thread). A value that is not chosen is stored as absent and means "as everyone sees it", so a later standard reaches whoever never chose.
4. **When it takes effect.** At once, on every open session of the account, on any computer; other accounts are not touched. A session reads the preferences when it starts. If they cannot be read then, it works with the standard ones: no preference is needed to work.
5. **An account that several people share**, as at a kiosk, has one set of preferences, like it has one password and one History.
6. **History.** Each saving is an entry of the staff account's History ("Own preferences changed"). It names no patron.

## First screen

7. The account may choose the screen that opens after it signs in, among the screens "My navigation" lets it pin: those with an address of their own that it may open. The standard is the home. The home keeps its address, and the mark in the header still leads to it.
8. **The choice gives no access.** The screen passes its own access test at each sign-in. When the account may no longer open it, the home opens in its place and says which screen was chosen, which permission is missing, and what to do; when the library no longer uses that part of the system, or a later version no longer has the screen, it says that. The choice stays stored, so it works again when the permission comes back.
9. The page refuses a screen that the account may not open or that does not exist, names it, and keeps what was chosen.

## Density

10. **Lines of the tables**: standard, compact or roomy. It changes only the space above and below the lines of the tables of the staff screens, on screens from 48rem wide: narrower ones have their own arrangement. The calendar and the item grid, whose cells have their own size, and everything printed stay the same. Text size does not change: the browser's own zoom does that.
11. **Screens with a compact and a full view** (the patron record, the patron list and the catalog; interface §24): the account may open all of them compact, or all of them full. The standard is the one of each screen.
12. `Alt+Z` still changes the screen at hand, and the browser still remembers it (interface §24.1, item 7). What was chosen last wins: the preference counts from the sign-in, or from its saving, until `Alt+Z` is used on that screen. An account without this preference leaves what the browser remembers alone.

## Columns and order of the lists

16. **Where.** The staff lists below have, over their table, "Columns" (or "Order of the list", when only its order may be chosen): the columns that may be left out, each with a box, and, where item 19 says so, the order. It is on the list and not on "My preferences", because what a column is worth shows only with the list at hand.

    | List | Columns that may be left out | Order |
    | --- | --- | --- |
    | Overdue loans | days late, barcode | yes |
    | Enrolments ending | card number, category | yes |
    | Hold queues | Items in circulation, oldest hold | yes |
    | Holds to pull | none: it is not a table | yes |
    | Holds waiting for pickup | barcode, pickup branch, since | no |
    | Transfers | from, barcode, reason | no |
    | Notes on loans | branch, state | no |
    | Items found | every one but the title | no |
    | Desk records to catalog | since, by, what is missing | no |
    | Invoices | vendor, shipped, billed, shipping cost, received, state | no |
    | Late orders | every one but the box and the order line | no |
    | Order lines | vendor, basket, fund, status, copies, ordered | no |
    | Gifts | received on, donor, branch, the three counts | no |
    | Subscriptions | branch, frequency, expected, end, state | no |
    | Subscriptions ending | branch, the two notes, end | no |

17. **A column left out** is not shown, not read by a screen reader and not printed. What names the line (its title, its number) and what acts on it (the box, the link, the button) cannot be left out, so no list becomes one that nobody can work with. Leaving a column out hides no fact from anyone: the record of the line still has it, the filters still work on it, and **a CSV file still brings every column**, because a file goes to other people and to other programs.
18. **What is stored is what was left out.** A column that a later version brings shows, and so does one that was given another name.
19. **The order** may be kept on the lists whose order is a way to work them: overdue loans, enrolments ending, hold queues and holds to pull. "Always open this list in the order it has now" is offered on a list whose address names its order. After that, the list's own address, as every entry of the interface writes it, opens in that order; an address that says anything of its own, such as another order, a branch or a page, is left as it is. On a page that shows another order the box is not ticked, and saving the columns there does not lose the order kept. The catalog and the items found stay out: there the order belongs to each search, and one kept from another search would put the best answer out of sight.
20. **Stored on the server, by account and by list** (tables `staff_list_views` and `staff_list_hidden_columns`, written by the writer thread). A list seen as everyone sees it keeps no row. Each saving changes one list alone and takes effect at once in every open session of the account. There is no revision, unlike item 2: the last saving of a list wins, because the form says everything that is stored for it.
21. **"Back to the standard"** shows every column and forgets the order, for that list alone.
22. **What the server refuses:** a list that is no screen or that the account may not open, and names that no list would send. A list kept before a permission was lost stays stored and is not shown.
23. **How a list takes part.** Its template has the mark `data-list-choices` before the table and `data-col`, with the message key of the name, on each heading that may be left out; the form is drawn in place of the mark when the page goes out. A table whose lines have joined cells cannot take part as it is.
24. **History.** Each saving is an entry of the staff account's History ("Own columns and order of a list changed").

## Sounds of the desk

25. **An account may turn sounds on**: only for what needs attention, or that and another for what went well. The standard is what the library chose (item 31), silence at first. Attention is a low tone: a refusal, a question the screen asks, a notice of the reading, or a next step such as setting the Item aside for a hold. What went well is a short high one. A sound never says anything the page does not say in words, color and icon (interaction patterns §1.12, item 8).
26. It sounds when a reading is answered: on the screens that receive barcodes and in the result strip of the top bar. Several lines that arrive together, as those of a list of codes, make one sound, and attention wins. The live inventory keeps its own switch by device ([inventory](../catalog/inventory.md), item 31), which starts on for an account with sounds. **A browser may refuse to play a sound**: nothing is lost, and "Try the sounds", on "My preferences", plays both and says when the browser did not let it.

## Language of the staff interface

27. **Each account may read the staff interface in a language of its own**, among those the interface is written in, each named in itself. The standard is the library's, the one of `elzevir.toml`. It uses the languages of the OPAC visitor ([language](../opac/language.md)): the same routes, once for each language, over the same sessions and settings, and a second language is read only when an account first uses it. It does not depend on the languages the OPAC offers, which are for the public.
28. **What leaves the staff interface stays in the library's language**, whoever prints or sends it: the checkout and the hold slips, the receipt, the patron card, the statement that a patron owes nothing, the papers of a gift, the order of a basket or of a group, and the claims to vendors. The notices to a patron go in the patron's ([notices in the patron's language](../circulation/notice-language.md)). A spreadsheet the account takes for itself comes in the account's.
29. **Before the sign-in**, and once the session ends, the pages are in the library's language. A language that a later version no longer has is the library's.
30. What somebody typed, the names the library gave and the titles stay as they are. The History keeps what was done, not its words, so each account reads it in its own language.

## What the accounts start with

31. **The library may choose what its accounts start with**, in the group "Staff interface" of the [policy choices](../operations/policy-choices.md) (item 61). It holds for an account that chose nothing about it, from its next page on, and "My preferences" says what the library chose. What an account chose wins, silence included.
    - **Sounds** (`staff.interface.desk_sounds`): both sounds of item 25, or none. A library that comes from Koha brings its own (`AudioAlerts`).
    - **First day of the week** (`staff.interface.first_weekday`, Sunday at first): where the weeks of the library's calendar start ([calendar](../circulation/calendar.md), item 11), in the grid of the month, in the list of weekdays and in the opening hours. It is another line of "My preferences", with the seven days. It changes no closed day, no due date and no report: a week of a report is counted from Sunday for everyone, so two people read the same number. A library that comes from Koha brings its own (`CalendarFirstDayOfWeek`).
    - **Items shown in the catalog** (`staff.interface.own_branch_items`, of every branch at first): of every branch, or only of the one where the session is ([listing](../catalog/listing.md), item 23b). The switch over the catalog saves the account's own choice. A library that comes from Koha brings its own (`FilterSearchResultsByLoggedInBranch`).

## Koha

32. Koha has no first screen by account and no density. Its staff tables have a button to hide columns, which the browser keeps in its local storage (`datatables.js`, `stateSaveCallback`), so it stays on that computer and is of whoever uses it, and the library's own choice of columns (`admin/table_settings.yml`). Here the choice is of the account. The preferences that this item takes from the Koha of the library (`AudioAlerts`, `CalendarFirstDayOfWeek`, `FilterSearchResultsByLoggedInBranch`) are the starting value of the accounts (item 31): all three are brought. In Koha the language of the staff interface is chosen in the browser, among those of `StaffInterfaceLanguages` and where `StaffLangSelectorMode` puts the choice. Here neither has anything to bring: every language of the interface is offered to every account, and an account starts in the library's. There the sounds (`AudioAlerts`) are of the whole installation.

## Left out

33. The theme, light or dark, stays in the browser (interface §22, item 9): it depends on the light of the room and on the screen, not on the person.
34. A starting set for each kind of library waits for the segment profiles (`W4-19`).
35. The claims of serials, drawn as one table for each vendor, and the item grid, which has its own arrangement, have no choice of columns.

Tests: `crates/elzevir-app/src/staff_preferences.rs`, `crates/elzevir-store/tests/staff_preferences.rs` (stored, replaced, refused when stale, by list, in the History), `crates/elzevir/tests/entries/preferences.rs` (through the server: the first screen, a lost permission, two sessions of one account, another account untouched, the density and the zoom, the refusals, every screen in the language of each of two accounts), `crates/elzevir-web/src/list_views.rs` (each list is a screen and names its columns), `crates/elzevir/tests/overdue_list/mod.rs` (the columns and the order of a list through the server, another account untouched, the refusals, after a restart), `e2e/staff-entries.mjs`, for the lists `e2e/hold-queue.mjs`, and for the Items of one's own branch `e2e/items-as-a-list.mjs` (by keyboard, in two browsers).
