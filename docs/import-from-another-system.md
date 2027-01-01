# Bringing a library in from another system

A guide for the person who moves a library's catalog and patrons into
Elzevir from tables: a database dump, the backup of Biblioteca Fácil (a
`.bkp` file), a base of ISIS (its `.mst` and `.xrf` files), or spreadsheets exported by the old system. For a file of MARC records, use the ordinary catalog import. For
Koha, use the [Koha cutover](specs/migration/koha-cutover.md).

## Before you start

- **Work on a copy.** Never point anything at the old system while it is in
  use. A dump or an export is a copy, and Elzevir only reads it.
- **Make a backup of Elzevir** with `elzevir backup now`, and check it with
  `elzevir backup verify`. Titles can be undone afterwards; a backup also
  covers everything else.
- **Check the free space.** The catalog grows by about 3 KB for each title
  with two copies, so 100,000 titles take about 300 MB. Add three times the
  size of the source for the staged set, and room for a backup.
- **Pick a quiet hour for the large pages.** The desk keeps working during an
  import, but the confirmation of a page of 1,024 titles with their copies
  can make a loan wait up to about a third of a second.

## Step by step

1. In the staff import area, choose the files, type the origin and press
   **Stage source set**. The origin is part of each title's identity, so
   write it the same way every time.
2. When the file is a database dump, a Biblioteca Fácil backup or a base of ISIS, press **See the tables of the dump**,
   mark the tables and mark what stays out under **Columns to leave out**,
   such as passwords. Then press **Make a source set with these tables**.
   The new set offers to delete the dump; do it once you have what you need.
   For ISIS, choose the `.mst` and the `.xrf` together in step 1, and the
   `.fdt` too, which gives the names of the fields. Check **How the text is
   written** on the page of the tables: when the accents come out wrong in the
   rehearsal, make the set again with another choice. The table with the name
   of the base has the titles. When each copy is a repeated field, mark the
   table of that field too.
3. Press **Propose recipe**. Choose what is in doubt. Where the dump declares
   a key, the page says so. For the tables of Biblioteca Fácil the recipe
   comes ready: choose the branch and the circulation policy of the copies,
   press **Propose again with these choices**, and check it. Mark at least the
   tables of titles, authors, publishers, and the one that joins titles and
   authors (`T09_ACER`, `T05_AUTO`, `T06_EDIT` and `T10_AUAC`).
4. Check **Destination of each column**, and rehearse until the page says
   **Recipe ready for import**. A rehearsal reads every row and writes
   nothing.
5. Under **Write to catalog**, choose how titles are matched. For a large
   source, press **Review all the titles left** first: it reads every row,
   writes nothing, counts what is new, repeated or refused, and lists each
   refused title by its row, so that none turns up when half of the catalog
   is already written. When every row can be written, one button writes
   everything, in small parts, while the library works. You can leave the
   page, press **Stop**, and go on afterwards. On the command line it is
   `elzevir import recipe --write --all`, and the same command with
   `--approve` and the stamp it printed.
6. For a small source, review each page and confirm it instead. Titles that share an ISBN become one
   record, with the description of the first and the copies of all. If the
   old system gave the same ISBN to different books, choose not to match by
   identifier before the first page: afterwards the choice cannot change.
   Each page has up to 1,024 titles. Patrons come after the titles.
7. Look up a few titles that you know, with their copies.

The same steps on the command line are `elzevir import stage-set`,
`tables`, `table-set`, `propose` and `recipe`; `--help` shows the options.

## When something goes wrong

| What happened | What to do |
|---|---|
| The power went out, or the command was stopped | Open the recipe again and review the next page. A page is written whole or not at all, so nothing is missing and nothing is repeated. |
| An import of everything stopped midway | Press **Go on**, or give the same command again. It goes on where it stopped. When it says that a row stopped it, review everything that is left again: that row changed in the catalog since. |
| The disk filled up | Free some space and confirm the same page again. Nothing of it was written. |
| A backup from before was restored | Review the next page. The import goes on from where the backup was. |
| The backup was restored on another machine | Stage the same files again, with the same origin, and go through the pages from the first. Titles that are already there are counted as imported and not repeated. |
| A page is refused because an ISBN is ambiguous | Two records of the catalog have that ISBN. Merge them when they are the same edition, or correct the wrong one, and review the page again. |
| The import was a mistake | Open **See the imports already made, or undo one** and undo it. A title that is on loan or was edited since stays, and the list says why. |

A staged set that nobody touches is removed after some days, and the page of
the set says when. What was already written stays.

How long each step takes is in the
[measurements](evidence/import-v4/scale/README.md), and the exact rules are in
the [specification](specs/catalog/import-recipe.md).
