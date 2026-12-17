# Handoff: ADR 0015, executable import recipe (step 4k)

## Goal

Propose ADR 0015 for roadmap step 4k (read-only executable recipe: source
description plus a separate BIBFRAME mapping, one header thesaurus). Done
when Paulo accepts or rejects the ADR; code comes in later pull requests.

## Done

- Branch cut from `origin/main` after #1041.

## Next

1. Write `docs/adr/0015-executable-import-recipe.md` (status: proposed).
2. Open the pull request as a draft and ask Paulo to approve.
3. After approval: mark the ADR accepted and remove this file.

## Decisions

- One ADR pull request first, because the recipe is a new public contract
  (roadmap part D, step 4k: "spec and ADR").

## Dead ends

None yet.

## How to check

```sh
cargo xtask ci
```
