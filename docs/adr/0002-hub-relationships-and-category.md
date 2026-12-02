# ADR 0002: Hub, Work relationships, material category, and inventory number

- **Status:** accepted (Paulo approved the entire [architecture vision](../ARCHITECTURE_VISION.md) on 2026-11-12, section B.3). Supplements [ADR 0001](0001-bibliographic-model.md).
- **Spec:** [bibliographic-model.md](../specs/catalog/bibliographic-model.md), items 14 through 18.

## Context

The architecture vision calls for the full BIBFRAME 2.0 chain (Hub → Work → Instance → Item), semantic relationships between Works, a material category that selects the icon and the cataloging field profile, and inventory numbers for Items. The schema from migration 3 had Work, Instance, and Item and lacked all of these additions.

## Decision

1. **`hubs` table** and optional `works.hub_id` column. A Work belongs to at most one Hub. During import, a Hub is created only when task 1.6 makes that decision with a test (uniform title `130`/`240`). Otherwise, it is created manually.
2. **`work_relations` table** with the type stored as a stable `enum` (`WorkRelationKind`), stored in one direction only (the row belongs to the translation, adaptation, or part). The inverse direction ("has translation") is a query through the `work_relations_by_related` index.
3. **`material_type` as a stable `enum`** (`MaterialType`, 9 categories) on the Work and the Instance. An Instance without its own category receives the Work's category when saved. At import, the category comes exclusively from the leader and fields `008`/`007`. Koha item type is a circulation rule rather than a description.
4. **`items.inventory_number`** (inventory number, `952$i`), optional and without a uniqueness constraint, like Koha's `stocknumber`.
5. **`IdentifierKind::Doi` and `Ismn`.**
6. Apply everything through a **new migration** (4), leaving migration 3 intact. The new columns of `works` and `instances` therefore accept null (SQLite cannot add a `NOT NULL` column without a default). Commands always save the category. Reads return `None` only for rows that predate the migration.

## Consequences

- The Wave 2 node canvas and the graph API read Hubs and relationships through numeric joins.
- The cataloging field profile (Wave 1) depends only on `material_type`.
- The database refuses to delete a Work referenced by another. Deleting the referencing Work also deletes its relationships.

## Rejected alternatives

- **One category per record on the Work alone:** cannot represent the digital edition of a printed book.
- **Relationships in both directions:** duplicates data and can lead to divergence.
- **Use item type as category:** mixes lending rules with description. A library can have several item types for books.
