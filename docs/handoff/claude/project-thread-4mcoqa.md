# Handoff: writer step for references with orphans (ADR 0022)

## Goal

Paulo (2026-12-20, decision card): a foreign key confirmed over orphans
(`"orphans": "leave_out"`) leaves out orphan item rows (not written) and
orphan link rows (title written without that link); both listed in the
preview. Spec: `import-recipe.md`, "References with orphans".

## Done

- Spec section written (uncommitted at first push).

## Next

1. `ForeignKey.orphans` (enum `Orphans::LeaveOut`), canonical form.
2. Rehearsal: `ReferenceCount` rows/distinct/unresolved_values/orphans,
   offerable within the 5% band; `ItemCount.left_out`; `LinkCount.left_out`.
3. Writer: item index keeps left-out rows; link projection leaves the link
   out; preview counts in CLI JSON and Staff.

## Decisions

- No new recipe version: the field is optional and absent by default.
- The 5% band of `orphans-1` bounds what a person can confirm.

## Dead ends

## How to check

`cargo nextest run -p elzevir-app -E 'binary(/import_recipe/)'`
