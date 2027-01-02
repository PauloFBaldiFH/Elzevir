# Undoing the last change (v0)

> Status: v0, evolution roadmap item `W3-03`, in three slices: Works, Instances and Items; authorities; the notice, the History and the browser script. Governed by [ADR 0026](../../adr/0026-undoing-catalog-changes-and-merging-records.md), decisions 1, 3 and 4. Basis: [editing](editing.md), [the item grid](items.md), [deleting and the bin](record-bin.md), [history](history.md), and the undo pattern of the [interaction patterns](../interface/interaction-patterns.md), 1.6. Criterion: **undoing creates a new command and the History shows both; it raises the `row_version` and reindexes through the effect; a pending edit is never discarded in silence.**

## 1. The three levels

1. The catalog undoes at three levels, all with the image of [the bin](record-bin.md), section 1:

    | Level | What it undoes | Until when |
    |---|---|---|
    | 1 | The last save of a block (this specification) | The next save of that block, or its deletion |
    | 2 | A deletion ([record-bin.md](record-bin.md)) | As long as the bin keeps it |
    | 3 | A merge, a batch or an import (`W3-04` to `W3-06`) | As long as the bin keeps its manifest |

## 2. What is kept

2. **A save** is one of these commands: `catalog.update_work`, `catalog.update_instance`, `catalog.set_statements`, `catalog.edit_statements`, `catalog.link_authority`, `catalog.unlink_authority`, `catalog.name_in_work`, `catalog.confirm_identifier`, `catalog.confirm_identifiers`, `catalog.save_items`, `catalog.move_work`, and the undoing itself. Its **blocks** are the Hubs, Works, Instances and Items it writes.
3. For each block a save really changed, the store keeps in `last_saves` its image before and after the save, with the `audit_log` number of the save. There is one row for each block: the next save replaces it. A save that changed nothing in a block leaves the row as it was. Both images have the format of the bin: there is no second format.
4. Deleting a block removes its row. A block that comes back from the bin comes back without a change to undo: what the bin gives back is already the state to keep.
5. A batch over a list, a move of an Item or an Instance, a merge of authorities, an import and a replacement by import are not saves of a block. They keep nothing here and belong to level 3 or have a way back of their own ([moving](moving.md)). When one of them touches what a save wrote, the save can no longer be undone (item 9).
6. The rows, and those of section 4, are in the database, so they are in the backup. They hold no patron data ([record-bin.md](record-bin.md), item 4). The digest leaves them out, as it leaves the bin.

## 3. Undoing

7. **`catalog.undo_save`** names the save by its `audit_log` number and asks for `cataloguing`, whoever made the save. It writes what the save changed as it was before, in one transaction, raises the version of each block and of the records it shows in, and reindexes them through the writer's effect. Nothing goes out of `audit_log`.
8. **Only what the save changed goes back.** The parts of a block are:

    | Block | Parts |
    |---|---|
    | Hub | Classes and statements |
    | Work | Title, with the word it starts at in order, which its Hub and its Instances of the same title follow; classification; summary; audience; languages; contributions; subjects; relations to other Works; its Hub ([moving](moving.md), item 38); classes and statements |
    | Instance | Title, with the word it starts at; edition; place; publisher; date; extent; series; the OPAC flag; identifiers; notes; contributors of the edition alone; places of publication linked to their authorities; classes and statements |
    | Item | Barcode; accession number; home branch with shelving place and collection; holding branch; policy; call number; copy number; price; replacement price; classes and statements |

    A part the save left alone is not written, so what circulation did meanwhile stays: a loan, a status, the date the Item was last seen. The holding branch goes back only if the Item is still where the save put it; if the desk has moved it since, it stays where it is.
9. **What changed since.** A part the save wrote must still be as the save left it. If another command changed it, or a later save replaced the row, the block is left as it is and the answer names the command that did it, from which the screen says who and when. An authority renamed since is the same authority: it does not count as a change of the Works that name it.
10. **By blocks.** A save of the grid wrote many Items: those that can go back do, and the others are listed with the reason. When none can, the command is refused with the same list and writes nothing.
11. **Items the grid created** stay, and the answer lists them. Undoing does not delete: a label may already be on the book, and deleting has its own permission, preview and bin.
12. **What no longer fits** follows the rules of restoring ([record-bin.md](record-bin.md), items 13 and 14): an authority merged since is replaced by the one that stayed, one deleted since is created again, a relation to a Work that is gone is left out; the answer lists each. An Item whose earlier barcode another Item has now, or whose earlier branch or policy is gone, is left as it is and listed: unlike a deleted Item, it is on the shelf with what it has.
13. **Undoing is a save**, so its own row replaces the one it used, and undoing it again gives back the change.
14. An authority that the save created and that nothing names any more stays, as after any edit; the list of unused authorities shows it ([authority-merge.md](authority-merge.md), item 25).
15. **Refusals:** an `audit_log` number that is not a save or changed nothing (`NothingKept`), and nothing left that can go back (`AllLeft`, with the list).

