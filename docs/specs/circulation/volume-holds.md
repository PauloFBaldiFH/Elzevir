# Holding one volume of a title (v0)

> Status: evolution card `W7-14` ([study of the modules](../../architecture/koha-modules-study.md)). Based on [holds](holds.md), [holds to pull](holds-to-pull.md), [holding any edition](any-edition.md) and [patron account](../opac/patron-account.md). Based on Koha 26.05.06.

A work comes in three volumes, all under one description, with two copies of each. A patron read the first and wants the second. A hold on "any copy" may bring the first again; a hold on one copy waits for that copy alone, while the other one of the same volume sits on the shelf. A hold on **the volume** is answered by any copy of it.

## 1. The volume

1. **What it is.** The volume of an Item is what its description already says (`bf:enumerationAndChronology`): its enumeration, or else its designation as written. Two Items of one Instance are of the same volume when the two texts are the same, whatever the capitals and the spaces. Nothing else is created: Koha has a group of Items for this (`item_groups`), made and named by hand.
2. **When it is offered.** An Instance has volumes to ask for when its Items have two different ones at least, or one Item says its volume and another does not. Koha asks for the preferences `EnableItemGroups` and `EnableItemGroupHolds`; here the library chooses `circulation.holds.hold_by_volume`, off as in Koha.
3. **An Instance of its own** for each volume, the other way of describing them ([parts and host](../catalog/parts-and-host.md)), needs none of this: a hold on it is already of that volume.

## 2. Placing the hold

4. **The third way.** Beside "this Item" and "any Item of the title", the staff and the patron choose one of the volumes that has an Item they may hold. In a title in volumes the page starts with no choice made, and says why: "any" may bring a volume already read. Several titles held at once leave one in volumes on the page, to be held by itself, and the one press that holds a suggested title opens its form instead.
5. **The rules** are those of a hold on the title ([holds](holds.md), items 3 to 5), read over the Items of the volume alone: the hold is allowed when one of them may be held, and its pickup branches and its fee are worked out from them.
6. **The limits count it as a hold on the title.** With one hold for each title, a second volume is refused (Koha: `tooManyHoldsForThisRecord`); a library that lends works in volumes raises `holds_per_record`.
7. **A volume no Item has**, because it changed since the page was shown, is refused, and the page shows the volumes there are.

## 3. The queue

8. **One queue.** The hold goes to the end of the queue of its Instance, with the others. Its number counts everyone before it, of any volume, as in Koha.
9. **Who answers it.** Only an Item of its volume (Koha: `C4::Reserves::_Findgroupreserve`, `CheckReserves`). An Item goes to the first hold of the queue that it may fill: one of its volume, one of any, or one of that Item. A hold for another volume is passed over and keeps its place.
10. **The list of holds to pull**, the choice of the branch that pulls, the holds that nothing on the shelf can answer, and whether the other copies are enough for a renewal all follow item 9.
11. **The volume that is gone.** When no Item of the Instance is of the volume any more, because the last one was deleted or moved to another title, any Item answers the hold, as in Koha, where it loses its group and becomes a hold on the title. When an Item of the volume comes back, the hold is of the volume again. The queue of the title says so in the row of the hold, for somebody to ask the patron.
12. **The volume that is renamed.** When the text of the last Item with the old name changes, the holds follow the new name (Koha: a group renamed keeps its holds).
13. **At the checkout** the hold of the borrower is filled as any hold on the title ([holds](holds.md), item 17): the one the Item answers, or else the first the patron has on the Instance, also when it is of another volume. Koha does the same: who holds volume 1 and borrows volume 2 has the hold filled.
14. **Two titles merged**, a hold moved, suspended, changed or set aside: as any hold, keeping its volume. The hold goes with its volume in [holding any edition](any-edition.md) nowhere: a title in volumes has no such request (item 2 there).

## 4. Where it shows

15. The volume is said wherever the hold is: on the patron record, in the queue of the title, in the list to pull, on the slip, in the patron's account, in the API (`volume`), among the holds that ended and in the reports.

## 5. Origin in Koha

- `Koha::Biblio::ItemGroup`, `Koha::Biblio::ItemGroup::Item`, `C4::Reserves` (`CheckReserves`, `_Findgroupreserve`, `AddReserve` with `item_group_id`), `reserve/request.pl`, `opac/opac-reserve.pl`. Preferences `EnableItemGroups` and `EnableItemGroupHolds`.

## 6. Parity

`exigida` for the queue. `koha-volume-holds-oracle.tsv`, recorded on Koha 26.05.06 by `tools/koha-parity/volume_holds.pl`: who answers each hold, the group and the last Item deleted, the limits, and the checkout.

## 7. From Koha

16. **The groups** of a Koha with `EnableItemGroups` on: each Item says the name of its group as its enumeration, which is the volume of item 1. What Koha had in the Item (`enumchron`) stays beside it as the designation as written, and goes out in the same place of the MARC record. An Item that says the same already is left as it is, and so is one with an enumeration of its own, from the holdings of its record: the report names it. A group with no name says nothing of its Items. Two groups of one title with the same name are one volume. With the preference off none comes.
17. **A hold on a group** asks for the volume, when some Item of the title says it after item 16, in the queue or set aside. Otherwise it is a hold on the title, as Koha makes of one whose group is gone. A hold that ended keeps no volume.
18. **The report of the switch** counts both, and says to turn on the choice of item 2 when Koha had `EnableItemGroupHolds` on. The holds that came are answered by volume whatever the choice, which says only whether new ones may be placed.

The order of the groups (`display_order`) does not come: the volumes follow their numbers.
