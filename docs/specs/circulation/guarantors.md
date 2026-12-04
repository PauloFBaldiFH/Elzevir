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

1. **Relationships.** The library keeps one list of relationships, such as "mother", "father" or "legal guardian": 1 to 100 characters each, at most 50, without repeats. A link names one of them. With an empty list, a link has no relationship, as in Koha with an empty `borrowerRelationship`. The list is edited on the categories screen, one per line; a name already used by a link may leave the list, and the links keep it.
2. **Category rules.** Each category says whether its patrons may have guarantors: **never** (the default), **allowed** (Koha's `can_be_guarantee`), or **required** (Koha: `ChildNeedsGuarantor` for a category of children or one that `can_be_guarantee`). Separately, it says whether its patrons may **be** guarantors: yes by default; no for a category of minors (Koha refuses a guarantor whose category type is `C`, `child_guarantor`). The Elzevir keeps these per category, where Koha mixes a category type with one global preference.

### The guarantors of a patron (8.3a)

3. **Guarantors.** A patron whose category allows it has up to 5 guarantors. Each is a patron of the library with a relationship, or one person outside the library, by name (1 to 256 characters) and relationship (Koha's `contactname` and `relationship` fields of the guarantee).
4. **Rules.** Saving the guarantors (`patrons.set_guarantors`, with patrons permission) replaces them all, and is refused when:
   - the category says never;
   - the category says required and none is left (Koha: `NoGuarantor` and `ERROR_cannot_delete_guarantor`);
   - a guarantor is the patron, is not a patron, or comes twice;
   - a guarantor has guarantors of their own (Koha: `invalid_guarantor`);
   - a guarantor's category does not let its patrons be guarantors (Koha: `child_guarantor`);
   - the patron is a guarantor of someone (Koha: `guarantor_cant_have_guarantors`);
   - a relationship is not in the list, or there is more than one person outside the library.
5. **Category changes.** A patron moved to a category that says never loses their guarantors, as Koha deletes them when the new category cannot be a guarantee. A patron saved in a category that says required with no guarantor is saved, and the patron's page says that a guarantor is missing: Koha refuses the form instead, but the Elzevir sets guarantors on their own form, after the patron exists.
6. **The patron's page** lists the guarantors, each a link to their page with the relationship, and the guarantees, each with their relationship. The edit page has the form of guarantors, with a guarantor found by card number.
7. **Anonymizing** a patron removes their links on both sides, and the name of the person outside the library ([LGPD](lgpd.md)). The export carries the patron's guarantors and guarantees, by card number and relationship.
8. **Audit.** Each change records the patron and how many guarantors they have, without names.
9. **Search.** The staff finds a guarantor by card number, as at checkout; patrons are not in the catalog's index.

### The guarantees' debt (8.3b)

10. **Two limits** per category, in cents, set on the categories screen; empty or zero is off, the default (Koha: `categories.noissueschargeguarantees` and `noissueschargeguarantorswithguarantees`, with the preferences `NoIssuesChargeGuarantees` and `NoIssuesChargeGuarantorsWithGuarantees` where a category has none; the switch brings the preference into each category without its own value, item 15). The limits of the borrowing patron's category count:
    - **guarantees' debt**: what the patron's guarantees owe;
    - **family debt**: what the patron's guarantors owe, or for a patron without guarantors what the guarantors of their guarantees owe (the patron among them), plus what all those guarantors' guarantees owe, each person counted once (Koha: `Koha::Patron::relationships_debt` with the guarantors and the patron included). A patron with no links has no family debt, and an outside person owes nothing.
11. **At checkout**, a debt above a limit refuses the checkout, or asks the staff to confirm it when the library allows overriding the debt limit; with "every debt asks to confirm", any debt above zero asks (Koha: `DEBT_GUARANTEES` and `DEBT_GUARANTORS` of `CanBookBeIssued`, checked before the patron's own `DEBT`). The debt counted is what blocks a patron's own checkout: their outstanding debits.
12. **SIP2 checkout** goes through the same check: a refusal answers `Issue failed : DEBT_GUARANTEES` (or `DEBT_GUARANTORS`), and a debt that asks answers `Item cannot be issued: DEBT_GUARANTEES`, as in Koha's `C4::SIP::ILS::Transaction::Checkout`. The SIP2 patron status shows the family debt in the fee amount and blocks on it (Koha: `C4::SIP::ILS::Patron`, "on related accounts"), delivered with 8.3c. **Holds** do not look at these limits, as in Koha.

### What the guarantor sees (8.3c)

13. **The guarantee's choice.** On the OPAC, a guarantee may let their guarantors see their loans, and separately their fines (Koha: `privacy_guarantor_checkouts` and `privacy_guarantor_fines`, shown when `AllowPatronToSetCheckoutsVisibilityForGuarantor` and `AllowPatronToSetFinesVisibilityForGuarantor` are on). The staff may set the same choices on the patron's form. Both are off for a new patron.
14. **The guarantor's account** on the OPAC shows the loans, and the fines, of each guarantee who allowed it.

### The switch (8.3d)

15. The switch brings the list of relationships, each category's rules and limits, the links and the outside person of each guarantee, and the guarantees' choices. A link to a patron who does not come is counted and left out. The proof on the oracle sets up guarantors and debts on a copy, and a checkout refused for the guarantees' debt is refused alike.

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

## 3. Origin in Koha

- `Koha::Patron::Relationship::store` (`InvalidRelationship`, `DuplicateRelationship`) and `borrowerRelationship`.
- `Koha::Patron::can_be_guaranteed_by`, `add_guarantor`, `is_guarantor`, `is_guarantee`, `is_child`, and the clean-up of `store` on a category change.
- `members/memberentry.pl` (`ERROR_child_no_guarantor`, `ERROR_cannot_delete_guarantor`, `ERROR_guarantor_is_guarantee`, `ERROR_child_is_guarantor`, `ERROR_guarantor_cant_have_guarantors`), and the `contactname` and `relationship` fields.
- `Koha::Patron::is_patron_inside_charge_limits`, `relationships_debt`, and `C4::Circulation::CanBookBeIssued`.
- `opac/opac-user.pl` and `opac/opac-privacy.pl`.

## 4. Out of scope

- Koha's category types other than children: the Elzevir has no professional, institutional or statistical patrons.
- `contacttitle` and the alternate contact (`altcontact*`), which are not guarantors.
- Koha's `ChildNeedsGuarantor` check on the patrons' import: the import by spreadsheet (task 8.4) follows item 5.