## 4. The name of an authority

16. `catalog.update_agent` and `catalog.update_subject` are saves too, and `catalog.undo_save` undoes them.
17. An authority is not a block of a record: it is one row that many Works name, so its last renaming is kept apart, in `last_renamings`, and undone whole.
18. What is kept is the name before and after: the heading, where its parts start ([authority-export.md](authority-export.md), item 17), the variant forms, the search-only terms ([authorities.md](authorities.md), item 56) and the own identifiers (item 65), each in order. A save that changed only one of these is undone in the same way. When an authority record joins an agent and a subject, a renaming changes both ([authorities.md](authorities.md)), and both are kept.
19. The heading must still be the one the renaming gave. If a later renaming changed it, undoing is refused and names that command. The record's other authority follows, also when it joined the record after the renaming.
20. **Variant forms.** Only what the renaming did to them is undone: a form it created goes, a form it took out comes back in its place, and a form that a merge gave the authority since stays. The heading undone does not become a variant form: undoing is for a name that was wrong. The search-only terms and the own identifiers follow the same rule: a term the renaming dropped because it became the heading comes back, and one that is a name of the authority once the save is undone does not. What a record loses or gets back is remembered as in an edit (authorities.md, item 71).
21. **Refusals:** the authority is gone, by a merge or as unused (`Gone`); the heading changed since (`Changed`); another authority of the same kind and identity has the earlier heading now (`HeadingTaken`, with that authority, for the merge that solves it).
22. In the same transaction, the authority, every Work that names it and every Instance of those Works get a new version and the Instances are reindexed, as in a renaming ([authorities.md](authorities.md), item 3). A Work form opened before is refused instead of writing the wrong name back. Undoing is in the History of the authority, not of the Works, as the renaming is.

## 5. The notice, the page and the History

23. Undoing is in the History of each block it wrote and of the record of each Item, as "Undid a change". The change it undid stays in the list.
24. **The offer.** The answer to a save that can be undone says where, in the header `X-Elzevir-Undo`. The catalog shows the notice "Saved." with "Undo" and `Ctrl+Z`, after a form, the item grid, a move by role, an authority linked and a name corrected in one Work. It takes no focus, stays until it is closed or another change takes its place, and comes back when the save reads the page again. A save that changed nothing, or one of a kind with its own way back (item 5), offers nothing. A merge of records offers its undoing in the same header ([record-merge.md](record-merge.md), item 35). `Ctrl+Z` belongs to the browser inside a text field, and to the grid while it has something not saved.
25. **The History.** The last change of a block, an Item or an authority has "Undo…" in its History, which leads to the page of item 27. A person who may not catalogue does not see it. So a change is undone long after its notice, by anyone who may.
26. **What is typed stays.** With nothing pending, undoing reads the page again, and the notice says what was undone there. With a form open and changed, the page stays: the blocks at rest are read again, and the open form keeps what was typed. Undoing a renaming raises the version of every record that names the authority, so the form takes the new version when what it was read from is the same; it is then saved as if nothing had happened. The notice says that the change was undone only after that, so whoever saves on reading it is not refused. When the block under it did change, the form says so, and its save is refused as any other edit conflict.
27. **The page** `/equipe/acervo/desfazer/{save}` says who made the change and when, and names what goes back, at most twenty blocks and then a count. A merge of records has the same page, with its own permission and words ([record-merge.md](record-merge.md), items 36 to 38). "Undo" has the focus: nothing is lost, for the undoing is itself undone. A save with nothing left to undo says so and has no button.
28. **The answer** is the same for the notice, as JSON, and for the page. It says how many blocks went back, or that the authority is as it was before the change; then one line for each block left as it was, with the reason, who and when, and the next step; the Items that stay; and what no longer fits. When nothing went back the status is 409, the notice keeps the reasons on screen, and nothing was written. "Redo" undoes the undoing.

## 6. Source in Koha

Koha does not undo an edit. `tools/viewlog.pl` shows what `CataloguingLog` kept, and the cataloguer types the earlier value again. Not a parity area.

## 7. Out of scope

- Every earlier version of a block (ADR 0026, "Alternatives for the storage").
- Undoing the creation of a record or of an Item: that is deleting it, from the bin.

Tests: `crates/elzevir-app/src/undo.rs`, `crates/elzevir-store/tests/record_bin/undo.rs`, `crates/elzevir-store/tests/record_bin/undo_items.rs`, `crates/elzevir-store/tests/record_bin/undo_names.rs`, `crates/elzevir/tests/item_history/undo_pages.rs`, `e2e/catalog-undo.mjs`.
