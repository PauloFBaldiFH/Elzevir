# Gifts and exchanges (v0)

> Status: v0, item `W3-23` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit) (evolution wave 3, approved by Paulo on 2026-12-21). Base: [vendors](vendors.md), [receiving](receiving.md), [LGPD](../circulation/lgpd.md), [staff profiles](../operations/staff-profiles.md), [history](../catalog/history.md). Criterion: **a gift of 20 books, 15 accepted and 5 refused, gives 15 Items whose source is a gift, one gift agreement, no fund entry and one line in the report of entries**.

Many libraries, above all public and school ones, get most of their new books as gifts. Koha has no path for them: the library keeps a vendor called "gift" and orders from it at price zero. That puts books nobody bought among the purchases, asks for a fund that pays nothing, and says nothing about who gave them or what was turned down. Elzevir gives the **entry without purchase** a path of its own. Koha's way still works, since a basket at price zero is a basket like any other.

It is delivered in three parts:

- **Part 1**: the donor, with its own data protection rules (items 1 to 14), in two pull requests: **1a** the rules, the storage, the commands, the permission and what protects the data; **1b** the pages.
- **Part 2**: the entry, its titles, accepted or refused, and the Items made from them, in four pull requests: **2a** the rules, the storage and the commands (items 17 to 26); **2b** the pages (items 27 to 30); **2c** accepting a title on its page (item 31); **2d** how an Item came as a filter of the staff search and in the RDF export.
- **Part 3**: the papers and the report, in two pull requests: **3a** the agreement and the letter of thanks (items 32 to 35); **3b** the report of entries (item 36).

## 1. Behavior

### The donor

1. **What it is.** A donor is a person or an institution that gave or exchanged material with the library. It is an entity of its own, since the LC ontology has none, and it is not a vendor: it sells nothing, has no currency, discount or contract, and most donors are private people, whose data has rules a company's does not.
2. **What it holds.** Whether it is a **person** or an **institution**; a name (1 to 200 characters); a postal address (up to 1,000 characters, on several lines); an e-mail address and a phone, checked as a vendor contact's ([vendors](vendors.md), item 2); notes (up to 2,000 characters); and the day it was registered. Only the name is required. Text is trimmed, and an empty field is kept as none.
3. **The least data.** The donor has no field for an identity document (in Brazil, CPF or CNPJ). The library does not need one to keep books, and the agreement of part 3 leaves a line where a document can be written by hand when the library's own rules ask for it, so the number stays on the signed paper and not in the database. The page says so beside the notes.
4. **A donor who is a patron.** A person who already has a patron record is registered by the card number, and the donor holds only the link to the patron: no name, address or contact is copied, so there is one place to correct them and one place to erase them. The name shown is the preferred name when the patron has one ([patrons](../circulation/patrons.md), item 69). A patron is a donor at most once. The notes are the donor's own, so they may be written for such a donor too. An institution is never linked to a patron.
5. **Two donors with the same name** are allowed, as two people may have one name. The form says when another donor of the same kind has the name typed, ignoring case and accents, and saves only when sent again with "Register anyway".
6. **Saving.** A donor changed by someone else since it was read is refused, and staff are asked to read it again (its version).
7. **An anonymous gift** needs no donor. The entry of part 2 may have none, so the library does not invent a donor called "Anonymous".
8. **Deleting** a donor is for one registered by mistake: a donor named by an entry is not deleted, and the refusal says how many entries name it and points to erasing the data (item 10).

### The donor's data

