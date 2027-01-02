# Several desks in a branch

> Status: v0, evolution roadmap item `W7-10` ([doc 03](../../architecture/03-reconstruction-strategy.md)), the desks, the desk where a hold waits, and both in the switch from Koha. Study: [Koha modules left out of the roadmap](../../architecture/koha-modules-study.md), section 10.

A building with a desk on each floor has to tell the patron which one has the book. A branch registers its desks, each computer says at which one it is, and a hold set aside there says so wherever the patron or the staff read that it waits.

In this document a **desk** is one counter inside a branch. Elsewhere in the specifications and in the code, "the desk" is the branch where somebody works; the code calls the counter a `BranchDesk`.

## 1. Behavior

### The desks

1. **A desk has a name and a branch.** The name has 1 to 100 characters, and no other desk of the same branch has it, whatever the case of the letters and the accents ([names](../interface/names.md), item 3). Two branches may each have a "Ground floor".
2. **They are kept** at `/equipe/admin/balcoes`, under Administration, with the permission for the circulation rules, as the groups of branches are. A desk is created and renamed there. It does not move to another branch: what waits on its shelf would move with it only on paper.
3. **Deleting a desk** leaves the holds that wait there waiting, at the branch, without a desk (Koha: `ON DELETE SET NULL`). The page says how many wait there before it is asked, and the change says so after.
4. **History.** Each change is `circ.change_branch_desk` in the audit log, and shows in the History of the branch.

### At which desk a computer is

5. **The computer is at a desk, and not the person**: whoever sits at the ground floor is at the ground floor. So the choice is kept in that browser, for a year, and goes on from one operator to the next. Koha asks each operator at each sign-in, and a session where nobody answered sets holds aside at no desk.
6. **The second desk makes the choice appear.** With two desks or more at the session's branch, the header's branch menu lists them, and the header shows the one chosen after the name of the branch, or that none was. With one desk or none there is nothing to choose, and the header stays as it was: the name of the only desk says no more than the name of the branch.
7. **Choosing** is a `POST` to `/equipe/balcao` with the session's token, the desk (`balcao`, empty for none) and the screen to go back to (`volta`). A desk of another branch, or one deleted meanwhile, is refused with the reason.
8. **A choice holds only at its branch.** In a session at another branch it counts for nothing, and it counts again when the session is back. A desk deleted afterwards counts for nothing either.

### Where a hold waits

9. **A hold set aside to wait keeps the desk of the computer** that did it, at the check-in, by itself or by the button (Koha: `set_waiting`). Reading the Item again at another desk moves the hold there; a computer at no desk changes nothing in a hold that waits already. Where the branch has desks to choose from, the answer says at which one the hold waits, or that this computer is at none and what to do.
10. **The writer checks the desk**: one that is not of the branch where the Item is set aside is not written, and the hold waits at the branch. The answer to the operator never fails for this.
11. **The desk is forgotten** when the hold stops waiting: back to the queue, or in transit to another branch (Koha: `revert_found`).
12. **A hold that takes over the place of an expired one**, with the Item where it was, waits at the same desk (Koha: `Koha::Hold::_cancel` hands on `desk_id`).
12a. **A checkout that is undone** gives the hold back at the desk where it waited, unless the desk was deleted meanwhile.
13. **Self-check terminals and the hourly runs** are at no desk.
14. **Where it shows**, after the branch: the slip, the list of holds waiting for pickup, the holds on the patron's record, and the patron's account on the OPAC and in the API, which all name the place of pickup as "Central, Ground floor".
15. **In the notices.** In "hold waiting" and in the reminder of a hold, the line of each Item says its desk, on paper, by e-mail and to the phone. So a reminder of holds at two desks says which is where, and a text the library wrote says it too, with `{items}`. The desk is read when the notice goes out, so a hold moved meanwhile says the new one. Koha's letters do not say it.

### From Koha

16. **The desks** of a Koha with `UseCirculationDesks` on come with their names and branches. Two of one branch with the same name are one desk here, for nobody tells them apart; one with no name does not come. With the preference off none comes, so that the choice of desk does not appear by itself in a library that did not use it.
17. **A hold that waits** comes at its desk, when the desk is of the branch where it is picked up. One in the queue is at none. One in transit comes at none too: Koha keeps the desk it left, which says nothing of where it will wait. Neither does a desk of another branch, which Koha lets a hold have. A hold that ended keeps no desk.
18. **The report of the switch** says how many desks were made, how many were left out and why, and how many holds wait at one.

There is no switch of the module: a library that registers no desk sees one empty page under Administration and no other change.

## 2. Origin in Koha

`desks` (`desk_id`, `desk_name`, `branchcode`), `admin/desks.pl`, and the preference `UseCirculationDesks`, off by default. `C4::Auth` and `circ/set-library.pl` put the desk in the session. `circ/returns.pl` hands it to `C4::Reserves::ModReserveAffect`, and `Koha::Hold::set_waiting` writes it to `reserves.desk_id`. It shows in the lists of holds waiting (`waiting_holds.inc`) and in the patron's holds on the OPAC (`holds-table.inc`).

In Koha the name need not be unique, and any computer may choose the desk of another library with a form made by hand. The session lists only the desks of the library chosen.

## 3. Out of scope

- The cash register of each desk, which Koha also offers beside the desk at the sign-in: a register has its own page ([cash registers](cash-register.md)).
- A patron choosing at which desk to pick up. The branch is what is chosen; the desk is where the Item was set aside. Koha does the same.

## 4. Parity

Not a parity area: no due date, fine or place in the queue depends on the desk. The switch is checked against `koha-copies-and-desks-switch-oracle.tsv`, recorded on Koha 26.05.06 by `tools/koha-parity/copies_and_desks_switch.pl`: 5 desks and 8 holds. Exit class **N2**, **N3** for the switch, awaiting N4.
