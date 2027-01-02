# Names: their order, and when one is repeated (v1)

> Status: v1 (code quality audit, findings B20 and K3, approved by Paulo on 2026-12-31). Exit class: N2.

A name is put in order and compared the way somebody reads it. "Ávila" is among the names with A, "da Costa" among those with D, and "Cartão" and "CARTAO" are one name.

## 1. Behavior

1. **One rule.** Two names are compared trimmed, without accents and without regard to letter case, whatever the script. Punctuation and the spaces inside count. The rule is one function, `elzevir_domain::names`, and every connection to the database knows it as the order `NAMES`.
2. **Order.** Every list in order of name, and every box to choose from, follows it: patrons (by surname, then by the preferred or the first name), branches, locations, collections, circulation policies, patron categories, vendors, and the registers of every module. So do the lists by title that do not have the filing title at hand. Where a list is by title, the [filing title](../catalog/title-order.md) comes first.
3. **Repetition.** A register that refuses a repeated name refuses one that differs only in accents or letter case. This holds wherever another specification says that a name is unique, or unique "ignoring case": branches, locations and collections (inside a branch), circulation policies, patron categories, additional fields, desks of a branch, groups of branches, cash registers of a branch, articles for sale that are in use, rotations, restriction types, reasons, payment methods, staff profiles, self-check terminals, self-service stations, sign-in providers, repositories and search servers, sheets, label and card designs, images, adjustments, record templates and their lists, spreadsheet models, change templates, saved searches, saved lists, reports and their destinations, and the frequencies and patterns of serials.
4. **Two names already alike stay.** A register may have two such names from before this rule, or from Koha. Nothing stored changes, both are shown, and each can be saved again and have its own accents or case put right. Only a new entry, or one that had another name, is refused. The switch from Koha and the imports bring the names as they were and are not refused by it.

## 2. Edge cases

1. "Público" and "publico" both there: saving "Público" as it is works; a third "PÚBLICO" is refused; renaming "Público" to "publico" is refused, because the other has that very name.
2. An accent written apart from its letter compares as the letter with its accent.
3. Two patrons, two donors or two vendors may have one name. They are people and companies, and the rule only puts them in order.
4. Where a name finds something, as in a spreadsheet of patrons, the page that describes it says how it is looked for.

## 3. Out of scope

- The suggestions of headings while somebody types ([bar suggestions](bar-suggestions.md)) and the groups of reports, where a name that exists is used and not refused, compare as their pages say.
- The order of a custom report is the one the report asks for.
- The names of the pieces of a [kit](../circulation/kits.md), which are not a register.

## 4. Evidence

- `elzevir-domain`, `names.rs`: the order, what is one name, two old names alike, and a property test that it is one order for every text.
- `elzevir-store`, `tests/name_order.rs`: patrons, categories, branches, locations, collections and policies typed out of order are read in order, and a repeated name is refused in each.
- `e2e/odd-library.mjs`, in the walk of every staff screen ([screen conformance](screen-conformance.md), item 4g): no list or box shows eight such names in the order of the letter codes.
- `elzevir-store`, `names.rs`: no query puts rows in order by a name without the order of names.