9. **Who sees it.** Donors are kept with the new permission **gifts** (item 13). The name, address and contact of a donor who is a patron come from the patron record, so they show only to staff who may see patrons ([lgpd](../circulation/lgpd.md), item 30); others, and staff who do not see that patron because of the branch ([staff profiles](../operations/staff-profiles.md), item 42c), see "A patron of the library". Even to them the donor pages show only the name, with a link to the record: the address and contacts are read there, where each opening is logged ([lgpd](../circulation/lgpd.md), item 20). The pages carry the mark of patron data. Donors are never in the search index of the catalog or in any public page, and the list finds a donor by reading the table, not the index, so no index holds the name after it is erased.
10. **Erasing.** Staff with the permission erase a donor's data when the person asks, or when the library no longer needs it: the name, address, contact and notes go, and so does the link to a patron. The donor stays without a name, shown as "Donor 12, data erased", so the entries and the Items they made keep their history. It cannot be undone, needs a ticked box, and an erased donor cannot be changed. An institution's data can be erased in the same way.
11. **Retention.** `donor_days` in `[privacy]` of `elzevir.toml`, off by default, erases by itself the data of each **person** who is a donor and not a patron, once that many days have passed since the donor was registered (from part 2 on, since their latest entry). It runs with the retention of [lgpd](../circulation/lgpd.md), item 15, once a day, and the operational log counts the donors erased (`donors`). An institution's data is not personal data and is left alone. A donor who is a patron follows the patron's own rules.
12. **The patron's rights.** The table is declared with the patron's data ([lgpd](../circulation/lgpd.md), item 22): the copy of a patron's data says whether they are a donor and the days their gifts came (`donor`), anonymizing the patron leaves the donor without the link and without a name, being a donor is a movement that stops the deletion of a patron record made by mistake, and merging two patron records leaves one donor, the one of the record kept, with the entries of both.

### Permission, log and History

13. **Permission.** Donors are registered, changed, erased and deleted with the permission **gifts**. Koha has none for this, since a gift there is an order: the migration gives it to every account and profile that receives orders, and the switch from Koha to whoever has `acquisition.order_receive`.
14. **What the log keeps.** The commands `gifts.add_donor`, `gifts.edit_donor`, `gifts.erase_donor` and `gifts.delete_donor` write in `audit_log` the donor's number and never the data, so that erasing a donor leaves no copy behind. The History of the donor ([history](../catalog/history.md)) says what was done, when and by whom, and not the values.

### The pages (part 1b)

15. **The list.** `/equipe/aquisicao/doadores` lists the donors by name with their kind, 50 a page, with how many there are. A box finds a donor by any part of the name, without regard to case or accents, or by its number; a donor who is a patron is found by name only by staff who may see patrons. Erased donors come last. A library without donors sees a note that says what they are for.
16. **The donor's page.** `/equipe/aquisicao/doadores/novo` registers a donor and `/equipe/aquisicao/doadores/{id}` shows and changes one (404 for an unknown number). A new donor starts as a person; typing a card number in "Card number, if a patron" makes the donor a patron's, and the other fields are then refused if filled, so nothing typed is dropped in silence. A donor linked to a patron shows the patron's name with a link to the record (item 9), and only the notes and the card number are changed there. Staff who may not see patrons change only the notes. Erasing and deleting are each behind their own section, with what will happen in words. A refused save keeps what was typed.

### The entry (part 2)

