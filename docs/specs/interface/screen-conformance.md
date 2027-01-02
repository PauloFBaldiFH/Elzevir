# Screen conformance: the ten questions, asked of every staff screen

> Status: v0, evolution roadmap item `T-CONF-01`, first slice: the report. Basis: the ten interaction questions of `CLAUDE.md`, the [interaction patterns](interaction-patterns.md), and the registry of staff screens. Criterion (RC-3 of [doc 03](../../architecture/03-reconstruction-strategy.md)): **every screen of the registry answers the ten questions with "yes" or "not applicable", or is on a list of waivers that Paulo approved.**

## 1. The report

1. `data/elzevir/screen-conformance.tsv` has one line for each screen of `data/elzevir/staff-screens.json`, in the order of the registry: the route, then the answers to questions 1 to 10.
2. An answer is one of:

| Answer | Meaning |
|---|---|
| `yes` | The walk measured it and it holds |
| `no` | The walk measured it and it does not hold. The screen owes a correction |
| `n/a` | The question does not apply, by what the walk measured (a page with no form refuses nothing, for example) |
| `?` | To check: the walk cannot tell. It is never written as "yes" |
| `yes:<file>` | Written by hand: the named test or browser script proves it |
| `n/a:<reason>` | Written by hand: why the question does not apply |

3. An answer written by hand stands where the walk says `?`, and a `yes` with its proof also where the walk measures `yes`. Anywhere else what the walk measures wins, a `no` above all.

## 2. The walk

4. `e2e/screen-conformance.mjs` fills one fictional library (`e2e/screen-library.sql`, with one of everything and lists longer than a page), starts one server, and opens every screen in Chromium with an account that may do everything. It opens them again with an account that only signs in.
4a. A second library answers question 5 for the screens where the first one shows no long list: `e2e/long-library.mjs` adds `e2e/screen-library-long.sql` to it, then copies the rows of each table about 60 times, with other names and numbers, while the server is stopped. A copy that a rule of the table refuses is left out. A list of 20 lines a page is long there when it has a next page.
4b. Questions 8 and 9, and the saves of item 4e, are answered each in a library of its own, equal to the first and served beside it: what one question saves does not decide what is left to save for another.
4c. What only an operation makes, the walk makes by the same pages a person uses: a batch of records changed, a table brought by a recipe and reviewed. The account that made it is the one that opens it, and sends its forms.
4d. The forms that change a staff account change one that signs in nowhere: a new password or access ends the sessions of the account, and the walk would lose its own.
4e. Whether a save undoes another is asked of every form with two fields or more, and of a form whose one field is a text of many lines, since it may hold a whole list, whether or not it says it has a version: `e2e/lost-updates.mjs` reads the form twice, saves a change to one field from the first reading, saves a change to another field from the second, or to the same one where there is no other, and reads the page once more. The change of the first must still be there, or the second must have been refused. It does so in a library of its own (item 4b), by requests, without drawing the page. What an account keeps for itself is left out, and so is what ends the session, changes the modules, or works on the whole library.
4f. Every button that sends a form is pressed twice, as in a double click, on the page as it opens: `e2e/leaves-once.mjs` counts what leaves, and more than one is a failure that names the screen and the button ([interaction patterns](interaction-patterns.md), 1.10, item 6). What leaves is stopped on the way, so nothing is saved, and a form a script sends is counted like the others. A desk that reads codes keeps each reading, and answers question 4. A button whose form a script does not let go as it stands, because a field is empty for example, is counted in the last lines of the walk as not having left.
4g. Every screen is opened once more in an odd library (`e2e/odd-library.mjs`), which has what a real one has and the fictional one does not. Each register has eight names typed out of order, some with an accent or a small letter at the beginning: a list or a box with all eight in the order of the letter codes, and not in the [order of names](names.md), is a failure. A list in another order, as of date, is none. And the moments of the library were written under another law of the clock ([due date](../circulation/due-date.md), item 13): a screen that answers otherwise than in the first library is a failure.
5. The server of the walk reaches no network: a screen that asks an outside source shows its answer for a source that does not reply.
6. A screen the fictional library cannot open yet is `?` in the questions about its page. It is not a "no", and it is not hidden.
7. What each question measures:

