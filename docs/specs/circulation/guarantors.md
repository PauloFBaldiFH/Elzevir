# Guarantors (v0)

> Status: v0, task 8.3 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 8, approved by Paulo on 2026-12-04; gap inventory item A10 of the [cutover gaps](../migration/gaps.md)). Based on: [patrons](patrons.md), [fines](fines.md), [checkout](checkout.md), [LGPD](lgpd.md), and Koha's `Koha::Patron` and `Koha::Patron::Relationship`.

A library may register a minor only with an adult who answers for them: the **guarantor**. Koha keeps these links in `borrower_relationships`, each with a relationship from the library's list (`borrowerRelationship`, "father|mother" on the library's copy). The links do three things in Koha: a category may require one, the guarantees' debt may block the guarantor's checkouts, and a guarantee may let the guarantor see what they borrowed. The library's copy has no link today. The switch still brings every one, so the library that starts using them in Koha before the switch keeps them.

Task 8.3 is delivered in four parts:

- **8.3a**: the list of relationships, the categories' rules and the guarantors of a patron, on the desk (items 1 to 9).
- **8.3b**: the guarantees' debt and the family debt at checkout (items 10 to 12).
- **8.3c**: the guarantee lets the guarantor see their loans and fines on the OPAC (items 13 and 14), and the SIP2 patron status counts the family debt (item 12).
- **8.3d**: the switch brings the relationships, the rules, the links and the choices of the guarantees, with the proof on the oracle (item 15).

## 1. Behavior

### Relationships and categories (8.3a)

