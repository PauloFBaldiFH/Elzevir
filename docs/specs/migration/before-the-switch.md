# The report read and accepted before the switch (v0)

> Status: v0, item `W3-01` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit), second pull request. Basis: [the switch](koha-cutover.md), [what stays in Koha](koha-left-behind.md), [preferences](koha-preferences.md) (items 10 to 12) and [the gaps of the rehearsal](gaps.md). Exit class: N2.

The switch prints what it applied, kept without effect and did not bring when it is already done. Whoever answers for the library needs to know it before, in a text that can be read to the end, and to say that the library goes on all the same. This page describes that report, the page that shows it and the acceptance the switch asks for.

## 1. Behavior

### Making the report

1. `elzevir report-koha-switch --data-dir DIR DUMP` reads the dump and changes nothing in the library but the audit log. It takes the same dump as `switch-from-koha`, plain or compressed, and the same kind of directory: one made by `elzevir init`, still without a catalog or patrons from Koha. With the server running it stops before reading.
2. It prints the report and records it as one audit entry of kind `koha.switch_previewed`. No table is added. Each run records a new report, and the latest is the one that counts.
3. `--lang` chooses `en` or `pt-BR`; without it the language is the system's. `--annex` prints every line of every group after the report. `--saved-sql` prints the saved SQL reports with their texts, which are recorded nowhere ([what stays in Koha](koha-left-behind.md), item 22).
4. **Which copy it is about.** The report carries the SHA-256 of the dump, taken over the SQL itself, so that the same dump compressed or not is the same copy. The first twelve characters are shown. Two dumps of the same Koha are two copies: `mysqldump` writes its own time at the end, and a day of work in Koha changes what is there.

### What it says

5. **Groups.** One for each subject, in this order:

   | Group | Where it comes from |
   |---|---|
   | What changes for patrons and Items | [the switch](koha-cutover.md), item 11c |
   | To finish in Koha before the switch; to set up again in Elzevir; what will work differently | [what stays in Koha](koha-left-behind.md), item 6 |
   | Circulation rules that do not come; circulation rules kept without effect | [the switch](koha-cutover.md), items 7a, 7c and 11a |
   | Overdue notice rules that do not come | the switch, item 7d |
   | Preferences Koha 26.05 does not have; preferences kept without effect; preferences that do not come | [preferences](koha-preferences.md), items 10 to 12 |
   | The other groups of what stays in Koha, history last | what stays in Koha, item 6 |

   A preference the triage does not know is in a group of its own, so that it is said and not lost among the others. The three Koha's installer writes in every library (`FrameworksLoaded`, `Version`, `marcflavour`) are not listed there: nobody chose them, and `koha_legacy` keeps them.
6. **Each group** says how many lines it has, shows the first three, and says what the library does about it. The first group shows all its lines: they are few, and they are about people and books. The groups without a line are named together at the end, so that nothing is left to guess.
7. **The points of the rehearsal.** The gaps G1 to G11 of [the rehearsal](gaps.md) follow, each as resolved, accepted or pending. Those accepted or pending say why. A test compares them with the table of that page, so neither can change alone.
8. **No value.** Like the lists it is made of, it has counts, names of settings and the values of circulation rules. It never has a patron's value, the value of a preference, the SQL of a report or a password.
9. **What it cannot know.** A rule whose branch, category or item type does not exist is only found when the rules are written. The report of the switch itself (item 11a of the switch) is the one that names it.

### On the page

10. **Administration > Switch from Koha** (`/equipe/admin/troca-koha`, with the `system` permission, for the page and for the acceptance) shows the report while no switch is recorded: when it was made, about which copy, the groups, the points of the rehearsal and whether it was accepted. After the switch, the page opens on the lists of what was done, with a link to the report read before (`?relatorio=antes`).
11. Each group with more than three lines links to its own list (`?grupo=...`), 50 lines to a page, with the total.
12. Without a report and without a switch the page says how to make one.

### Accepting

13. The page asks for the acceptance of the latest report. Accepting records one audit entry of kind `koha.switch_accepted`, with who, when and the copy the report is about. Nothing else changes, and no table is added.
14. An acceptance is worth for the report it was given about: the latest one, about the same copy. A report made after it asks for a new acceptance, even of the same copy, because a newer version of Elzevir may bring other things.
15. **Refusals.** When a newer report was made while the page was open, nothing is recorded: the page says which copy the acceptance was about, which copy the latest report is about, and shows the latest one to be read. Accepting twice records nothing the second time.

### What the switch asks for

16. `switch-from-koha` stops before the first write, and says what to do, when:
    - no report was made in the directory;
    - the latest report was not accepted;
    - the accepted report is about another copy. The check comes with the reading of the dump, and the message gives both copies.
17. **Rehearsals.** `--rehearsal` switches without an acceptance, for a directory that is thrown away afterward. The printed report, the recorded one and the page all say that it was a rehearsal.
18. The report of the switch (item 11a of the switch) records how it started: with the acceptance (who, when, which copy) or as a rehearsal. A report recorded by an earlier version says neither.

## 2. Edge cases

1. A Koha without saved reports, plugins or additional fields: each group is named among those with nothing.
2. An older Koha, without some table or column: it counts as empty ([what stays in Koha](koha-left-behind.md), item 8).
3. A dump the switch would refuse is refused here too, with the same message, and nothing is recorded.
4. The account that accepted is deleted or renamed later: the entry keeps the account, and the page shows its present login, or that it is no longer there.

## 3. Koha sources

Koha has no equivalent. The sources are those of [what stays in Koha](koha-left-behind.md) and of [preferences](koha-preferences.md).

## 4. Parity

`livre` (migration). Unit tests in `crates/elzevir-app/src/koha_switch_report/preview/tests.rs` cover the groups, their order and the points of the rehearsal against `gaps.md`. `crates/elzevir/tests/koha_switch_acceptance/mod.rs` runs the binary and the page on a fictional dump: the report in both languages, the page, the acceptance and its refusals, a switch without a report, without acceptance, on another copy, on the accepted copy compressed, and as a rehearsal.

## 5. Out of this version

- Accepting from the terminal. The acceptance names a staff account, and the page is where that account signs in.
- What changed between two reports.
