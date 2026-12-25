# Staff guide to call numbers

How to set up the call numbers of a library, give them to Items, check the ones it already has and
change many at once. The first part is for whoever keeps the settings of the catalog, the second
for whoever catalogs. The same steps are on the screens, in English and Brazilian Portuguese:
press **Alt+I**, or **AI** in the header, and then **Local help** when the
assistant is on.

Elzevir proposes numbers. **No saved Item gets another number by itself**: not from a new profile,
a new author table or an update. A person applies each change and can undo a large one.

What is proven of each classification, table and language is in
[what is proven](specs/catalog/call-number-validation.md). The rules are in the
[specification](specs/catalog/call-number.md).

## For the administrator

These screens need the permission for the settings of the catalog.

### 1. Make a profile

Open **Administration → Catalog settings → Call number profiles**.

1. Under **Start from a ready profile**, choose the one closest to your library: school or small
   library, public, academic, special, Library of Congress, or a personal collection. It fills in
   the fields and saves nothing.
2. Under **Parts of the call number**, tick the parts you want, in the order of the shelf.
3. Under **Try with a book of the library**, read the barcode of a book. The page shows the number
   the profile gives, the one on the book today, and the spine label. Try a novel, a book without
   an author, a translation and a set in volumes. Nothing is saved, and the book keeps its number.
4. Under **Apply automatically to**, choose where the profile holds. A collection comes before a
   home branch, and a home branch before the library default.
5. Save.

A library with few books can do without an author table: the first three letters of the author are
enough to begin.

### 2. Install an author table

The PHA and Cutter-Sanborn tables are copyrighted, so **they do not come with Elzevir**. The
library types or scans its own copy into a text file or a spreadsheet. The table of the Library of
Congress is a work of the United States government and comes installed.

1. Open **Check an author table file**, choose the file and preview it. Correct the lines it points
   out in the file and preview again.
2. Say the source of the table and its edition, and whether it is PHA or Cutter-Sanborn. Review, and
   publish. The next numbers use it at once. When a profile shortens numbers the PHA way and the
   table is Cutter-Sanborn, the page says which profile to look at. It changes nothing by itself.
3. Open **Inspect author tables** and look up some names. Compare each answer with the page of the
   printed table before the library trusts it.

An earlier version stays saved and can be selected again. A table may also be a file named in
[`elzevir.toml`](specs/catalog/call-number.md#the-table).

### 3. Keep it safe

Profiles, published tables, numbers kept, changes and labels to replace are in the database, so
the [backup](operations.md) has them. A table named in `elzevir.toml` is a file of its own: keep
it in the folder of the institution, so that a full backup takes it too.

Make a backup before the first large change of numbers. Undoing the change is quicker, but a
backup also covers what was not foreseen.

## For whoever catalogs

These screens need the cataloging permission.

### Give a number to a new Item

1. In the grid of Items, choose the profile, or leave it automatic, and press **Alt+G** on the
   row.
2. Read the reasons, the neighbors on the shelf, and whether another book has the number.
3. When this one book is an exception, open **Adjust entry and title mark**, or type the number.
4. Choose **Apply to draft**, and save the grid.

**Generate for empty cells** does the same for the rows without a number, and leaves the others.

### When two books get the same number

The preview says which book has it and offers ways out, such as one more letter of the title. Look
at both books. Copies and volumes of one work may share a number on purpose.

### Check the numbers the library already has

1. Find the Items in the catalog, open them as a list, and choose **Check call numbers**. Nothing
   changes.
2. Open a result, such as *Another classification* or *Shared with another book*, and look at the
   books. A different number is often a choice of the library, and not a mistake.
3. Pick the ones that are right as they are and choose **Keep these numbers**. A change of many
   Items leaves them alone from then on.

### Change many numbers

1. In the check of a list, pick up to 1,000 Items and choose **Use the numbers of the profile…**.
2. Read the page: each Item, the number it has and the one it would get. The ones that stay as
   they are come below, with the reason.
3. Confirm. The change gets a number.

Begin with one shelf, replace its labels, and look at it before the next one.

### Undo a change

Open **Changes to call numbers**, choose the change, and undo it. Each Item gets its old number
back. One that somebody edited, kept or deleted since then stays as it is and is listed. A change
that stopped midway, as in a power cut, can be undone too. To finish it instead, check the same
list again.

### Replace the labels

1. Open **Labels to replace**. The Items come in the order of the old numbers, where the books
   still are.
2. Pick the ones to do now and choose **Print the labels…**.
3. Stick each label on its book, and only then choose **The new label is on the book**. When the
   print fails, print again.

## When something is refused

| What the screen says | What to do |
| --- | --- |
| The Work has no number of the classification of the profile | Complete the record, or choose another profile |
| The table has no entry for the initial | Look the name up in **Inspect author tables**, and type the number if the table does not cover it |
| More than one contributor serves as the entry | Leave one main entry in the record, or choose the entry for this book |
| A profile, a table or an Item changed since the preview | Generate or review again. Nothing was written |
| Another book has the number | See *When two books get the same number* |
| The table failed verification | Ask the administrator to select an earlier version |

## What was not tried yet

No cataloger has reviewed the rules, and no printed label was measured on a real book. The doubts
are in [open cases](specs/catalog/call-number-open-cases.md). Compare the first numbers with your
own practice before you change a whole collection.