17. **What it is.** An entry is what came on one occasion without a purchase: a box left at the desk, a parcel from another library. It is a **gift** or an **exchange**. It names one donor, or none for an anonymous gift (item 7); an exchange always names who it was made with. A donor whose data was erased is not chosen for a new entry, and stays in the entries that already name it.
18. **Where and when.** The branch that received it, and the day it came, which is not after today.
19. **The note** (up to 2,000 characters) is the library's own. Since it is free text that may name the donor, it is emptied when the donor's data is erased, by staff, by the period of item 11 or with the patron's record.
20. **The titles.** Each title is written down as read from the book in hand: the title (required, up to 500 characters), the author, the ISBN and the year, and how many copies came (1 to 1,000). The ISBN is kept as typed, since a book with a wrong number on it is given all the same. An entry takes up to 2,000 titles. A title is corrected or taken out while it was not accepted.
21. **Refusing.** Each title waits for a decision. A refused title says where it goes: **returned** to whoever brought it, **passed on** to another library, school or reader, or **discarded**. No Item is made. A whole entry may be refused, title by title.
22. **Accepting.** An accepted title becomes copies of a record: one the catalog has, or a new one, stored in the same write. The Items take the same fields, checks and automatic barcodes as those of an order line ([orders](orders.md), item 18), are available, and have the day of the acceptance as the day of acquisition. When fewer copies are accepted than came, the others become a title of their own that still waits. A title refused before may be accepted later. Anything refused writes nothing, the new record included, and the same form sent twice makes the Items once. No order, fund or invoice takes part: an entry spends nothing.
22a. **The title goes to who catalogs it.** Accepting the first copy the library has of a record puts it on the cataloger's list of titles received, as receiving an order does, and putting the title back to wait takes it off when nothing else of the record came ([what the library expects of a record](../catalog/quality-rules.md), items 24 to 27). The list does not say who gave it.
23. **Going back.** A refused title may be put back to wait. An accepted one goes back only once none of its Items is in the catalog, and the refusal says how many are. An entry is deleted, with its titles, only while none of them is accepted.
24. **How an Item came** (`bf:immediateAcquisition`): **purchase**, **gift** or **exchange**. An Item made from an entry has the kind of its entry, and follows it when the entry is corrected. An Item made from an order line of Elzevir is a purchase. Any other has no known origin: nothing is guessed from what Koha or an imported file wrote as free text in the place of the vendor. The staff's search filters by it ([advanced search](../catalog/advanced-search.md), item 45a), and the RDF export writes it as the label of the acquisition ([complete BIBFRAME](../catalog/complete-bibframe.md), 8b), without the donor, who is not public.
25. **Deleting and restoring an Item.** The entry of a deleted Item still says the title was accepted, with how many of its Items the catalog has. An Item brought back from the bin ([record bin](../catalog/record-bin.md)) recovers its origin and its place in the entry; when the title was decided again since, it keeps only the origin, and the return says so. When two records are merged ([record merge](../catalog/record-merge.md), item 5), the accepted title goes with its Items to the record that stays, and undoing the merge takes it back.
26. **What the log keeps.** The commands `gifts.create`, `gifts.edit`, `gifts.delete`, `gifts.add_title`, `gifts.edit_title`, `gifts.remove_title`, `gifts.refuse`, `gifts.accept` and `gifts.reopen` write in `audit_log` the donor's number and never the note. The History of the entry shows them all; that of the donor shows the entries opened or changed with its name, and those of the record and of each Item show the acceptance.

### The pages of the entry (part 2b)

27. **The list.** `/equipe/aquisicao/doacoes` lists the entries, the latest received first, 50 a page, with how many there are: the number, the day, the donor, the branch and how many copies wait, were accepted and were refused. It opens on the entries with a title waiting, and shows all of them on request, or those of one donor, to which the donor's page leads. A donor is called as in item 9, and an anonymous gift says that nobody was named.
28. **Registering.** `/equipe/aquisicao/doacoes/nova` asks how it came, the donor, the branch and the day, which starts as today. The donor is typed by name or by number. A name that is one donor's alone is taken, even when other names contain it; one of several donors is asked again with up to 20 of them to choose from; one of nobody is refused, with the way to register a donor. Staff who may not see patrons find a donor who is a patron only by number, so that the search does not say who is a patron. A refused save keeps what was typed. The form sent twice opens one entry ([orders](orders.md), item 29).
29. **The entry's page.** `/equipe/aquisicao/doacoes/{id}` shows the titles with what became of each and a form that writes down one more, whose ISBN has the focus and is empty again after each one. An ISBN sent alone, as a scanner does, brings the title, author and year of the record that has it; when the catalog has none, or the number is not a valid ISBN, it stays typed and the title is asked for. After a title is decided the focus goes to the next one that waits. What the entry holds is changed below, and it is deleted from its own section (item 23).
30. **A title's page.** `/equipe/aquisicao/doacoes/{id}/titulos/{title}` says what became of the title. While it was not accepted, it is refused there with where it goes, which is always asked, corrected, or taken out; a refused one is put back to wait. An accepted one leads to its Items, and is put back to wait once none is left.

### Accepting on the page (part 2c)

