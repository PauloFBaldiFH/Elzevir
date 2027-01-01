# Holding any edition of a Work (v0)

> Status: v0, item `W4-13` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). It follows [ADR 0034](../../adr/0034-holding-any-edition-of-a-work.md). Based on: [holds](holds.md), [holds to pull](holds-to-pull.md), [search and record](../opac/search-and-record.md), [patron account](../opac/patron-account.md) and [API](../opac/api.md). Based on Koha 26.05.06.

Someone wants to read a novel, and any edition will do. The library has the 2005 edition, with a queue of six, and the 2019 one, with a queue of one. With an ordinary hold, the person has to find the other edition, compare the queues and bet on one. With "any edition", they ask once and get the first copy that comes free.

## 1. The request

1. **The choice.** `circulation.holds.any_edition` starts off, in a new library and on an update: it changes what a queue means for whoever is in it. While it is off, nothing of this shows. Requests made while it was on keep their course after it is turned off. With `opac.account.hold_requests` off ([patron account](../opac/patron-account.md), item 23d) patrons make no request either, and the desk still does.
2. **Which editions serve.** The Instances of the same Work that the patron sees in the OPAC, with at least one Item that the patron may hold by the rules of an ordinary hold ([holds](holds.md), items 3 to 5). The page says how many serve, and which of the ones the patron sees are left out and why.
   - A translation and an adaptation are other Works. They are not part of the request.
   - A Work with a serial among its editions is not offered: each issue is a different thing to read.
   - Neither is a Work with an edition in volumes or in parts: "any" would bring volume 2 to whoever wants volume 1. An edition is in parts when its title names a part (`bf:partNumber`, `bf:partName`) or one of its Items has an enumeration.
   - With fewer than two editions that serve, there is no such request: one edition is an ordinary hold.
3. **What it is.** One request, with one record-level hold in the queue of each edition that serves. Each hold goes to the end of its queue and passes nobody. No Item is chosen, and one pickup branch holds for all of them.
4. **Refusals** come before anything is written: the choice is off, the Work does not take it (item 2), or a rule of an ordinary hold refuses the patron. The request is placed whole or not at all.
   - The days and the note of an ordinary hold ([holds](holds.md), items 3b, 7a and 9a) are asked and refused the same way, and belong to the whole request: every edition has them, one that joins later too.
5. **A hold the patron already has** on one of the editions leaves that edition out of the request, by the rule of holds for each record. A patron does not have two requests for one Work: the second finds every edition taken.
   - **5a. One fee.** Where the library charges for holds ([hold fees](hold-fees.md)), a request has one fee, as it is one hold for the patron. Its editions count as one title: the fee is chosen, as the library says, among the Items of all of them that may answer it, and "in the queue" charges only when every Item of every edition is on loan and another patron has a hold on one of them. An edition that joins later costs nothing, and leaving one out of the request does not change its fee. The page of the request says the fee before it is placed. Collected with the loan, the fee is the one of the Item lent, as for any hold. Koha charges each hold of a group.
   - **5b. Or the fee of each edition.** `circulation.holds.any_edition_fee_each` starts off (Paulo, 2026-12-25). On, each edition is charged as an ordinary hold on it would be, as in Koha, each with its own line in the account, and the patron is told the sum. An edition left out of the request is not charged. Collected with the loan, nothing changes: only the edition lent is charged.

## 2. While it waits

6. **It counts as one** in every limit that counts holds: the total, the holds of a day, the holds the rule allows, and the holds for each patron category.
7. **The first one wins.** When an Item is set aside for one of the holds, waiting or in transit, the others are passed over: no Item answers them, they do not stop a renewal, and the list of holds to pull does not count them. They keep their positions. If the hold set aside goes back to the queue, they count again.
8. **Two desks at once.** Each sets aside an Item of a different edition for the same request. The first one written is the request's; the second is refused, and its Item answers the next hold of its own queue.
9. **It is pulled once.** The list of holds to pull shows the request on one edition only, among those with an Item on the shelf: the one with fewest people ahead, then the most recent edition, then the one cataloged last. The edition is chosen before the filter by branch, so two branches that print their own lists do not bring two editions. Where one branch pulls for each hold ([holds to pull](holds-to-pull.md), items 16 to 20), an edition that no branch can send is not chosen, and the branch that pulls is the one designated for the edition that is.
10. **It follows the Work.** An edition cataloged later joins at the end of its own queue, if it serves. An edition moved to another Work leaves the request, unless it is the one set aside. When two Works are merged, their requests follow, and two requests of one patron become one, with the older day and its pickup branch. An Item already set aside or on its way for the newer one keeps the branch it is at or goes to. This is done by an hourly run of the server (`circ.follow_requests`), not by the cataloging command: until it runs, the request stands as it was. An edition that joins is checked by the rules of an ordinary hold, without counting the request against itself. An edition that the patron took out does not come back by itself.
11. **Suspending** suspends the request, and resuming resumes it: a patron who travels wants no edition meanwhile.
12. **The pickup branch** is the request's. Changing it changes it for every edition, and is refused when one of them may not be picked up there: the page offers only the branches that serve every edition.

