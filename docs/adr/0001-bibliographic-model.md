# ADR 0001: BIBFRAME-inspired relational bibliographic model

- **Status:** accepted (decisions 4 and 5 in [doc 04](../architecture/04-decisions.md), Paulo, 2026-11-12). This record details the table structure proposed in task 1.5.
- **Spec:** [bibliographic-model.md](../specs/catalog/bibliographic-model.md).

## Context

Koha stores the bibliographic record as MARCXML and extracts a few columns from it. This ties screens, search, and reports to MARC. BIBFRAME 2.0 separates Work, Instance, and Item, but it is an RDF vocabulary, and the MARC → BIBFRAME → MARC conversion loses information.

## Decision

1. **Typed tables for Work, Instance, Item, Agent, and Subject**, without a triple store. RDF BIBFRAME is an export format only.
2. **Keep the original MARC** for each Instance, byte for byte. Exporting an unedited record returns the original.
3. **One Work per imported record in v1.** The schema supports multiple Instances per Work. Merging Works will be a tool with human review.
4. **Vocabularies as numeric identities.** Branches and item types have their own tables. Other codes go into a `terms` table by vocabulary. Fixed types use an `enum` with stable numbers.
5. **Agents and Subjects are unique entities** by type and heading. Ordered join tables link them to Works.
6. **Use columns for queried data and JSON `extra` for the rest.**

## Consequences

- Listing "everything by this author" or "everything about this subject" uses a join on a number without reading MARC.
- Import must resolve headings and codes to numbers (one batch at a time, task 1.7).
- Editing a record in Elzevir requires regenerating MARC from the model for the fields it understands (task 1.6). Until then, only the "unedited" path is lossless.
- Without authority control in v1, headings with different spellings become different Agents.

## Rejected alternatives

- **MARC in the core, as in Koha:** preserves the problem that motivated the project.
- **RDF triple store in SQLite:** simple queries become slow and the code becomes hard to read.
- **One text column per code** (language, item type): repeats text across millions of rows and makes renaming a code expensive.
