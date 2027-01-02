# Merging duplicate records (v0)

> Status: v0, evolution roadmap item `W3-04`, in five slices: Instances, the hold queue and the undoing; Works and Hubs; the comparison and the `M` key; the addresses of what was absorbed; possible duplicates and the undoing of an authority merge. This text covers all but the undoing of an authority merge. Governed by [ADR 0026](../../adr/0026-undoing-catalog-changes-and-merging-records.md), decisions 1 to 3 and 7 to 12. Basis: the [interaction specification](../../UI_BIBFRAME_INTERACTION_SPEC.md), §7; [deleting and the bin](record-bin.md); [undoing the last change](undo.md); [moving](moving.md); [holds](../circulation/holds.md). Criterion: **no reference is left to the absorbed record, nothing it said is lost in silence, and the merge is undone whole or refused with what stands in the way.**

## 1. The command

1. **`catalog.merge_instances`** names the Instance that stays (**kept**) and the one that goes (**absorbed**), each with the version the person read, and asks for `merge_records` (item 18). It is one transaction. Another version of either refuses it as any stale edit.
2. **Description: union.** The kept Instance ends with everything the two said:

    | Part | What it becomes |
    |---|---|
    | Title, edition, place, publisher, date, extent, series; whether the OPAC hides it | One value. Only one of the two has it: that one. Both have it, and equal: it. Both have it, and different: the person decides (item 3) |
    | Contributors of the edition alone | As the contributions of a Work, above ([authorities](authorities.md), item 96) |
    | Places of publication linked to their authorities | Those of both, each place once ([authorities](authorities.md), item 100) |
    | Identifiers, notes, classes, statements | The kept one's, in their order, then those of the absorbed one that it does not have yet |

    The administrative metadata (`bf:adminMetadata`) is of the record, not of the resource, so the kept one keeps its own and takes none: with two, its control number would be ambiguous. The kept one also keeps its source record and its original record. Those of the absorbed one wait in the bin with it.
3. **Decisions.** The command carries one answer for each part in conflict, "the kept one's" or "the absorbed one's". A conflict without an answer refuses the merge and names every part that waits for one. No answer is assumed.
4. **The Work left empty.** When the absorbed Instance was the last of its Work, the command says what happens to that Work and its Hub, as a deletion does ([record-bin.md](record-bin.md), item 26). Without the answer it is refused. A Work that something else names cannot go.

## 2. What moves

5. Every reference to the absorbed Instance goes to the kept one:

    | What | How |
    |---|---|
    | Items | They move with everything that names them: loans, item-level holds, transfers, labels, statuses, order and serial links. An Item keeps its number, barcode and state |
    | Holds on the record | They move, and the queue is ordered again (item 6) |
    | Subscriptions, order lines (cancelled ones too), purchase suggestions, titles of gifts and exchanges, requests for the copy of an article | They move |
    | Lists | Each place moves. In a list that has both, the kept one's place stays and the other goes with the absorbed record |
    | Covers | They go after the covers of the kept one. A cover link moves when the kept one has neither cover nor link |
    | The deposit in the repository | It moves with its files and its identifier |
    | Statements of other entities that name it | They name the kept one, without repeating a statement that already did. Those entities get a new version |
    | Host and part entries (`773`, `774`) that name its control number | They lead to the kept one, now and whenever they are resolved again: the entry keeps the number its record says |
    | Linking entries (`760` to `787`) that name its control number | They are read on both sides of the kept one ([linking entries](linking-entries.md), item 13); the entry keeps the number its record says |
    | Match keys and origins of import, and the numbers it had in other systems | The kept one gains them, so importing the duplicate again finds the record that stayed |

    What is history stays with the number it had: ended holds, returned loans, transfers, notices and the audit log. An Item that was already in the bin and is restored later comes back to the kept record.
