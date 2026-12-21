# ADR 0026: Undoing catalog changes and merging records

- **Status:** accepted (Paulo, 2026-12-21, roadmap card `T-ADR-05`), with
  option A on both choices below: the bin past its period is listed for
  review, and whoever may delete or merge may undo it. The storage change of
  decision 2 amends a text Paulo had approved, so it takes effect with his
  approval of the wave 3 plan in doc 03. No card of group 3.1 starts before
  that approval.
- **Roadmap:** [doc 03](../architecture/03-reconstruction-strategy.md),
  "Evolution roadmap (v7.5 audit)", evolution wave 3, group 3.1 (`W3-02` to
  `W3-06`).
- **Basis:** proposals S-CAT-01, S-CAT-02, S-CAT-03, S-BLK-04, S-BLK-08 and
  S-IMP-01 of Pass 3 of the v7.5 audit, approved with the roadmap on
  2026-12-19; the [interaction spec](../UI_BIBFRAME_INTERACTION_SPEC.md),
  §7.2 to §7.4; the [interaction patterns](../specs/interface/interaction-patterns.md),
  1.6 (undo).
- **Specifications it governs:** [editing](../specs/catalog/editing.md),
  [item batches](../specs/catalog/item-batches.md) (items 27 to 33),
  [history](../specs/catalog/history.md),
  [authority merge](../specs/catalog/authority-merge.md),
  [record matching](../specs/catalog/record-matching.md),
  [OPAC visibility](../specs/catalog/opac-visibility.md) and
  [OAI-PMH](../specs/opac/oai-pmh.md) (item 8), each updated by the slice
  that touches it. It amends the storage part of the interaction spec, §7.4,
  §9 and §10 (decision 2).

## Context

The catalog can show what was done and cannot take it back. On `main` on
2026-12-21:

1. **Deleting.** No command deletes an Instance by itself. One goes only
   with the last of its Items, or not at all when a subscription, a host or
   part, a deposit, an order or a statement of another entity still needs it
   (`first_keep`). `deleted_instances` keeps its number, Work, title and
   MARCXML, and `deleted_items` keeps an Item's columns and statements.
   Nothing reads either back into the catalog.
2. **MARCXML is not enough to restore.** The library's BIBFRAME description
   holds more than MARC carries: statements with no MARC field, the cover,
   the places in lists, the position under the Work and the Hub.
3. **Undoing.** `audit_log` keeps every command, so the History shows what a
   field became. What it was before has to be deduced from an earlier
   command, which does not exist for a record that came in an import.
4. **Merging.** Only authorities merge, with a redirect
   (`authority_merges`) and no undo. The interaction spec approved merging
   Works and Instances, with quarantine as the default, before the deleted
   tables existed, and described quarantine as a `quarantined_at` column on
   the live tables.
5. **Batches.** `W2-23` creates the batch component (a numbered batch with
   preview and reversal) for patrons. `W3-05`, `W3-06` and `W3-21` reuse it.

Koha 26.05 restores deleted records (`Koha::Old::Biblio::restore`, with its
Items when asked) and purges them after a number of days
(`cleanup_database.pl --deleted-catalog`). It merges records
(`Koha::Biblio::merge_with`) with no way back. Undo of an edit does not
exist there. None of this is a parity area; where a merge or a deletion
touches the hold queue, the hold queue is.

## Decision

1. **One mechanism, the entity image.** An image is the whole state of a
   Hub, Work, Instance or Item in the terms of the model, written by the
   application layer as versioned JSON: its columns, its statements with
   their order, its links by role, its place in the family, its lists, and
   the reference to its cover and to its source record. An image never holds
   patron data; where a merge moves holds, it names them by number only. The
   three levels of undo use it:

   | Level | What is kept | Until when |
   |---|---|---|
   | 1. The last change of a block (`W3-03`) | The image of the block before its last save, one per block, replaced by the next save | The next save of that block |
   | 2. A deletion (`W3-02`) | The image of the deleted entity, with those of the Items and of the Work that went with it, under one deletion | The end of the bin's retention |
   | 3. A composite operation: a merge, a batch, an import (`W3-04` to `W3-06`) | A manifest under the number of the operation: the images before it, and each reference it moved with where it was | The end of the bin's retention |