31. **The record, then the place.** The page of a title still to decide offers to accept it. An ISBN that one record of the catalog has brings that record at once. Otherwise the page searches the catalog by the ISBN, or by the title when there is none, and offers the library's draft sources and a new record to type, as for an order line ([orders](orders.md), items 12, 12a and 13): the ISBN of a waiting title that the catalog does not have is asked of every source by the page itself. A stored record shows how many Items the library already has, the holds that wait and the copies on order, so that whoever decides knows whether another copy is needed; the page always leads to the search for another record. The form then asks how many copies stay, when more than one came, and the place of the Items: the branch starts as the one that received the entry, and once an Item was made from the entry the branch, policy, sublocation and collection start as those of the last one, with the focus in the barcode. A new record that may repeat a stored one is made only after "Create anyway" ([record creation](../catalog/record-creation.md), items 29 to 33). A refused form keeps what was typed; a draft that expired gives place to a record typed from what was written down. After it, the entry's page opens with the focus on the next title that waits.

### The papers (part 3a)

32. **When there are papers.** The page of an entry (item 29) offers its **agreement** and its **letter of thanks**, each a PDF that opens in a new tab. Both name the donor and what was given, so there are none, and the page says why, for an anonymous gift, for a donor whose data was erased, and while no title was given: none written down, or all of them returned to who brought them. A title that the library passed on or discarded was given. Nothing is stored: a paper is printed again from the entry, with what became of the titles until then, and the number of the agreement is the entry's.
33. **The agreement** (`/equipe/aquisicao/doacoes/{id}/termo`) has the branch, "Gift agreement" or "Exchange agreement" with the number, the day the material came, the donor's name and address, what the donor declares, the titles that stay or still wait, each with author, ISBN and copies, those the library did not keep with where each went, what the library may do with what does not join the collection, and the lines to sign. The identity document, the place and the day of the signature are blank lines, filled in by hand (item 3).
34. **The letter of thanks** (`…/agradecimento`) has the branch, the day it is printed, the donor's name and address, thanks for all the copies that came, and the titles that joined the collection. It does not mention what was refused; the agreement does.
35. **What the papers never carry, and who prints them.** Neither has the donor's e-mail or phone, nor the note of the entry. They need the permission **gifts**. When the donor is a patron, they also need the permission to see patrons, as the name and the address are the patron's, and each one is logged as an opening of the record ([lgpd](../circulation/lgpd.md), item 20). The wording is a starting point and not legal advice: a library with its own rules copies the template, as for [receipts](../circulation/receipts.md), item 5, and names the copy in `elzevir.toml`:

    ```toml
    [printing]
    gift_agreement = "modelos/termo.typ"
    gift_thanks = "modelos/agradecimento.typ"
    ```

### The report (part 3b)

36. **What came in a period.** The report of what came without a purchase ([reports](../operations/reports.md), items 9e to 9g) has one line for each entry, with how many copies came, were accepted, were refused and wait. It is the way to say in the library's annual figures how much of the collection was given.

## 2. Origin in Koha

Koha 26.05.06 has no entity for a gift. `aqbasket` with a vendor named "gift" and `aqorders` at price zero is what its community does; the item's `booksellerid` (`952$e`) is free text that some libraries fill with "Doação". The switch keeps bringing baskets, vendors and that text as they are (the text is who the Item came from: [items](../catalog/items.md), items 49 to 51). **A gift is not deduced from any of them**: "Doação" in a free field may be the vendor, a note or a mistake, and a source written by guess would enter the library's inventory reports as a fact.

## 3. Parity

None: there is nothing in Koha to compare. Items made from an entry follow the same rules as any other Item.

## 4. Out of scope

- Material the library **sends** in an exchange. It leaves as any withdrawn Item does; the entry records only what came.
- Valuing gifts for accounting. The Item's replacement price can be filled as in any other form.
- A donor's account in the OPAC.

## 5. Tests

1. The rules of items 1 to 4, one by one, and the texts at their limits.
2. A donor is saved, changed, refused when stale, erased and deleted, and the log holds no name, address or contact at any of these steps.
3. A patron who is a donor: exported, anonymized, merged with another who is also a donor, and refused for deletion; the store test that compares the declaration with the schema covers the table.
4. Retention erases a person past the period, and neither an institution, nor a patron, nor a donor within it.
5. The page names no patron to staff who may not see patrons, and refuses without the permission.
6. The papers: what each carries and leaves out, by kind; when there are none; the templates typeset whole and with the least; the refusal and the log when the donor is a patron.