1. **Relationships.** The library keeps one list of relationships, such as "mother", "father" or "legal guardian": 1 to 100 characters each, at most 50, without repeats. A link names one of them. With an empty list, a link has no relationship, as in Koha with an empty `borrowerRelationship`. The list is edited on the categories screen, one per line; a name already used by a link may leave the list, and the links keep it. The whole list is one field, so its form carries the mark of what it showed: who saves from a page opened before someone else's change is refused, and what they typed stays ([interaction patterns](../interface/interaction-patterns.md), 1.10, item 7).
2. **Category rules.** Each category says whether its patrons may have guarantors: **never** (the default), **allowed** (Koha's `can_be_guarantee`), or **required** (Koha: `ChildNeedsGuarantor` for a category of children or one that `can_be_guarantee`). Separately, it says whether its patrons may **be** guarantors: yes by default; no for a category of minors (Koha refuses a guarantor whose category type is `C`, `child_guarantor`). The Elzevir keeps these per category, where Koha mixes a category type with one global preference.

### The guarantors of a patron (8.3a)

3. **Guarantors.** A patron whose category allows it has up to 5 guarantors. Each is a patron of the library with a relationship, or one person outside the library, by name (1 to 256 characters) and relationship (Koha's `contactname` and `relationship` fields of the guarantee).
3a. **Opening the form.** The form names the patron and who answers for them, so it is logged as an opening of the record (`patrons.view`), as the edit page is.
4. **Rules.** Saving the guarantors (`patrons.set_guarantors`, with patrons permission) replaces them all, and is refused when:
   - the category says never;
   - the category says required and none is left (Koha: `NoGuarantor` and `ERROR_cannot_delete_guarantor`);
   - a guarantor is the patron, is not a patron, or comes twice;
   - a guarantor has guarantors of their own (Koha: `invalid_guarantor`);
   - a guarantor's category does not let its patrons be guarantors (Koha: `child_guarantor`);
   - the patron is a guarantor of someone (Koha: `guarantor_cant_have_guarantors`);
   - a relationship is not in the list, or there is more than one person outside the library.
5. **Category changes.** A patron moved to a category that says never loses their guarantors, as Koha deletes them when the new category cannot be a guarantee. A patron saved in a category that says required with no guarantor is saved, and the patron's page says that a guarantor is missing: Koha refuses the form instead, but the Elzevir sets guarantors on their own form, after the patron exists.
6. **The patron's page** lists the guarantors, each a link to their page with the relationship, and the guarantees, each with their relationship. The edit page has the form of guarantors, with a guarantor found by card number. Guarantors, or what the guarantors see, that someone else changed while the form was open are not saved over ([interaction patterns](../interface/interaction-patterns.md), 1.10, item 7).
7. **Anonymizing** a patron removes their links on both sides, and the name of the person outside the library ([LGPD](lgpd.md)). Before the staff anonymize a guarantor, the form, and the list of requests to erase data, name whom they answer for; a patron of a branch the account does not see is only counted. The daily run never anonymizes a guarantor of someone on file. The export carries the patron's guarantors and guarantees, by card number and relationship.
7a. **Merging** two records of the same person brings the links of the one that goes, on both sides, while the rules of item 4 let the record kept have them, and names on the screen who did not come ([patrons](patrons.md), item 33c).
8. **Audit.** Each change records the patron and how many guarantors they have, without names.
9. **Search.** The staff finds a guarantor by card number, as at checkout; patrons are not in the catalog's index.

### The guarantees' debt (8.3b)

10. **Two limits** per category, in cents, set on the categories screen; empty or zero is off, the default (Koha: `categories.noissueschargeguarantees` and `noissueschargeguarantorswithguarantees`, with the preferences `NoIssuesChargeGuarantees` and `NoIssuesChargeGuarantorsWithGuarantees` where a category has none; the switch brings the preference into each category without its own value, item 15). What they add up is what counts to the limit of loans ([account](account.md), item 8a). The limits of the borrowing patron's category count:
    - **guarantees' debt**: what the patron's guarantees owe;
    - **family debt**: what the patron's guarantors owe, or for a patron without guarantors what the guarantors of their guarantees owe (the patron among them), plus what all those guarantors' guarantees owe, each person counted once (Koha: `Koha::Patron::relationships_debt` with the guarantors and the patron included). A patron with no links has no family debt, and an outside person owes nothing.
11. **At checkout**, a debt above a limit refuses the checkout, or asks the staff to confirm it when the library allows overriding the debt limit; with "every debt asks to confirm", any debt above zero asks (Koha: `DEBT_GUARANTEES` and `DEBT_GUARANTORS` of `CanBookBeIssued`, checked before the patron's own `DEBT`). The debt counted is what blocks a patron's own checkout: their outstanding debits.
12. **SIP2 checkout** goes through the same check: a refusal answers `Issue failed : DEBT_GUARANTEES` (or `DEBT_GUARANTORS`), and a debt that asks answers `Item cannot be issued: DEBT_GUARANTEES`, as in Koha's `C4::SIP::ILS::Transaction::Checkout`. The SIP2 patron status (8.3c) blocks on the family debt as Koha's `C4::SIP::ILS::Patron::new` does: the patron's own debt first (`Patron blocked by fines`); otherwise, where the category sets a family limit, the family debt (`Patron blocked by fines (6) on related accounts`); otherwise the guarantees' debt, told with the patron's own (`... on guaranteed accounts`). The fee amount stays the patron's own debt. **Holds** do not look at these limits, as in Koha.

### What the guarantor sees (8.3c)

13. **The guarantee's choice.** On the OPAC, a guarantee whose guarantor is a patron may let their guarantors see their current loans, and separately their fines and charges (Koha: `privacy_guarantor_checkouts` and `privacy_guarantor_fines`, `opac/opac-privacy.pl`). The staff set the same choices on the patron's guarantors page (`patrons.set_guarantor_view`, with patrons permission). Both are off for a new patron. Koha offers them only where `AllowPatronToSetCheckoutsVisibilityForGuarantor` and its siblings are on, all off by default; the Elzevir always offers them, since nothing is shown until the guarantee or the staff turn one on. The patron's export carries the two choices.
14. **The guarantor's account** on the OPAC has a section for each guarantee who allowed something, by surname: their loans (title, barcode, due date and whether overdue), and what they owe with their account lines (Koha: `relatives` and `relatives_with_fines` of `opac/opac-user.pl` and `opac/opac-account.pl`). The guarantor cannot renew those loans there. A guarantee anonymized or whose link is removed leaves the page.

### The switch (8.3d)

15. **The switch** (`switch-from-koha` and `migrate-koha`) brings, after the patrons:
    - **the relationships** of `borrowerRelationship`, split on `|` and `,` as Koha's form does, trimmed, added after the library's own names; a repeated or too long name, or one beyond the 50, is counted and left out;
    - **each category's rules**: required where `ChildNeedsGuarantor` is on and the category is of children (`category_type` `C`) or `can_be_guarantee`; allowed where only `can_be_guarantee`; never otherwise. A category of children may not guarantee. A category found by name keeps its own rules unless Koha's differ from the default, as with its notices;
    - **each category's limits**: its `noissueschargeguarantees` and `noissueschargeguarantorswithguarantees`, or else the preferences `NoIssuesChargeGuarantees` and `NoIssuesChargeGuarantorsWithGuarantees`, as Koha's `||` reads them; zero or empty is off;
    - **the links** of `borrower_relationships` with their relationship, in Koha's order. A link is counted and left out when the guarantee or the guarantor does not come, when they are the same patron, when the guarantee's category says never, or beyond the 5 guarantors of a guarantee. A former run's link stays;
    - **the person outside the library**: `contactfirstname` and `contactname` with `relationship` of the guarantee, when their category has guarantors; otherwise counted and left out;
    - **the guarantees' choices**, `privacy_guarantor_checkouts` and `privacy_guarantor_fines`.

    The report gives counts only, never a name. Koha's own rules on the links (a guarantor who is a guarantee, or a child) are not checked again: what Koha kept comes. The proof on the oracle (`tools/koha-parity/guarantors-setup.sql`) sets up guarantors and debts on a copy, and checkouts refused for the guarantees' debt and for the family debt are refused alike after the switch.

### Registering a dependent

16. **From the guarantor's record**, "Register a dependent" opens the new patron's form for someone the patron will answer for. It shows to whoever may edit patrons, when the patron's category lets its patrons be guarantors, the patron has no guarantors of their own, and some category has guarantors. A dependent is what Koha calls a guarantee.
17. **The form comes with the guarantor's contact.** The choice `circulation.enrolment.dependent_prefill_fields` (Koha: `PrefillGuaranteeField`) says which fields are copied: surname, e-mail, phone and address. A new library copies the last three, as a new Koha does. The values are a start: the staff may change any before saving, and later changes on either record do not reach the other. A field the library leaves out of its form ([patron form](patron-form.md), item 5) is not copied. Opening the form shows data of the guarantor, so it is logged as an opening of their record.
18. **The form names the guarantor**, with a link to their record, asks the relationship from the library's list (item 1), and offers only the categories that have guarantors.
19. **Saving enrols the patron and links the guarantor in one step** (`patrons.add_dependent`): by the rules of a new patron ([patrons](patrons.md), items 16 to 18d, the possible duplicate included) and by those of item 4. When either is refused nothing is stored, and the form comes back with what was typed, the guarantor and the relationship. The entry shows in the History of both patrons.
20. **The switch** reads `PrefillGuaranteeField`: a field here is copied when Koha copies any of its columns (`surname`; `email`, `emailpro`; `phone`, `mobile`, `phonepro`; the eight of the main address). Copying the e-mail copies both addresses. The alternate address and the alternate contact have no field here and bring nothing.

### The guarantee's notices

21. **A copy of each e-mail notice.** With the choice `circulation.enrolment.copy_to_guarantors` (Koha: `RedirectGuaranteeEmail`), each notice of the queue that goes to a patron by e-mail also goes, in copy, to their guarantors who are patrons, at the address the library's choice picks for a notice of each of them ([patrons](patrons.md), item 76). It is off at first, as in Koha (Paulo, 2026-12-27). A patron without guarantors sees no difference. The copy is in the open: the patron and the guarantors see each other's addresses, as in Koha.
22. **A patron without an address.** The notice goes to the first guarantor linked who has one, and to the others in copy. The patron then counts as one a notice reaches: no paper in its place in the report of notices without an address, no restriction for a notice that did not go, and no warning on their record.
23. **What is not copied.** A message to a branch of the library, a notice on paper, and one to the phone. Neither is what goes at once and not by the queue: the link that recovers a password would let the guarantor into the account ([patron account](../opac/patron-account.md), item 31). A guarantor outside the library has no address here.
24. **A guarantor's address that fails does not stop the notice.** The mail server takes a message for all or for none, so when it refuses the message with its copies for good, the notice goes once more to the patron alone, and what the server says then is what is recorded. An address that does not read as one gets no copy.
25. **What stays.** The notice keeps to how many guarantors it went, and the notice center says so under "Sent". It does not keep who they were nor their addresses: the address of the guarantor who got it in the patron's place is erased when the notice goes, because the notice may outlive the guarantor's record. One that failed keeps the address, which has to be corrected, until it is sent again.
26. **The patron is told.** The Privacy page of a patron with a guarantor in the library says that the guarantor gets the notices, while the choice is on ([patron account](../opac/patron-account.md), item 66). The choice asks for the permission of the privacy policy.

## 2. Edge cases

1. A category that says never: saving a guarantor is refused.
2. A category that says required: removing the last guarantor is refused; a new patron is saved and their page says a guarantor is missing.
3. A guarantor who is the patron, a guarantee, a minor, or repeated: refused.
4. A patron who is a guarantor of someone: getting a guarantor is refused.
5. A relationship not in the list: refused. A relationship that left the list stays on the links that have it.
6. Two people outside the library: refused.
7. Moving a guarantee to a category that says never: their guarantors go.
8. Anonymizing a guarantor: the guarantee loses that guarantor, and keeps the others.
9. A guarantee of two guarantors who also guarantee their sibling: the family debt counts each person once.
10. The family debt with the limit at zero or unset: no check. A negative limit is refused.
11. A guarantee with only a guarantor outside the library: no choice on the OPAC, as nobody could see it.
12. A guarantee who allows only the fines: the guarantor sees what they owe and no loans; the staff may change it.
13. The switch with a link to a patron left out, a self-link, or a guarantee whose category says never: the link is counted and left out.
14. A second run of the switch adds no link, relationship or outside person again.
15. A category whose limit is zero in Koha, with the preference set: the preference's limit comes, as Koha's `||` reads it.
16. The guarantor stops being allowed to guarantee while the form is open: the save is refused with the reason of item 4.
17. The address of the form names a patron who does not exist, or was anonymized: not found.
18. The address names a patron who cannot be a guarantor: the form opens with the reason, and saving is refused.
19. The library copies no field: the form comes empty, and the guarantor is still linked.
20. A guarantor with the same address as the patron, or as another guarantor: one message to that address.
21. The library turns the copy off while notices wait: they go to the patron alone; one already addressed to a guarantor, for a patron without an address, still goes to that one.
22. A notice sent again: it goes to the address and the guarantors of now, and counts again.

## 3. Origin in Koha

- `Koha::Patron::Relationship::store` (`InvalidRelationship`, `DuplicateRelationship`) and `borrowerRelationship`.
- `Koha::Patron::can_be_guaranteed_by`, `add_guarantor`, `is_guarantor`, `is_guarantee`, `is_child`, and the clean-up of `store` on a category change.
- `members/memberentry.pl` (`ERROR_child_no_guarantor`, `ERROR_cannot_delete_guarantor`, `ERROR_guarantor_is_guarantee`, `ERROR_child_is_guarantor`, `ERROR_guarantor_cant_have_guarantors`), and the `contactname` and `relationship` fields.
- `Koha::Patron::is_patron_inside_charge_limits`, `relationships_debt`, and `C4::Circulation::CanBookBeIssued`.
- `opac/opac-user.pl`, `opac/opac-account.pl`, `opac/opac-privacy.pl` and `C4::SIP::ILS::Patron::new`.
- `members/memberentry.pl` (`guarantor_id`, `PrefillGuaranteeField`): the fields named are copied into the new guarantee's form.
- `C4::Letters::_send_message_by_email` (`RedirectGuaranteeEmail`) and `t/db_dependent/Letters.t`. Koha also copies the message to a branch and the link of a password recovery, because both are in its queue, and a guarantor's address that fails makes the whole message fail; items 23 and 24 leave these out.

## 4. Out of scope

- Copying the guarantor's fields when a guarantor is added to a patron already on file: that patron has their own contact, which the copy would replace.
- Koha's category types other than children: the Elzevir has no professional, institutional or statistical patrons.
- `contacttitle` and the alternate contact (`altcontact*`), which are not guarantors.
- Koha's `ChildNeedsGuarantor` check on the patrons' import: the import by spreadsheet (task 8.4) follows item 5.

## 5. Proof on the oracle (8.3d)

On 2026-12-05 the oracle's database was backed up and `tools/koha-parity/guarantors-setup.sql` applied: five fictional patrons, two guarantors with three guarantees (one with a guarantor outside the library), debts of 6.00, 4.00 and 5.00, and category B with limits of 5.00 and 8.00. The copy was dumped and switched, and a desk day of 9 steps ran on Koha: checkouts refused for `DEBT_GUARANTEES`, for `DEBT_GUARANTORS` (a guarantee and a guarantor), and for the patron's own `DEBT`; payments; a checkout that asks to confirm the family debt below its limit (`AllFinesNeedOverride`); and a checkout made once the guarantee paid. The switch brought 1 category that allows guarantors with its limits, 2 relationships, 3 links, 1 outside guarantor and 2 choices. `desk-day` found 9 of 9 steps the same. The backup was restored and the files deleted.