## 3. How it ends

13. **Met.** When the patron borrows an Item of any edition of the request, set aside or not, that hold is met and the others end with it.
14. **Cancelled.** Cancelling, by the patron or the staff, cancels the request. So does its last day in the queue, which counts only while no edition is set aside, and the end of the pickup period: the patron did not come, and bringing them another edition the next day would occupy a second copy. The patron, or the staff, may take one edition out instead. A request left with one edition is an ordinary hold from then on.
15. **History.** The request ends as one line, with the edition that met it. The other holds do not appear as cancelled, neither to the patron nor in the counts of cancelled holds, where they would say something that did not happen.

## 4. Koha's hold groups

16. Koha has no Work, and has a neighbor of this: with `DisplayAddHoldGroups`, off by default, the staff join a patron's holds in a group by hand. The switch brings each group as a request without a Work, whatever its titles, and it behaves by items 6 to 9 and 11 to 15. It does not follow any Work (item 10). Only the active `reserve_id` numbers belonging to that group and patron may join, after all holds have been written. With at least two but fewer than all members, report a partial group. With fewer than two, report an unformed group and leave any surviving hold independent. A second run recognizes an existing request and can add missing members.
17. Making a group of any titles by hand stays postponed, as in the triage of preferences.

## 5. On the OPAC and in the API

18. **The offer.** The hold form of a record ([patron account](../opac/patron-account.md), item 21) says how many editions of the Work serve, and opens `/conta/reservar/{id}/qualquer-edicao`. It is not on the record page, which is kept in memory for every visitor: which editions serve depends on the patron. The offer shows only when the patron may place the request now.
19. **The page** lists the editions that serve, each with its date and how many people wait for it, and those left out, each with why. It offers the branches where the most editions may be picked up, the patron's own chosen when it is among them, and asks for the days and the note as the hold form does. While the library chooses the pickup branch ([holds](holds.md), item 5a), the page has no list of branches and says the patron's own. When the Work does not take a request, the page says why and offers no form.
20. **The account** shows the request as one row, with the place in each queue and a button to take one edition out. From the moment an Item is set aside, the row is that of the edition that came.
21. **The API** does the same ([API](../opac/api.md), item 16c).

## 6. At the desk

22. **Placing.** In the hold form of the patron record, "any edition of the work of this item" stands beside "any item of the record" and "this item" while the library takes these requests. It asks for the barcode of any Item of any edition.
23. **The list** on the patron record keeps one line for each hold of the request, because each has its queue and its history, and each says that any of so many editions meets it. The number of holds in the title counts the request once. Cancelling any of the lines cancels the request, and the button says so; another takes that edition out. While one edition is set aside, the other lines say that another edition came.
24. **Choosing by material.** The page of the OPAC has a checkbox for each edition that serves, all marked, with its material: a patron who does not want the audiobook unmarks it, as Koha's `AllowHoldItemTypeSelection` lets them choose one item type. An edition left unmarked stays out like one taken out (item 14). At least two must stay marked.

## 7. Origin in Koha

- `Koha::HoldGroup` (`skip_non_target_holds_query`), `Koha::Hold` (`set_as_hold_group_target`, `remove_as_hold_group_target`, `fill`, `cleanup_hold_group`), `Koha::Holds::count_holds`, `C4::Reserves::CanItemBeReserved` and `_Findgroupreserve`.

## 8. Parity

What a request shares with a hold group is proven on the oracle: `tools/koha-parity/hold_groups.pl`, run inside a transaction that it undoes, recorded `crates/elzevir-domain/tests/data/koha-hold-groups-oracle.tsv`, which `crates/elzevir-domain/tests/hold_groups.rs` replays.

| Step | Koha | Here |
|---|---|---|
| Limits | A group counts as one in the total, in the day and in the holds allowed | The same (item 6) |
| One is set aside | The others are passed over and keep their positions | The same (item 7) |
| It goes back to the queue | The others count again | The same (item 7) |
| It is lent, or another title of the group is | The others are cancelled | They end with the request (items 13 and 15) |
| One is cancelled, set aside or not | The others go on | The whole request ends (item 14) |

The last two rows, and following the Work by itself (item 10), are deviations that ADR 0034 decided. They are deviation [DEV-0046](../../known-deviations.md).

The recorded scenarios of the queue do not change: a hold of a request is, in its queue, a hold like the others.
