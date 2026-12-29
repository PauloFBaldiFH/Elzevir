# Holds to pull (v0)

> Status: v0, task 7.3 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 7, approved by Paulo on 2026-11-27), gap G3 of the [migration gaps](../migration/gaps.md). Base: [holds](holds.md). Part a (#379): the rule, the screen and its tests. Part b: the proof on the oracle. Criterion: **the same list as Koha for the same state**. Based on Koha 26.05.05.

A hold placed on an Instance whose Item stands on the shelf waits until someone brings the Item to the check-in desk, where check-in finds the hold ([holds](holds.md), item 14). The list of holds to pull tells the staff which Items to fetch from the shelves each morning. It reads the holds and the Items and adds no table.

## 1. Behaviour

1. **The holds the list looks at** (Koha: `circ/pendingreserves.pl`). A hold counts when it is in the queue (not set aside), not suspended, and placed between the first and the last day of the list, both included. A hold for a later day ([holds](holds.md), item 3b) counts by that day and not by the one it was placed on. The first day is 2 days before today (`HoldsToPullStartDate` empty, Koha's default) and the last day is today, or as many days ahead as the library counts such holds (`circulation.holds.count_days_ahead`; Koha: `ConfirmFutureHolds`), in the library time zone; the staff can change both on the page.
2. **Items that can fill them** (Koha: `Koha::Holds::get_items_that_can_fill`, `Koha::Items::filter_by_for_hold`). An Item of a counted hold's Instance can fill it when the hold asks for any Item of the Instance, or the hold asks for this Item, and the Item:
   1. is not on loan;
   2. is not lost, not withdrawn, and has "not for loan" 0 (a negative value, "ordered", does not count either);
   3. has no open transfer, so an Item in transit for a hold or back to its home branch does not count;
   4. is not the Item of a hold waiting for pickup;
   5. has a policy whose `holdallowed` rule for any branch and any patron category is not "not allowed". As in Koha, only the rule set for every branch and category counts here: a rule for one branch does not take the Item out of the list.

   A damaged Item counts, unless the library takes no hold on damaged Items ([holds](holds.md), item 6a). An Item counts once even when several holds can use it.
3. **One row per Instance.** For each Instance with at least one Item from item 2:
   - **patrons with holds**: the number of distinct patrons with a hold on the Instance that is neither set aside nor suspended, whatever its date (Koha counts these without the dates of item 1);
   - **Items available**: the number of Items from item 2;
   - **to pull**: the smaller of the two. An Instance with nothing to pull has no row;
   - **the first hold**: among the counted holds of the Instance, the one with the lowest queue position. The row shows its patron, the day it was placed and its pickup branch. When it asks for one Item, the row says that only that Item fills it. Its note, when it has one ([holds](holds.md), item 7a), shows below.
4. **The Items of a row.** Each Item from item 2 shows its barcode, branch, shelving location, collection, call number and copy number, sorted by branch, location and call number, so the person pulling walks the shelves in order.
5. **Order of the rows.** Rows follow the first Item of each row (item 4), then the title. The person can also ask for the order by title, then by shelf. Koha sorts the table in the browser; the set of rows and their numbers are the parity.
6. **Branch.** The page lists every branch, as Koha does without `IndependentBranches`. The staff can choose one branch: the list then keeps only the Items at that branch (item 4), and "Items available" and "to pull" count only those, so each branch prints what is on its own shelves. Rows without Items at that branch leave the list. An account that does not see the patrons of every branch is offered only the branches where it works, and the list opens at the branch it is at ([staff profiles](../operations/staff-profiles.md), item 42c).
7. **Screen.** The page is at `/equipe/circulacao/separar`, with the circulation permission, and listed on the Circulation hub page (interface §22 item 19). The patron's name links to the patron's record, which logs its opening ([patrons](patrons.md)). The page does not log the list, which shows only the first patron of each row, like the check-in screen shows the hold's patron to the staff.
8. **Printing.** The page prints the filter, the date, the rows and their Items, without the bar, the filter form or the links' colours, with each row kept on one page when it fits.
8a. **Pages.** The page shows 50 titles at a time and says which ("Titles 51 to 100 of 120"), also on paper, so a printed page is never taken for the whole list; the titles and Items to pull at the top are always those of the whole list. The filter, the order and the page are in the address, and a page past the end shows the last one, because pulling shortens the list. A list that fits on one page says nothing of pages.
8b. **The whole list.** "Show the whole list, to print" puts every title on one page (`pagina=todas`), because the person who walks the shelves takes one print and not one per page of the screen. It appears only when the list has more than one page.

8c. **Older holds.** A hold still in the queue from before the first day is not on the list, as in Koha, and the page says so: how many titles more have an Item on the shelf for such holds, with a link that shows the list from the day of the oldest one. With none, it says nothing.
9. **The other list.** Holds already set aside and waiting at their pickup branch are on a list of their own ([holds](holds.md), items 26 to 31), which the home's count of waiting holds opens. This list looks only at holds still in the queue.

10. **Not on the shelf** (evolution roadmap item W3-19; Koha: `cud-mark_as_lost` and `cud-mark_as_lost_and_notify` of `circ/pendingreserves.pl`). When the library's choice allows it (`circulation.holds.can_mark_holds_to_pull_as_lost`, from `CanMarkHoldsToPullAsLost`; no by default), each Item of the list may be said not to be on the shelf. A panel says first what it will do, and a button does it:
    1. The Item gets the lost status of `circulation.holds.update_item_when_lost_from_hold_list` (Koha: `UpdateItemWhenLostFromHoldList`), or 1, and leaves the list. Its open transfer, if any, is cancelled, as for any lost Item ([lost items](lost-items.md), item 4).
    2. When the first hold of the row asks for **any Item**, it stays in the queue, for another one. Koha offers nothing there.
    3. When it asks for **this Item only**, it is cancelled, as in Koha, because nothing else can fill it. With `allow_and_notify` the patron is told by the notice of a cancelled hold ([holds](holds.md), item 24), whose reason is that the Item was not found on the shelf. The page says whether the patron is told, and when not, that somebody has to.
    4. Other holds on the same Item only are left as they are, as in Koha: they stay on the [queues](holds.md), where the staff cancel them or wait for the Item to turn up.
    5. It is refused when the Item was lent, lost or withdrawn, or the hold set aside or ended, since the page was read. It needs the permission of the list, and shows in the History of the Item and, when a hold ends, of the hold and of the patron.

### One branch pulls for each hold

In a network the copies of a title stand at several branches, and the list above shows a hold to each of them, so two people may fetch a copy for the same patron. [ADR 0033](../../adr/0033-which-branch-pulls-a-hold.md) decided that a network may have **one branch** pull for each hold (evolution roadmap item R-04, exit class N2). Items 11 to 15 are the calculation, in `elzevir-domain::hold_designation`, and items 16 to 20 what the library does with it.

11. **A whole title at once.** The calculation reads the queue of an Instance in order, the Items of item 2 that the rules and the limits of transfer let each hold have, the order of the branches, those closed today and what was designated before. It answers, for each hold, one branch with the Item counted for it and what chose it, or why there is none. An Item counts for one hold only.
12. **The order**, for a hold for any Item:
    1. the branch designated before, while it still has a copy that serves: somebody may be at the shelf, and the row must not jump;
    2. the pickup branch;
    3. a branch where a copy that belongs to the pickup branch stands, so that the copy goes home;
    4. the other branches, in the order of the network. A branch missing from that order is asked last.

    Of the copies at the branch, it counts first one of the patron's branch, then one of the pickup branch. The row will list every copy that serves.
13. **The queue comes before what was designated.** When keeping the branches designated before would leave without a copy a hold that would otherwise have one, the title is answered afresh, as if nothing had been designated.
14. **A hold for one Item** takes it before the holds for any Item, when enough copies are left for the holds before it in the queue, as in Koha. Its branch is the one where the Item stands.
15. **No branch.** The answer tells three cases apart: no copy on a shelf serves the hold; every branch with one is closed today, when the network leaves closed branches out; and the copies go to the holds before it.
16. **The library chooses** who pulls ([policy choices](../operations/policy-choices.md), item 115): every branch with a copy, which is the list of items 1 to 6 and Koha's, or one branch for each hold. The first is the starting value, and a library of one branch sees no difference between them.
17. **What is kept.** Beside each hold in the queue: the branch, what chose it (item 12) and when, or why it has none (item 15). A branch that goes on being the one keeps the reason and the moment of when it was chosen. A hold set aside has its Item and loses the branch. The choice shows in the History of the hold.
18. **When it is calculated.** Any command that adds, changes or removes a hold, an Item, a loan or a transfer of a title with a hold in the queue leaves the effect `circ.designate_holds`, in its own transaction. The change is noted by the database and not by each command, so none is forgotten. The server answers within seconds, and reads every title again once an hour and when it starts, for what changes with no command on the title: a rule, a limit of transfer, a hold whose first day came. It writes only for a title where something moved.
19. **The list, where one branch pulls.** A title shows only the holds designated to the branches of the list: the Items are those of these branches that can fill a hold, "to pull" is one for each hold designated there, up to the Items, and the first hold is the first of them. The number of patrons stays that of the whole queue. The row says which branch pulls for its first hold, and why. A request for any edition shows on one edition only ([any edition](any-edition.md), item 9). A title with a hold not answered yet shows as where every branch pulls, so that no hold waits unseen. The counts of the home page and of the Circulation page follow the same rule.
19a. **The whole queue, where one branch pulls.** The list opens with the day of the oldest hold in the queue, and not 2 days before today (item 1): the hold is on the list of one branch alone, so a day the branch did not open the list would leave it where nobody looks. The counts of the home page, of the Circulation page and of the network's panel ([transfers](transfers.md), item 25) are then of the same holds.
20. **It never stops a desk.** Check-in and checkout go on as [holds](holds.md), items 13 to 17, say: any branch that reads an Item fills the first hold of the queue it can, designated there or not, and the title is answered again.
21. **The order of the network** (Koha: `StaticHoldsQueueWeight`). The page `/equipe/circulacao/ordem-de-separacao`, linked from Administration and with the circulation policy permission, gives each branch a place, and number 1 is asked first (`hold_pull_order`; `circ.set_pull_order`). It is a page and not a choice because its value is a list of the library's own branches. A branch without a number, or registered afterwards, is asked after the others, in the order of registration; in Koha a branch missing from the list is never asked, and its holds wait with nobody told. Two branches with the same number follow the order of the page. An order that names a branch twice or one not registered is refused whole. A new order decides from the next choice on: a hold a branch already pulls for stays there (item 12.1). The page says so when the order decides nothing, because every branch pulls or because the order is shuffled. The change shows in the History of each branch.
22. **Shuffled** (Koha: `RandomizeHoldsQueueWeight`, off; [policy choices](../operations/policy-choices.md), item 117). Each title has an order of its own, drawn from the numbers of the title and of the branch, so the work spreads among the branches. Koha draws again at each run of its queue; here the draw of a title never changes, so a second reading moves nothing.
23. **Closed today** (Koha: `HoldsQueueSkipClosed`, off; same item). A branch whose [calendar](calendar.md) is closed today is left out, also when it was the one designated, and a hold that only closed branches can send says so (item 15). The reading of the hour brings the branch back when it opens.
24. **Not found.** Where one branch pulls, each Item of the list may always be said not to be on the shelf, and this takes the place of item 10. The Item gets a mark, with who and when (`items_not_found`), and keeps its status: nobody loses a book by not finding it in one look. While it is marked it counts for no hold and leaves the list, and the title is answered again, so the hold goes on to another copy of the branch or to another branch. No hold is cancelled, not even one for that Item only. It is refused as in item 10.5, and shows in the History of the Item.
25. **The mark ends** when the barcode is read at a return, a checkout, a transfer or an inventory, at any branch, refused or not by what comes after; and when the Item becomes lost or withdrawn. An edit of the Item leaves it.
26. **The page of the Items not found**, `/equipe/circulacao/nao-encontrados`, is linked from the list of holds to pull and from Circulation, with the permission of that list and its rule of branches (item 6). It shows each Item marked, with the place where it should be, when it was looked for and by whom. A button says that it is there after all (`circ.item_found_again`), and a link opens the page where its status changes to lost. The two lists of this page are short and come whole, with their totals.
27. **The holds no branch can send** are on the same page, the oldest first: those with no copy on a shelf for them and none on loan, on its way or set aside, that would come back. The page says why: the copies left were not found; none is left to lend; or there is a copy, and the rules or a transfer limit keep it from the hold. A hold whose copies are on loan waits as any other and is not there, nor one that waits for a closed branch to open. The title opens its [queue](holds.md), for who may see it, where the hold is cancelled or changed. The page names no patron.
28. Marks made while one branch pulled count for nothing when the library goes back to every branch, whose list is Koha's; they stay on the page until one of the ends of item 25.
29. **From Koha.** The switch turns `StaticHoldsQueueWeight` into the order of item 21, by the codes of the branches. A branch missing from Koha's list is never asked there; here it is asked last, and the report of the switch names it, as it names a code no branch has. An order already set here is kept by a second run. Without the preference, the order starts as that of the branch registry. The choices of items 16, 22 and 23 come as the other [policy choices](../operations/policy-choices.md) do; Koha has none for item 16, so a library that came from Koha goes on with every branch pulling until it chooses. Koha's computed tables (`hold_fill_targets`, `tmp_holdsqueue`) do not come: the designation is calculated again.

**Compared with Koha.** `tools/koha-parity/holds_queue_branches.pl` asked `C4::HoldsQueue::MapItemsToHoldRequests` of the oracle for 600 titles with one to five Items and one to four holds over four fictional branches, inside a transaction that was undone. With nothing designated before, 534 answers name the same Item for every hold. In the other 66, the first hold that differs takes a copy already at its pickup branch, where Koha takes one that belongs to that branch and stands elsewhere. That is steps 2 and 3 of item 12, in the order the ADR decided: the patron waits for no transport, and the copy that is away goes home by a transfer of its own, if the network wants it back. It is [DEV-0048](../../known-deviations.md).

## 2. Edge cases

1. A hold asking for one Item that is on loan, while another Item of the Instance stands on the shelf: no row for that hold alone, because only the asked Item fills it (Koha's test `get_items_that_can_fill`, "Item level hold can only be filled by the specific item").
2. An Instance with a hold for any Item and a hold for one Item: the Items are all the Instance's available Items, counted once.
3. Two Items on the shelf and one patron: "to pull" is 1, "Items available" is 2.
4. One Item on the shelf and three patrons: "to pull" is 1.
5. A hold placed 3 days ago, with the default dates: not counted. With the first day moved back, it is.
6. A suspended hold: not counted, and its patron does not count among the patrons with holds.
7. A hold set aside (waiting or in transit): not counted, and its Item does not count (items 2.3 and 2.4).
8. A first day after the last day: the list is empty and says that the dates are swapped.
9. An Item whose policy refuses holds for every branch (`holdallowed` "not allowed" without branch or category): not counted. A default "not allowed" with "allowed" for one policy keeps only that policy's Items.
10. An Item said not to be on the shelf turns up later, at a check-in or in an inventory: it is found as any lost Item, and nobody was charged. A hold cancelled for it is not brought back.

## 3. Origin in Koha

- `circ/pendingreserves.pl` and `koha-tmpl/intranet-tmpl/prog/en/modules/circ/pendingreserves.tt`.
- `Koha::Holds::get_items_that_can_fill`, `Koha::Items::filter_by_for_hold`, `Koha::Item::Transfers::filter_by_current`.
- Tests: `t/db_dependent/Koha/Holds.t` (`get_items_that_can_fill`).

## 4. Parity

`exigida` for the set of rows and their numbers (items 1 to 3, without the branch of item 6). Evidence in part a (#379): `crates/elzevir-domain/src/holds_to_pull.rs` (each rule of items 1 to 3 and edge cases 1 to 9), `crates/elzevir-store/tests/holds_to_pull.rs` (the list read from the database) and `crates/elzevir/tests/holds_to_pull.rs` (the page, permission and printing).

Part b, on the oracle on 2026-12-03:

1. The database was backed up (`mysqldump`), and `tools/holds-recorder/pull-setup.sql` set up ten cases with the sample patron and two fictional patrons:
   - a hold for any Item;
   - three patrons for two Items;
   - a hold for an Item on loan, beside a hold placed 5 days before;
   - a suspended hold;
   - Items withdrawn and ordered;
   - a waiting hold beside a queued one;
   - a hold for one Item on the shelf;
   - an item type refused by `holdallowed` for every branch;
   - a damaged Item;
   - a hold placed for the next day.
2. `tools/holds-recorder/pull.py` recorded Koha's own page `circ/pendingreserves.pl` for the default days (the day of the recording and the two before it) and for wider days (from ten days before): `scenarios/circulacao/holds-to-pull-default.koha.json` and `holds-to-pull-wide.koha.json`. Then the backup was restored.
3. `elzevir switch-from-koha` brought the prepared dump into a new data directory, and `elzevir pull-koha` compared the Elzevir's list in Koha's keys: biblionumber, to pull, available, patrons, `borrowernumber` and day of the first hold, and pickup branch. The default days gave **5 of 5** records the same, and the wider days **6 of 6**.
4. On 2026-12-19, after the reference moved to Koha 26.05.06, the same state was set up again on the oracle with `pull-setup.sql` (through `koha-mysql`, undone row by row afterwards) and both files were recorded again, for 2026-12-17 to 2026-12-19 and from 2026-12-09. Koha answered the same rows with the same numbers; only the days, the `reserve_id` values and the `borrowernumber` of a fictional patron differ. Step 3 was not run again, because the prepared dump does not leave the oracle; its result stands on Koha's unchanged answer.

These cases include Koha's quirk of a first hold for an Item on loan, which the Elzevir shows as Koha does.

Open transfers were left out of the proof: the switch does not bring `branchtransfers` yet. The transfers come with task 7.9, which will add that case.

## 5. Deviations and choices

- **Columns.** Koha shows 17 columns, each a list of values (libraries, barcodes, call numbers, copy numbers, enumerations, item types, locations, collections). The Elzevir shows each Item on its own line with its branch, location, call number and barcode, which is what the person at the shelf reads together. Item types are not shown: in the Elzevir they are circulation policies, which do not help find an Item.
- **Branch filter.** Koha filters a column in the browser and keeps every value of the row. The Elzevir filters on the server and counts only the chosen branch's Items (item 6).
- **An Item not on the shelf** (item 10). Koha changes any field of the Item that `UpdateItemWhenLostFromHoldList` names; here only the lost status changes, and the switch brings nothing of a list that names other fields, which its report says. With an empty list Koha cancels the hold and leaves the Item as it was, so it comes back to the list at the next hold; here it gets status 1. Koha also sends a transfer home to an Item it has just marked lost; here there is none.
- **Hold groups** are not shown: the Elzevir has none.
- **Item types not for loan** (Koha: `itemtypes.notforloan`) do not exist in the Elzevir: an Item is not for loan by its own status.

## 6. Out of this version

- Cancelling a hold from the list with a reason (task 7.7) and marking an Item lost from it (`CanMarkHoldsToPullAsLost`, off by default in Koha).
- `IndependentBranches` (`only_my_library`), recalls, item groups and hold groups, which the Elzevir does not have.
- Changing the default first and last days in `elzevir.toml`.

## 7. Acceptance criteria of the screen

1. With realistic data (titles of 80 characters, 5 Items in a row, 3 branches), at 1280 px and at 390 px wide, in light and dark: no horizontal scroll of the page, no text cut off, the numbers to pull stand out in each row, and the Items read as a list under the title.
2. The filter is one line on a computer and wraps on a phone, with labels on each field.
3. Empty list, swapped dates and a branch without rows each say so in one sentence, without a table.
4. The print preview fits A4 portrait without the bar or the form, and shows the dates and branch of the list.
5. Every text goes through Fluent, in English and pt-BR.
