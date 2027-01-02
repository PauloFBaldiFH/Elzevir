# MARC files of orders that come by themselves (v0)

> Evolution roadmap item `W7-08`, last part. Koha: `misc/cronjobs/marc_ordering_process.pl`, `Koha::MarcOrder`, `admin/marc_order_accounts.pl`, `marc_order_accounts`, the preference `MarcOrderingAutomation`. A vendor that does not speak EDIFACT often sends what was chosen on its site as a file of MARC records. Staff already make lines from such a file ([orders](orders.md), item 15); here the file comes, and is looked over and made a basket, as the quote of a vendor is ([edifact](edifact.md), items 58 to 68 and 78 to 98).

## 1. Behavior

1. **A MARC file is a quote.** It comes by the connection of its vendor: from its folder or its server, or sent on the page of the messages, which asks whose it is, since a MARC file does not say. It is ISO 2709, MARCXML or the text of `MarcEdit`, told by what is in it and never by its name. Koha takes only the names that hold `.mrc`, `.marcxml` or `.mrk`, and reads the last of these as if it were MARCXML.
2. **The connection is one as any other**, and has to bring quotes. A vendor with no code of the trade has one that the library gives it (`92`).
3. **What is kept** is the file as it came and one message of it, waiting, with a line for each record. The same file, to the last byte, is known when it comes again, whatever its name, and is not kept twice; Koha makes another basket. At most 2,000 records and 8 MiB a file. A file with no record is refused.
4. **Each record is read** as [orders](orders.md), item 15, says: the fields of `[acquisitions.marc_order]`, the price of the record when none is mapped, the discount of the file or else of the vendor, and each Item with its own fund, branch, kind, place, collection, shelfmark, barcode, number and price. The prices, the discount and the unit price are those of that item, and so is a record that cannot be ordered, which says why.
5. **The codes of the copies** are looked up, and told when they are not known, as those of a quote (edifact.md, items 62 and 63). A place or a collection that the branch does not have is told and left out, where the page of orders.md, item 15, makes it: what comes by itself adds no place to the library.
6. **The basket** is made whole or not at all, of the records ticked, once, by the button of the page of the message or by itself (edifact.md, items 58, 67, 68 and 86 to 90). Koha makes the basket first and then the lines one by one: a record that cannot be read stops it there, the basket stays with what was made until then, and the file is taken again on the next day.

### The rules of a connection

7. **A connection may have rules for its MARC files**, kept by who keeps the connections, on a page of their own reached from the page of the connection. Without any, a file waits for somebody to say the fund, and its titles are looked for by their numbers (edifact.md, item 60). Koha: an account for each, with the vendor and the folder in it.
8. **A rule has** a description, and then, each of them or not:
   - **the files it takes:** those whose first record has a value in a field (`949$a`). With none it takes every file. This is how one folder serves the orders of more than one fund;
   - **the fund** of the copies for which the file names none. It goes by its code, so that the rule still works in the next budget. Koha keeps the fund of one year, and the account has to be changed every year;
   - **where the name of the basket is** in the first record. Without it, or when it is empty there, the basket has the name of the file. A name that the library already gave to a basket makes the file wait, where that is refused ([orders](orders.md));
   - **how a title is found in the catalog:** by the number of the record, the ISBN or the ISSN, or not at all, and then each record of the file is a new one, as in Koha with no rule. More than one found takes the oldest. A record that is found is never written over: Koha does when the account says `replace`.
9. **The first rule that takes the file** is the one, from the oldest; Koha goes by its accounts in this order and the first that takes a file moves it away. When the connection has rules and none takes it, its page says so, nothing is made by itself, and a person may still make the basket.
10. **By itself** is the choice that the connection has for its quotes (edifact.md, item 86), and starts as no. Koha always does, when the library puts the job in its `cron`. What has to be clear is as for a quote (item 87), and a rule takes the file.
11. **A fund that is not known.** When a record names a fund that is not there, or that the person may not use, the one of the rule is offered and the code is told, so that the file waits for a person. Koha takes the fund of the account and says nothing.
12. **History.** What is done to the rules is in the History of the connection.

### From Koha

13. **The switch brings each account** (`marc_order_accounts`) as a rule of the connection of its vendor, with its description, fund, field and value, and the field of the name, and with the ISBN where Koha had any matching rule, since those are rules of its own. A vendor with no connection gets one, on, that brings quotes, with the code `KOHA-MARC-` and the number of the account, given by the library. A second run adds nothing.
14. **The folder does not come**, since a page takes no address of the disk of the server: the run tells the one each account had, for whoever keeps the server. What else does not come is told too: an account with no vendor, or whose vendor did not come, and a field that is none. An account whose fund did not come is a rule without its fund, and its files wait for somebody to say it. An account with only the field or only the value takes every file, as Koha takes it, and one whose field for the name is none has the name of the file.
15. **Nothing is made by itself after the switch** (edifact.md, item 106). `MarcOrderingAutomation` only shows the page of the accounts in Koha, so it says nothing of this; it turns the module on when there is an account.

## 2. What was read in Koha

- `marc_ordering_process.pl` goes by every account, lists its folder, takes the names above, asks `match_file_to_account` when there is a field and a value, and gives each file to `create_order_lines_from_file`; then it moves the file to `archive`, or deletes it with `-d`.
- `create_order_lines_from_file` makes the basket before it reads the file, stages it, and for each record takes the match, or adds the record, and then makes the Items and the lines with the agent `cron`.
- With that agent the fund of an Item is its own, else that of the record, else that of the account, also when the code is unknown; the shelving location comes only under the old name `loc` of the mapping.
- The actions for a record with no match, and for the Items, are kept and not read on this path.
- Recorded on the test Koha, and not seen by reading:
  - a record with no Items and no fund of its own stops the run with "Mandatory parameter budget_id is missing", although the account has a fund, and leaves the basket half made. Here the fund of the rule is used, as for the records that have Items;
  - a file whose Items have fields of uneven number stops with "Invalid number of fields detected", and leaves an empty basket. Here that record says what it has wrong (item 4);
  - a barcode that exists stops the run, and the accounts after it are not looked at on that day. Here the line says so;
  - the price in `020$c` is not looked at, although the page of Koha for the same file takes it, and the line is left with no price. Here both take it ([orders](orders.md), item 15);
  - the name of the basket is cut to 50 letters.

## 3. Proof

- **N3:** `tools/koha-parity/orders_marc_cron.pl` recorded, on the test Koha and with invented data, the rows of the accounts, which account takes a file, and the baskets, lines and Items that come of it (`koha-marc-cron-oracle.tsv`). The reader of the switch and the lines are compared with it.
- **N2:** the store tests of the rules and of the basket, the page tests, and the round over a folder.

## 4. Out of scope

- Mapping the fields for each vendor. Koha has one mapping for the library, in two preferences, as here.
- Notes, coded qualifiers and other columns of Koha's Items that [orders](orders.md), item 15, leaves out.
- Authority records in the file: the account of Koha offers them, and an order has none.