6. **The hold queue** is ordered by the date each hold was placed, and by the order of placing on the same date. A hold waiting for pickup or in transit keeps its state and stays out of the count. A suspended hold, one for an Item and one the staff had moved are ordered as the others. A patron with a hold on both records keeps both, each with its own place ([DEV-0017](../../known-deviations.md#dev-0017-merging-two-records-keeps-the-place-of-a-patron-who-had-a-hold-on-both)). When no hold moves, the queue stays as it is ([DEV-0018](../../known-deviations.md#dev-0018-merging-a-record-without-holds-leaves-the-queue-of-the-other-as-the-staff-arranged-it)). Koha: `C4::Reserves::MergeHolds`, called by `Koha::Biblio::merge_with`; its queue after 14 merges is recorded in `crates/elzevir-store/tests/record_bin/koha-merge-holds.tsv` by `tools/koha-parity/merge_holds.pl`.
7. A schema test lists every table that refers to an Instance and fails when the merge does not say what it does with one.

## 3. What refuses

8. The two are the same record, or one is not in the catalog.
9. One is the host or a part of the other, at any distance, or one names the other in a statement: the record that stayed would refer to itself. The person removes that relation first.
10. Both have a deposit in the repository, which has one for each record.
11. A conflict or an emptied Work without an answer (items 3 and 4).

## 4. What is kept to undo it

12. Each merge is a **batch**: a row in `operation_batches`, the common register of operations that are undone as a whole (ADR 0026, decision 10), which the change of many patrons uses too. It has the number, the domain `records`, which record went into which, who merged and when, and who undid it and when. It holds no image, and nothing of a patron.
13. `record_merges` says which record was absorbed by which, in which batch and by which command of `audit_log`, and holds the **manifest**: the image of the kept record before and after, the number of each row that moved, the hold queue of the two records as it was, and each other entity whose statements changed, before and after. Holds are named by number only. The absorbed record is in the bin ([record-bin.md](record-bin.md)) with the merge as its deletion, and leaves the bin only by undoing the merge: `catalog.restore` and `catalog.restore_deletion` refuse it and say into which record it went. The bin also keeps whether the public saw it before its Items left, by its own flag or by the rules of [OPAC visibility](opac-visibility.md).
14. Deleting for good what the merge put in the bin ([record-bin.md](record-bin.md), section 7) removes the manifest. The merge can no longer be undone, and what was absorbed still leads to the record that stayed.

## 5. Undoing

15. **`catalog.undo_merge`** names the batch and asks for `merge_records`, whoever merged. It is whole or refused. The absorbed record comes back under its number, with its Work and Hub if they went. Each row that moved goes back. The kept record gets back the parts the merge changed, and only those. The two hold queues have again the order they had, each followed by the holds placed since. A hold placed since for one Item goes with its Item. What no longer fits is told, as a restoration tells it. Both records get a new version.
16. **It does not depend on circulation.** An Item goes back with the loan, the transfer or the status it has now. A hold that ended since stays ended. A row that no longer exists, such as a place in a list that was removed or a subscription that was deleted, has nothing to go back.
17. **What stands in the way**, all listed at once:
    - a part of the kept record that the merge changed and that changed since;
    - the kept record is gone, or was itself absorbed: that merge is undone first;
    - an Item, a subscription, an order line, a suggestion, a title of a gift or the deposit that is now with a third record, or an Item in the bin;
    - a hold that waits for pickup or is in transit with an Item of the other record;
    - another entity whose changed statements changed since;
    - the merge was undone already, or its manifest was deleted for good.

## 6. Permission and History

18. `merge_records` is a permission of its own ([staff profiles](../operations/staff-profiles.md), item 43i). The work did not exist, so nobody gets it from a migration. The switch from Koha gives it with `editcatalogue.edit_catalogue`, which is what Koha asks for.
19. The merge and its undoing are in the History of both records, of the Work of the absorbed one, of each Item that moved, and of each record whose statements changed.

## 7. Works and Hubs

20. **`catalog.merge_works`** joins two Works, and follows sections 1 to 6 but for what this section says. The union of the description:

    | Part | What it becomes |
    |---|---|
    | Title, Hub, classification with its scheme, summary, audience | One value, as in item 2: with two different ones, the person decides |
    | Who the main entry is | One: with two different agents, the person decides, and the other stays as an added entry. A Work without a main entry takes the other's |
    | Contributions | The kept one's, then those of the absorbed one that it does not have. A contribution of an agent without a role adds nothing to one of the same agent with a role, which stays |
    | Languages, subjects, relations to other Works, classes, statements | The kept one's, in their order, then those of the absorbed one that it does not have. The links to an authority file of a subject or a contribution both have are added up |

21. What names the absorbed Work goes to the kept one:

    | What | How |
    |---|---|
    | Its Instances | They move, with everything that is theirs. Two Instances of the same edition stay two: merging them is another act |
    | Relations of other Works, statements of other entities | They name the kept one, each once. Those entities get a new version |
    | Saved lists | The place goes to the family of the kept one. In a list that has both, the kept one's place stays. A Work that enters a Hub takes its places to the family of the Hub |

22. **The Hub left empty.** The two Works end in one Hub at most. When the other Hub has no Work left, the command says what happens to it, as in item 4: it stays, or it goes to the bin with the merge. A Hub that something else names cannot go.
23. **`catalog.merge_hubs`** joins two Hubs. With two different titles the person decides; classes and statements add up. The Works move, with their Instances; statements and places in saved lists follow item 21. Every Work and Instance of the Hub gets a new version, because the screens and the OPAC show the Hub with them.
24. **What refuses**, besides the version, the answers and the permission: the two are the same block, or one relates to the other or names it in a statement.
25. **The bin.** An Instance that was in the bin and comes back goes to the Work that stayed, a Work goes to the Hub that stayed, and a relation or a statement that named what was absorbed names what stayed. When the merge is undone later, they stay where they came back to.
26. **Undoing** is `catalog.undo_merge`. The manifest holds the image of the kept block before and after, the number of each Instance or Work that moved, the relations of other Works and the statements of other entities before and after, and the places in saved lists. What stands in the way, besides item 17: the kept Work is in another Hub than the merge left it in; an Instance or a Work that moved is now in a third block or in the bin; the relations of another Work that the merge changed have changed since.

## 8. The comparison

27. **"Merge…"** is on each Hub, Work and Instance of the canvas, for whoever has `merge_records`. It opens a dialog about the block that **goes**. The person finds the one that **stays**, of the same level, by title, author, ISBN or barcode; a Hub is found by one of its Works. "Swap" keeps the two and turns the direction.
28. **Side by side.** Once the two are chosen, the dialog shows, in this order:
    - *Choose what stays*: each part in conflict (items 2, 20 and 23), with both values and none marked. "Use everything from the block that stays" answers them all in one act, and any answer can then be changed. Two Hubs with one title are told apart by their number;
    - *The block that stays gains*: what the union adds to it, property by property, or that it gains nothing;
    - *What moves*: how many Items, Instances or Works, holds, subscriptions, order lines, suggestions, places in lists, covers and deposits move, and how many other descriptions will name the one that stays;
    - the question about the block left empty above (items 4 and 22), when there is one;
    - every property of the two, side by side, folded until asked for.
29. The two sides use the names of the form of each block, and the values are said as the catalog says them: a code by its name, another block by its title.
30. **The queue** is said when a hold moves: the order it will have, each place by the record it comes from, up to 12 places and the number of the rest. Never who waits: the catalog's HTML has no patron data.
31. **"Merge" waits for every answer**, and the focus starts on "Cancel", so the `Enter` that opened the dialog never merges. What is known to refuse the merge before any answer (items 9 and 10, or more than one record holds) shows in place of the choices, and nothing is offered.
32. **A refusal draws the dialog again**, with the reason, the two as they are now, and the answers about the description already given. Another version of one of them is said as somebody's change. After the merge the dialog says what moved, what went to the bin for being left empty, and links to the block that stayed.

33. **`M` and dragging** (interaction specification, §7.1) open the same dialog with the other block already chosen. `M` on a Hub, a Work or an Instance goes with the arrows through the others of its level on the screen, and `Enter` opens the comparison. On an Instance the Works come after the other Instances: choosing one moves the Instance ([moving.md](moving.md), item 23), and a line says at each step which of the two it is. With no other block on the screen, `M` opens the dialog where the other is looked for.
34. A Hub, a Work or an Instance is dragged by its top bar. A drop on another of its level merges, and a drop of an Instance on a Work moves it; the line says which while the block is over it. A drop writes nothing: it only opens the decision. Without `merge_records` only what moves is offered.

## 9. Undoing on the screen

35. **Where it is offered.** The answer to a merge says where to undo it in the same header as any save ([undo.md](undo.md), item 24), so the catalog's notice offers "Undo" and `Ctrl+Z`. Afterwards every merge that still stands has "Undo…" in the History of the block that stayed, not only the last one: merges into one record are undone in any order that nothing stands in the way of.
36. **One address.** `/equipe/acervo/desfazer/{entry}` undoes a save or a merge, by the entry of the log. A merge asks for `merge_records`, whoever did it, and a save for `cataloguing`: without the permission of what the entry is, the page is refused.
37. **The page of a merge** says who merged and when, which block comes back to the catalog, how many of each thing return to it, and that the merge goes back whole or not at all, while what happened to the Items since stays. "Undo" has the focus.
38. **The answer** says which block is back, how many Items, Instances or Works came with it, which blocks above it are back, and what no longer fits. When something stands in the way (item 17) nothing is written, the status is 409, and there is a line for each thing: which it is, what happened to it, and what to do first. At most twenty, and the number of the rest.

## 10. The old addresses

39. **One number leads to the other.** The OPAC's addresses of a record that was merged into another (`/record/{id}`, its export and its serial issues) answer **301** with the same address of the one that stayed, and `GET /api/v1/instances/{id}` does too, with `merged` in its body ([API](../opac/api.md), items 3 and 7). A record merged into one that was merged later leads straight to the last.
40. **What the one that stayed became.** Hidden from the OPAC, by its own flag or by a rule, the answer is 404: its number is not told, except to a patron of a category that sees what the rules hide ([OPAC visibility](opac-visibility.md), item 26), who is led to it. Withdrawn, it is 410, as its own address ([record-bin.md](record-bin.md), item 57). The merge undone, each number has its page again. Nothing stores the answer (`Cache-Control: no-store`), because browsers keep a 301 for good.
41. **Koha's addresses** of the two, `opac-detail.pl?biblionumber=…` ([advanced-search.md](advanced-search.md), item 52), lead to the one that stayed: the merge gives it the numbers the other had in Koha, so printed codes and bookmarks go on working.
42. A hold, by the form or by the API, and a purchase suggestion that name the merged record are about the one that stayed, so a page open since before the merge still works.
43. **Protocols.** OAI-PMH tells the merged record as `deleted`, and the one that stayed as changed ([OAI-PMH](../opac/oai-pmh.md), item 8). After the undoing both are changed. SRU and Z39.50 send only the one that stayed, also for a search by the barcode of an Item that was the other's.

## 11. Possible duplicates

44. **What is listed.** Two Instances are possibly one when they share a match key of the import: the normalized ISBN or ISSN ([record-matching.md](record-matching.md), items 3 and 4). There is no other criterion: what the import would take for the same record is what the list says is one. The `999 $c` of Koha is left out, because two Kohas number their records apart and the same number says nothing.
45. **Groups.** Instances linked by one key or by several, even through a third, are one group. A part whose key is also its host's does not count by it (`773`, `774`): a chapter carries the ISBN of its book, and merging a part with its host is refused (item 9).
46. **"Not the same"** takes an Instance apart from every other of its group (`catalog.tell_records_apart`), and two that are apart no longer link by their keys. Volumes of a set that carry the ISBN of the set are the common case. It asks for `merge_records`, is in the History of each Instance named, names at most 64, and changes neither the records nor their versions.
47. **It can be taken back.** The view "Told apart" lists the pairs, the last ones first, each with "List again" (`catalog.tell_records_apart` with the pairs to join). A cataloger who told the wrong one apart has no other way to it.
48. **After a merge or a deletion.** What was said of an absorbed Instance holds for the one that stayed, for as long as the merge stands. It is read through the merge, never copied, so undoing the merge gives each its own again. An Instance in the bin is not listed; restored, it is again, with what was said of it.
49. **The page** `/equipe/acervo/duplicados`, a work list of the Catalog hub, needs `merge_records`. Groups come with the ones of most Items first, 50 a page, with the total. Each says the number that is shared, and each Instance its title, main name, place in the catalog, date, publisher, how many Items it has and its number. The one of most Items comes first and is marked, and the others have "Merge…", which opens the comparison (section 8) with it chosen as the one that stays; "Swap" turns them.
50. **A number on many records** is a wrong number rather than many duplicates. A group shows its first 20 Instances and says how many more there are. Over 64, "Not the same" is not offered and the page says to correct the number in the records.
51. **On the hub.** The "Pending" section of the Catalog hub has a line with the number of groups, from the same reading (interaction spec, §22 item 19). The answer is kept in memory until the next command that is not of the circulation desk, as for authorities ([authority-merge.md](authority-merge.md), item 48).

## 12. Source in Koha

`Koha::Biblio::merge_with`, `Koha::Items::move_to_biblio`, `C4::Reserves::MergeHolds`, `cataloguing/merge.pl`. Koha has one level only, the record, so the merge of Works and Hubs has no source there. In its merge the person chooses the MARC of the result field by field, and nothing is undone. The order of the queue is a parity area (item 6). The rest is an improvement.

## 13. Out of scope

- Merging records of different levels, and more than two at a time: a second merge into the same record does it.
- The undoing of an authority merge, which keeps what it needs under the same register of batches: [authority-merge.md](authority-merge.md), items 55 to 64.
- Possible duplicates by title and author, which only the creation of a record looks for ([record-creation.md](record-creation.md), item 31): two editions of a work share both.
- Possible duplicates among Works and Hubs. Merging the Instances says what happens to the Work left empty (item 4), and `M` merges the rest.

Tests: `crates/elzevir-app/src/record_merge/mod.rs`, `crates/elzevir-store/tests/record_bin/merge*.rs` (`merge_whole.rs` declares what happens to every table that names an Instance, `merge_titles.rs` has the Works and the Hubs, and `merge_preview.rs` compares what the dialog counts with what the merge moves), `crates/elzevir-web/tests/staff_catalog/merging_blocks.rs`, `crates/elzevir/tests/item_history/merge_pages.rs`, `crates/elzevir/tests/item_history/merged_addresses.rs`, `crates/elzevir/tests/oai.rs`, `crates/elzevir/tests/sru.rs`, `crates/elzevir/tests/z3950_server.rs`, `crates/elzevir-app/src/record_duplicates.rs`, `crates/elzevir-store/tests/record_bin/duplicates.rs`, `crates/elzevir/tests/item_history/duplicate_pages.rs`, `e2e/catalog-merge.mjs`.