2. **A deleted or merged record leaves the live tables.** The image goes to
   the deleted tables, which are extended, and the row goes out of `hubs`,
   `works`, `instances` and `items`. This keeps everything the interaction
   spec, §7.4, promises to the person (the "Orphans and quarantine" list,
   restore, merge again, delete for good, never by itself) and changes only
   where the record waits. The reasons are under "Alternatives for the
   storage". `W3-02` rewrites §7.4, §9 and §10 to say so in its first slice.

3. **Undoing is a new command.** It writes the earlier values as a new
   version, raises `row_version`, and reindexes through the writer's effect.
   The History shows both, the change and its undoing. Nothing is erased
   from `audit_log`. An undo compares the version it was offered for with
   the current one, and refuses when they differ, naming who changed the
   record and when. A pending edit in another block is never discarded.

4. **Undoing the last change.** It is offered in the notice after the save
   and in the block's History. It covers the description, not circulation: a
   loan or a change of Item status by the desk is not a catalog save. Undoing
   the renaming of an authority also takes back the variant form it created
   and raises the version of every linked Instance, in the same transaction.

5. **Deleting, and what stands in the way.** The preview says what blocks
   the deletion, each with a link to solve it: the reasons of `first_keep`,
   in the same order, and the refusals of Item deletion (on loan, waiting for
   pickup, in transit, the last Item for a hold). It says what goes along:
   free Items, cancelled holds with their count, places in lists. When the
   Instance is the last of its Work, the person chooses whether the Work goes
   too; the same for a Hub.

6. **Restoring** brings the record back under the **same number**, with its
   Items, authorities and place in the family. What no longer fits is not
   guessed and is listed: a barcode given to another Item since comes back
   empty; an authority merged since is replaced by the one that stayed; a
   Work gone since is restored with the Instance. Holds cancelled by the
   deletion stay cancelled, because their patrons may have been told.

7. **Public addresses.** The identifier of a record is never given to
   another one, as today.

   | State | OPAC and API | OAI-PMH | SRU and Z39.50 |
   |---|---|---|---|
   | Deleted, was public | 410, a page that says the record was withdrawn | `deleted` | Absent |
   | Deleted, was hidden from the OPAC | 404, as while it was hidden | `deleted`, as while it was hidden | Absent |
   | Merged into another | 301 to the one that stayed, or 404 if that one is hidden | `deleted` | Only the one that stayed |
   | Restored, or merge undone | The page | Changed, with the date of the return | Present |

   The page of a withdrawn record gives no title, reason or name. A record
   absorbed by one that is absorbed later leads to the last one. This
   replaces the 404 of [item batches](../specs/catalog/item-batches.md),
   item 33.

8. **Merging.** Instance with Instance, Work with Work, Hub with Hub, in one
   transaction, with the version of both checked.
   - **Description:** union. What only one has stays; what may repeat is
     added without duplicates; only what cannot have two values asks for a
     decision (option C of S-CAT-02, already approved). The merge that
     deletes the source at once, option 1 of the interaction spec, §7.2,
     stays available to who may purge.
   - **What moves:** Items, holds, subscriptions, order lines, purchase
     suggestions, lists, covers, files of the repository, parts and hosts,
     origins of import, and every statement of another entity that names the
     absorbed record. A test reads the schema and fails when a table refers
     to an Instance or a Work and the merge does not say what it does with
     it.
   - **Holds:** the queue is reordered by the date each was placed, as
     Koha's `merge_with` does; one waiting for pickup or in transit keeps its
     state. When a patron has a hold on both records, both stay, as in Koha,
     and the preview says so by count, without names.
   - **What refuses:** a merge that would make a record its own host, part or
     relation, and two records that each hold a deposit in the repository,
     which has one per record.

9. **Undoing a composite operation is whole or refused, by parts.** A merge
   is undone whole or not at all. It can be undone while each reference it
   moved still points to the record that stayed and the properties it changed
   have not changed since. What happened to an Item that moved, such as a
   loan, does not block: the Item goes back with its loan. A refusal lists
   what stands in the way. In a batch or an import each record is a part: the
   parts that can be undone are, and the others are listed with the reason
   ("Item on loan").

10. **One batch component.** The numbered batch, its preview and its reversal
    are those of `W2-23`. That card keeps its own reversal data for patrons;
    the manifest of level 3 is filed under the same batch number, so there is
    one list of operations and one "undo this operation". Patron data and
    catalog images never share a table.

