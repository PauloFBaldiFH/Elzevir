# Vendors (v0)

> Status: v0, task 10.4a of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 10, approved by Paulo on 2026-12-06 with PR #536). Phase 11 (task 11.2) extends this registry with the acquisitions fields and does not create a second one. Base: [subscriptions](../serials/subscriptions.md), [staff profiles](../operations/staff-profiles.md), [Koha cutover](../migration/koha-cutover.md). Koha 26.05.05: `aqbooksellers`, `aqcontacts`, `Koha::Acquisition::Bookseller` (`contacts`, `subscriptions`, `baskets`, `invoices`), `Koha::REST::V1::Acquisitions::Vendors` (`add`, `update`, `delete`), the vendor screens (`VendorResource.vue`, `VendorContacts.vue`) and the permission `vendors_manage`.

A **vendor** is the company a library buys from or subscribes through: a periodical agency, a bookshop, a publisher. Serials need it to claim late issues (task 10.4c): each claim goes by e-mail to the vendor's contacts that receive serial claims. Acquisitions (Phase 11) order from the same vendors. Vendors are entities of their own, since the LC ontology has none, and the registry holds no institutional codes. Task 10.4a is delivered in four parts:

- **10.4a1**: the vendor and its contacts, their rules, storage, commands and permission (items 1 to 8).
- **10.4a2**: the staff pages (items 9 and 10).
- **10.4a3**: the subscription's vendor (item 11, part a3a), and subscriptions found by vendor (item 12, part a3b).
- **10.4a4**: the switch of `aqbooksellers` and `aqcontacts` (item 13, part a4a), each subscription's vendor (part a4b), and the proof on the oracle (part a4c).

The late run (10.4b) and the claims (10.4c) are specified in [late issues and claims](../serials/late-issues.md).

## 1. Behavior

### The vendor and its contacts (10.4a1)