| Question | Measured | Not measured (`?`) |
|---|---|---|
| 1. Registry, home, name, way back | The page has the staff header, one main heading, and in its content a link to its hub, to the screen it comes from, or to a screen above it. Hub pages and the pages of the home hub have the way back in the header | |
| 2. Reached from the hub | Links and forms lead to it from the hub pages and the two searches of the bar | A screen reached only by a script or after an operation |
| 3. Focus | `no` when nothing has the focus once the page is drawn; or once a form, sent right or wrong, was answered; `yes` when something has it each time | A page whose forms could not be sent |
| 4. Barcodes | `n/a` without a field for readings (a code that is one more field of a form to fill in is none). Two codes are read in a row, the second before the answer to the first: `yes` when each reached the server alone, once and in order, both have their line, and the field is empty and ready. A screen that looks one code up answers for the last, which stays in the field chosen whole, for the next to take its place | A lone code field that does not say which of the two it is |
| 5. Lists | From 40 rows on, or with a next page, in either library: the total is on the page, it agrees with the rows or there is a next page, and the order can be chosen or is stated | A list that neither library makes long, or whose lines come from the search index or from a file |
| 6. Refusals | Each form is sent about something that is gone, which someone else took away while the page was open: the number in its address, or of the first thing it names, is of nothing. Each with a field to write in is also sent with the fields empty and with what no field takes. `yes` when every answer of 400 and above, and every alert, is in a page of the staff frame that says something; the refusals met by questions 8 and 9 count too. `n/a` without a form that writes, or when the forms write only what the account keeps for itself | A form nothing sent was refused; whether the words name the rule and the next step |
| 7. Without permission | The refusal is a page with the header and a heading, with status 403. `n/a` when every account may open the screen | |
| 8. Unsaved text and conflict | `no` when a form with more than one field lets the page go without asking; when the save of a second person puts back what a first one had just changed (item 4e); or, when a form carries a version or a mark, once two sessions open it, change the same field, and save: the second must be refused in words and keep what it typed, unless what it was about is gone. `yes` when it asks, loses nothing, and passes the conflict, or makes a new record for each | A form with a version whose first save the walk could not make |
| 9. History | `n/a` without a form that writes, or when the forms write only what the account keeps for itself (the columns of a list). Each form is sent with what a person could write in it (item 13a); for each command it left in the log, `yes` when a History shows it: that of an entity it touched, or that of the register, opened from the screen, with the account that made the change. A work the server does in pieces, such as a file of titles, answers by the one line its History has for the whole. What an import wrote is shown by the report of that import, which names the account ([history](../catalog/history.md), item 5) | A screen where no form could be saved |
| 10. Terms | No raw message or empty value on the page. `cargo xtask check-terms` checks the words of the language files | |

8. The measures are signs, not judgments. A form whose fields save by themselves, for example, is answered by correcting the measure or the screen, never by editing a measured cell.

## 3. What keeps it true

9. `cargo xtask check-entries` refuses a screen without a line, a line without a screen, a line without ten answers, an answer that is none of the above, and a proof that is not a file. It needs no browser.
10. The number of `no` is written in `xtask/src/conformance.rs` and only falls. A change that corrects screens lowers it, and a change that would raise it is refused.
11. The regular checks run the walk and compare it with the report, cell by cell. A screen that got worse, or better, without its line fails there. The one exception is a difference between `yes` and `?` in questions 8 and 9: those answers come from forms that several people save at once in one library, so whether one could be saved depends on what the others did first, and the `yes` stands. A `no` in them always fails.

## 4. Answering for a new or changed screen

12. Declare the screen in the registry, build the program, and run, with Playwright installed in `e2e`:

```sh
node e2e/screen-conformance.mjs target/debug/elzevir --write
```

13. When its address needs more than 1 in place of each parameter, add it to `ADDRESSES` in the script. When it needs data, add the fewest rows to `e2e/screen-library.sql`; one row is enough for its list to be long in the second library, unless it depends on something else, which goes in `e2e/screen-library-long.sql`.
13a. A form that asks for something that exists, a card or a barcode, or for a file that can be read, has its values by route in `e2e/screen-fillings.mjs`, with the form of the page that follows, as after a preview. Any other form takes any text.
14. Correct each `no` in the line. For each `?`, write the proof or the reason by hand, and run the walk once more: it keeps what was written.

## 5. Where the report stands

14a. Every screen of the registry is answered: no `no`, no `?`, and no waiver asked for. A new screen that arrives with a `?` is answered in the pull request that brings it.
14b. The walk opens no page in three: two answer with a file to print, and their lines are answered by hand; the third is the review of a record read from photographs, which needs a provider that reads them. Its answers are proven by the tests its line names.

## 6. Out of scope

15. Whether a screen serves the people at the desk is class N4, a session with people. Desk and cataloging screens stay "awaiting N4" whatever this report says.
16. The OPAC. The registry and the ten questions are of the staff interface.
