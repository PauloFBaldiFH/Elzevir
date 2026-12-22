# Series and Hubs (v0)

> Status: v0, catalog UX review (Paulo, 2026-12-05: "o que for mais adequado dentro da ontologia"). Based on the vendored BIBFRAME ontology 3.0.1 (`reference/bibframe/bibframe.rdf`), the [MARC21 mapping](marc21-mapping.md) §1.2, and [record creation](record-creation.md), items 23 to 28.

The volumes of a series are separate Works that share a collective title. In BIBFRAME they are not expressions of one Work, so they do not belong in one Hub. Records that put the series title in the uniform title (`240`) used to land in one Hub on import. This spec says how the screen points such a Hub out and turns it into a series.

## 1. Model

1. **Hub** (`bf:Hub`, "an abstract resource that functions as a bridge between two Works") groups the expressions of one Work: the original and its translations, linked by `bf:expressionOf` ([MARC21 mapping](marc21-mapping.md), §1.2). Every Work in a Hub is an expression of the same Work.
2. **Series** (`bf:Series`, a `bf:Work`: "resource with a collective title that applies to a group of separate resources, each of which also has its own title") is what the volumes of a collection share. A Work in a series carries a `bf:relation` whose `bf:relationship` is `series`, whose `bf:associatedResource` is a `bf:Series` with the collective title, and whose `bf:seriesEnumeration` is the volume number. The ontology's `bf:hasSeries` names the same link; Elzevir writes the `bf:Relation` form, as it does for every series it imports (`440`, `830`).
3. Import is unchanged: a uniform title (`130`/`240`) still means a Hub, because MARC says so. A Hub is suspect, not wrong, when its Works disagree with item 1.

## 2. Screen

4. **Warning.** A Hub block whose Works include two with a language in common and different titles shows, under its title, "Different titles in one language: these may be volumes of a series." Titles are compared as the listing sorts them (case, accents and final punctuation ignored). Works without a language are not compared.
5. **"It is a series…"** For catalogers, a Hub block with at least two Works has an "It is a series…" button. It opens a dialog (`GET /equipe/acervo/matriz/{id}/serie`; no session: sign-in page; missing `cataloguing`: 403; unknown Hub: 404) that explains what changes and asks:
   - the **series title**, filled in with the part before ` : ` that every Work title shares (here "Diário de um banana"), otherwise the Hub's title;
   - for each Work of the Hub, in the order the family lists them, its title, its Work number and a **number in the series** field, empty.
6. "Turn into a series" sends `catalog.hub_to_series` (`POST` to the dialog's path, with the session and CSRF token). After it, the page lists each Work as its own family; the first one is opened.

## 3. Command

7. `catalog.hub_to_series` (`CatalogCommand::HubToSeries`) takes the Hub with its `row_version`, the series title, and every Work of the Hub with its `row_version` and its number in the series (or none). In one transaction:
   - each Work leaves the Hub (`works.hub_id` cleared) and keeps its title, classes, statements, authorities, Instances and Items;
   - each Work gets the series relation of item 2 after its other relations, with the number when given;
   - the Hub is deleted, with its statements, classes and place in saved lists; only its number is kept, so it is never given again ([record bin](record-bin.md), item 8);
   - each Work's `row_version` rises and each of its Instances gets a new `row_version` and is reindexed.
8. Refusals, nothing written: unknown Hub (`UnknownHub`, 404); the Hub or a Work changed since the dialog read it (`Stale`, 409); the Works sent are not exactly the Hub's Works (`HubWorksChanged`, 409, "reload"); an empty series title, or a title over 2,000 characters, or a number over 64 characters (422 on the field).
9. The audit log records the command. Each Work's history shows "Series".

## 4. MARC

10. Each Work's records lose the uniform title (`240`, or `130`) that named the Hub, with its language (`$l`), and gain a `440 _0` with the series title in `$a` and the number in `$v`. `440` is the field the import reads as a `bf:Series` (marc21-mapping.md), so the record comes back with the same relation. When the Work's own title differs from the record's title proper, the record keeps a `240` with the Work's title, as any Work without a Hub does.

## 5. Out of scope

- Writing series as `490 1_` with `830` instead of `440`, which MARC 21 made obsolete in 2008: the import reads `830` as a series whose resource is a Hub, so the change belongs to the series mapping as a whole, not to this command.
- Volumes of a series that are also translated (the original volume and its translation): after the change, linking one volume's expressions again goes through "+ Work" on that volume ([record creation](record-creation.md), item 23).
- A warning in the import report: the Hub block shows the warning wherever the records came from.
- Editing the series afterwards (title, numbers): the Work form edits the relation.
