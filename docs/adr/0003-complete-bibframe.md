# ADR 0003: Complete Library of Congress BIBFRAME without profiles or item types

- **Status:** accepted (mandatory directive from Paulo on 2026-11-14). Replaces decision 3 of [ADR 0002](0002-hub-relationships-and-category.md) (`material_type`) and item 12 of the [bibliographic model](../specs/catalog/bibliographic-model.md) (`extra`).
- **Changed in part:** decision 5, by [ADR 0050](0050-record-templates.md) (Paulo, 2026-12-31). The library may have templates that choose what the form shows, always with "Show all fields".
- **Spec:** [complete-bibframe.md](../specs/catalog/complete-bibframe.md).

## Context

The model was "inspired by BIBFRAME 2.0." It had the right entities, a subset of the properties, its own material category (9 values), an item type inherited from Koha, and forms that displayed a profile per category with the remaining fields behind "expand." Paulo determined that this was insufficient.

## The directive (faithful summary of Paulo's text)

1. Implement the complete, unmodified LC BIBFRAME ontology (`http://id.loc.gov/ontologies/bibframe/`). Preserve every standard property and make every official field accessible beyond the MARC copy.
2. Material type comes from the official classes and lists (`bf:content`, `bf:media`, `bf:carrier`, subclasses of `bf:Work` and `bf:Instance`) in a `<select>` box, including in the grid. Exclude invented abbreviations (BK, RO, GB) and custom profiles.
3. Use lightweight inline SVG icons by semantic category wherever a categorical attribute is selected or displayed: content, carrier and media, agents, audience, genre, item status and usage policy.
4. Include all properties of `bf:Work`, `bf:Instance`, and `bf:Item` in the model, the form (without "expand"), and RDF/XML and Turtle export.
5. Branches have their own registry (`bf:Organization`, `bf:heldBy`). Locations (`bf:sublocation`) and collections are simple lists per branch, with a readable name and a system-generated identifier.
6. Link the lending policy to the item through `bf:usageAndAccessPolicy`, separately from the description.

## Decision

1. The repository holds a pinned ontology file. The list of classes and properties is generated from it. A test verifies completeness at three layers (model, form, export).
2. Pinned version: 3.0.1, as published at the address in the directive.
3. Relational storage uses typed tables for queried data and a statements table for the rest. Remove `extra` and `material_type`.
4. Remove item type from the model. Koha codes live only in a mapping table at the MARC boundary because MARC export is a parity area.
5. Remove per-category profiles and collapsed sections from the forms. *(Changed by [ADR 0050](0050-record-templates.md): the complete form stays, and a library may add templates of its own.)*

## Consequences

- Step 4 of the spec replaces the code-table screens and command (PRs #50 through #52). They keep working until then.
- The interaction spec loses its 80/20 focus inside the editing block, the profiles (§4.2), and "All fields" (§20 item 10). The rest still applies.
- The form becomes long. Fixed section order and keyboard navigation keep it usable.
- Task 2.11 expands (Turtle in addition to RDF/XML) and gains a coverage test.

## Rejected alternatives

- **Keep the subset and expand it gradually without a coverage test:** cannot guarantee that "no property is lost."
- **One column per property:** 231 properties, most of them rare. The statements table stores the same data in a single read.
- **Triple store:** contradicts decision 5 of doc 04 and the directive does not require it.