11. **The writer queue.** An operation larger than the budget of
    [`T-MED-01`](../performance/t-med-01-writer-queue.md) runs in slices, each
    one a transaction that leaves the catalog whole. A merge is one
    transaction, so `W3-04` measures it with 200 Items, and `W3-05` measures
    batches of 500 and 5,000 records, on the bench of that item.

12. **Permissions.** Deleting records, merging records and purging the bin
    are three permissions of their own
    ([staff profiles](../specs/operations/staff-profiles.md), items 40 to 43),
    each created by its item. The migration gives "delete records" to who may
    already delete Items, because "Also delete records" exists today. It
    gives the other two to nobody, because that work did not exist.

13. **Backup, digest and privacy.** Images are in the database, so they are
    in the backup. The digest leaves them out, as it leaves `deleted_items`
    and `deleted_instances` today. Purging removes the image and keeps the
    number, the date and the address's answer, so the number is never given
    again and OAI-PMH keeps its persistent `deleted`.

## Paulo's choices

Paulo chose option A on both on 2026-12-21.

**1. What happens when the retention period of the bin ends?** The period
itself is already a choice of the library (S-CAT-01).

| | **A. It is listed for review, and a person purges it** (chosen) | **B. It is purged by itself** |
|---|---|---|
| By default | The Catalog hub shows "Bin: N past the period"; nothing goes without a person | A nightly run removes the images |
| Library that wants the other | Turns on the automatic purge, off by default | Sets a period of zero to keep for ever |
| Risk | The bin grows if nobody looks; the size is shown | A mistake found late cannot be undone |
| Already decided | What the interaction spec, §7.4, says today | Koha, when the library schedules the cleanup |

**2. Who may undo what another person did?**

| | **A. Who may do it may undo it** (chosen) | **B. Only its author, or an administrator** | **C. Anyone who catalogs** |
|---|---|---|---|
| Last change of a block | Its author, from the notice; anyone who catalogs, from the History | Its author, or an administrator | Anyone who catalogs |
| Deletion | Whoever has "delete records" | Its author, or an administrator | Anyone who catalogs |
| Merge | Whoever has "merge records" | Its author, or an administrator | Anyone who catalogs |
| The author left the library | No obstacle | Needs an administrator each time | No obstacle |
| Risk | Low: the History names both people | A mistake waits for one person | Someone who may not merge undoes a merge |

## Alternatives for the storage

| | **Out of the live tables, with an image** (decided) | **A state column on the live row** (interaction spec, §7.4) | **Every version of every entity kept** |
|---|---|---|---|
| A query that forgets the state | Cannot show a deleted record: it is not there | Shows it, in the OPAC or in a protocol | Not affected |
| Queries to change | The ones that move references | Every reading of `instances` (177 in the crates' sources by text search) and of `works` (71) | Every write |
| Unique values (barcode, identifier) | Free again while deleted | Still taken by a record nobody sees | Free |
| Restoring | Reads the image back, tested entity by entity | Clears the column | Reads a version back |
| Consistent with | `deleted_items`, `deleted_instances`, numbers never reused | Nothing on `main` | Nothing on `main` |
| Growth | Deleted records and one image per edited block | None | Every save, for ever |

The cost of the decided option is that a property added to the model later
must enter the image. A test writes an entity with every property, deletes
it, restores it and compares the two; `complete-bibframe.md` gives the list.

## Consequences

- `W3-02` creates the image, its version number and the restoration; `W3-03`
  and `W3-04` use them and add no other mechanism.
- `W2-23` is told of decision 10 before its first migration.
- `W3-06` needs a batch number for every way in. Today only imports by recipe
  record their lineage (`import_activities`, `import_source_rows`); the
  ordinary MARC import and the switch from Koha do not. `W3-06` gives a number
  to each ordinary import. The switch is undone by the backup taken before it,
  and not by this command.
- Undoing an authority merge, left out of
  [authority merge](../specs/catalog/authority-merge.md), becomes possible
  with the level 3 manifest, for merges made after `W3-04`. Earlier ones kept
  no manifest and stay as they are.
- Records deleted before `W3-02` have no image. They are listed in the bin as
  "description only", and restoring one reads its MARCXML back, saying what
  MARC did not keep.

## Reversal

Before `W3-02` merges, rejecting this ADR changes nothing. After it merges,
removing the commands leaves the images unread and the live tables as they
are; the rewind of the migration drops the added columns and tables, and the
deleted records keep the MARCXML that is kept today.