1. **The vendor.** A vendor has a name (1 to 200 characters, required, as Koha's form requires it), whether it is active, and notes (up to 2,000 characters). A new vendor is active, as Koha's form starts. Two vendors may share a name, as in Koha: a chain can have two offices. Task 11.2 adds the addresses, phone, website, account number, the currencies and taxes of its prices, discount, delivery time, payment method, other names and online interfaces.
2. **Contacts.** A vendor has an ordered list of at most 50 contacts. Each contact has a name, a position, a phone, another phone (each up to 100 characters, as Koha's columns), an e-mail address (up to 254 characters, with text before and after one `@`, as a patron's), notes (up to 2,000 characters), and two flags: **receives serial claims** (Koha: `claimissues`) and **primary for serials** (Koha: `serialsprimary`). Text is trimmed. Task 11.2 adds the acquisitions flags (orders, acquisitions claims and primary for acquisitions).
3. **Empty rows.** A contact row with no text and no flag is dropped when saved, as Koha's form drops a row with no field filled (`checkContactOrInterface`). A row that has only flags is kept, as in Koha, unless rule 4 refuses it.
4. **Contacts that receive claims.** A contact that receives serial claims needs an e-mail address, since a claim is sent by e-mail and could not reach it. Koha accepts such a contact and sends nothing to it; the Elzevir refuses it and names the row. At most one contact is primary for serials: Koha's form unticks the others when one is ticked; the command refuses a second one and names its row, so a hand-made request cannot store two.
5. **Saving.** Saving a vendor writes its fields and replaces its contacts with the list sent, in one transaction, as Koha's `Bookseller::contacts` deletes them and stores the new ones. A vendor changed by someone else since it was read is refused, and staff are asked to read it again (its version).
6. **Inactive vendors.** An inactive vendor stays on what already names it and keeps its contacts; it is not offered for new subscriptions (item 11). Deactivating one is always allowed.
7. **Deleting.** A vendor named by a subscription cannot be deleted; it can be made inactive. The refusal says how many subscriptions name it. Subscriptions name vendors from part 10.4a3 on, which adds this check. Koha refuses with the counts of baskets, subscriptions and invoices (`Vendors.pm`, `delete`, status 409); task 11.2 adds baskets and invoices to this rule. Deleting a vendor deletes its contacts, as Koha's foreign key does.
8. **Permission.** Vendors are managed with the new permission **vendors** (Koha: `vendors_manage`), split out of administration, so every account and profile that had administration keeps the work, as for currencies. Every command goes to `audit_log`.

### The pages (10.4a2)

9. **The list.** `/equipe/aquisicao/fornecedores` lists the vendors by name, with whether each is active and how many contacts it has, and links to each one. Inactive vendors are hidden until "Show inactive vendors" is ticked. A box filters the list by any part of the name, without regard to case or accents, so a library with many vendors finds one quickly. A link adds a vendor. A library without vendors sees a note that says what they are for. The page and the drawer entry need the vendors permission (403 without it).
10. **The vendor's page.** `/equipe/aquisicao/fornecedores/novo` adds a vendor and `/equipe/aquisicao/fornecedores/{id}` shows and changes one (404 for an unknown number), in one form: the name, "Active", the notes, and the contacts as cards in their order. Each card has the six fields and the two flags, and a button that removes it. "Add contact" adds an empty card. Without scripts, the form always ends with one empty card, which is dropped when left empty (item 3). Saving returns to the vendor's page with a line that says it was saved. A refused save keeps everything typed and says the reason, naming the contact by its position ("Contact 2: …"), with that card marked. A vendor changed meanwhile (item 5) asks staff to open it again. Deleting is behind "Delete this vendor", which opens a short warning with a second button; it returns to the list with a line naming the deleted vendor.

### Subscriptions (10.4a3)

11. **The subscription's vendor.** A subscription may name the vendor it is bought through (Koha: `subscription.aqbooksellerid`), optional as in Koha's form. The subscription form offers the active vendors by name, after "No vendor"; an inactive vendor is offered, marked inactive, only to the subscription that already names it, as a retired frequency is ([subscriptions](../serials/subscriptions.md), item 4). The command refuses a vendor that does not exist, and an inactive one that the subscription did not already name, so a hand-made request cannot choose it either. The subscription's page shows the vendor's name, with a link to the vendor's page for staff with the vendors permission. A vendor named by subscriptions cannot be deleted (item 7): the refusal on the vendor's page says how many subscriptions name it and that the vendor can be made inactive instead.
12. **Subscriptions by vendor.** The subscriptions index keeps each subscription's vendor, so the subscriptions list ([subscriptions](../serials/subscriptions.md), item 22) filters by vendor (`fornecedor` in its address) beside the branch, as Koha's serials search does by vendor name (`serials-search.pl`). The filter lists every vendor by name, inactive ones marked, so a library still finds the subscriptions of a vendor it stopped using; a library without vendors does not see it. The index holds the vendor's number, not its name, so renaming a vendor needs no reindex. The vendor's page says how many subscriptions name it, linked to the list filtered by the vendor in every state, or that none does; staff who cannot see subscriptions do not get the line.

### The switch from Koha (10.4a4)

13. **Koha's vendors.** `migrate-koha` and `switch-from-koha` bring every row of `aqbooksellers` with its `aqcontacts` before the serial subscriptions, so each subscription finds its vendor (part a4b). Koha's number stays at the edge (`koha_keys`), so switching again finds each vendor it brought, still there, and leaves it as it is; deleting a vendor forgets its Koha number, so a later switch brings it anew. The vendor keeps its name, notes and whether it is active (`active` 1; `NULL` and 0 are inactive, as Koha's vendor list shows them); its contacts come in Koha's order (`id`) with name, position, phone, other phone (`altphone`), e-mail, notes and the two serials flags (`claimissues`, `serialsprimary`). What Koha allows and the rules of items 1 to 4 do not is fitted, never refused, and counted in the report by Koha number:
    1. A vendor without a name is left out, so a subscription that names it comes without a vendor. A name over 200 characters and notes over 2,000 are cut.
    2. A contact text over its limit is cut. An e-mail address that item 2 does not accept (for example two addresses in one field) is left off the contact; so is the claims flag of a contact without an address (item 4). After the first contact primary for serials, the flag of the others is left off. Contacts after the 50th, and contacts left with nothing (item 3), do not come.
    3. What the Elzevir holds from task 11.2 on is only counted: the vendor's addresses, phone, fax, website, account number, type, prices and taxes, discount, delivery time, external number and payment method, the contacts' fax and acquisitions flags. Task 11.2 brings them for the vendors a switch already brought, through the same Koha numbers.

    The report names vendors only by Koha number and counts the rest: a contact's name or address never reaches it.

    Each Koha subscription then takes the vendor its `aqbooksellerid` names, inactive or not, as staff could keep it (item 11). A vendor the switch did not bring (left out, or missing from the dump) leaves the subscription without one, and the report names the subscription and the vendor by Koha number (part a4b). A subscription an earlier switch brought is left as it is.

## 2. Out of scope

- The acquisitions fields of task 11.2 (item 1) and the acquisitions flags of contacts (item 2).
- Koha's contracts (`aqcontract`), vendor issues (`aqbookseller_issues`) and extended attributes; they arrive with task 11.2 if Phase 11 needs them.
- A search index of vendors: the registry is short and the list filters it on the page, like currencies and funds; staff search subscriptions by vendor through the subscriptions index (item 12).

## 3. Tests

1. A vendor with two contacts is stored and read back, contacts in the order given; saving it again with one contact leaves one.
2. A contact row with nothing typed is dropped; one with only "primary for serials" ticked is kept.
3. A contact that receives serial claims without an e-mail address is refused, naming its row; so are an address without `@` and a second primary contact for serials.
4. A name of 201 characters, an empty name, a 51st contact and notes of 2,001 characters are refused.
5. Saving with an old version is refused; reading again and saving works.
6. Deleting a vendor deletes its contacts; deleting an unknown vendor is refused.
7. Staff without the vendors permission are refused every vendor command; accounts with administration before the migration have it after.
8. Through the server: the list hides inactive vendors until asked and filters by name without accents; a staff member without the permission gets 403 on the list, the form and a post; a new vendor with two contacts is saved and shown; a claims contact without an e-mail is refused, the typed values kept and the contact named; a stale save is refused; deleting asks a second click and returns to the list; an unknown vendor is 404.

9. A subscription saved with a vendor reads back with it, and without one when the form leaves it out; an unknown vendor is refused; an inactive vendor is refused for a new subscription, and for one that named another vendor, but kept by the subscription that already named it; deleting a subscription leaves its vendor.
10. Deleting a vendor that two subscriptions name is refused with the count 2; once the subscriptions name no vendor, it is deleted.
11. Through the server: the subscription form lists the active vendors and not the inactive ones, except the one the subscription names, marked inactive; a subscription saved with a vendor shows its name on its page, linked for staff with the vendors permission; deleting a vendor in use shows the refusal with the count on the vendor's page.

12. The subscriptions index finds a subscription by its vendor, alone or with words, and none for a vendor no subscription names; a subscription without a vendor matches no vendor.
13. Through the server: the subscriptions list filtered by a vendor shows only its subscriptions; the vendor's page links to them with their count, says so when none names it, and has no such line for staff without a subscription permission.

14. A Koha vendor with three contacts comes with its name, notes and active flag, contacts in Koha's order with their fields and serials flags; `active` `NULL` comes inactive; switching again leaves it as it is, and brings it anew once deleted, even when a vendor added meanwhile took its row number.
15. A vendor without a name is left out; a long name and long notes are cut; an address with two `@`, a claims flag without an address, a second primary for serials and a 51st contact are left off and counted; the report counts the fields kept from task 11.2 on and names no contact.
16. A Koha subscription naming a switched inactive vendor comes with it, and the vendor is no longer in the report's list of values not kept; one naming a vendor that did not come comes without one, and the report names both numbers.
17. On the oracle: fictional vendors stored through Koha's own `Koha::Acquisition::Bookseller` and `contacts` (`tools/koha-parity/vendors_switch.pl`, in a transaction rolled back at the end, next ids put back), recorded in `koha-vendors-oracle.sql`, switch to the same vendors and contacts, fitted as item 13 says (part a4c). Koha's code stores what the registry fits: an empty name, `active` `NULL` when not given, two addresses in one field, a claims contact without an address, two contacts primary for serials, and a contact with only a fax.

## 4. Sources

- `installer/data/mysql/kohastructure.sql`: `aqbooksellers`, `aqcontacts`.
- `Koha/Acquisition/Bookseller.pm`: `contacts` (replaces the list in one transaction), `subscriptions`, `baskets`, `invoices`.
- `installer/data/mysql/kohastructure.sql`: `subscription.aqbooksellerid` (nullable; its foreign key sets it to NULL if the vendor goes, which `Vendors.pm` prevents for subscriptions), and `serials/subscription-add.pl` with `subscription-add.tt` (the vendor is optional; Koha searches it in a pop-up).
- `Koha/REST/V1/Acquisitions/Vendors.pm`: `delete` refuses a vendor with baskets, subscriptions or invoices.
- `koha-tmpl/intranet-tmpl/prog/js/vue/components/Vendors/VendorResource.vue` (name required, active by default, `checkContactOrInterface`) and `VendorContacts.vue` (one primary contact of each kind).
