# Handoff: cataloguing stage 1 (branch `claude/project-thread-v4fnhu`)

- **Goal:** the six pull requests of stage 1 of the cataloguing study, one at a time, approved by Paulo on 2026-12-31. The study, in Portuguese at Paulo's request, is `AUDIT_BIBFRAME_FRAMEWORKS.md` at commit `686e8051`; it does not go to `main`. This branch now holds PR 1 (AUTOR-2): linking a place of publication must not replace the text of the publication.
- **Done:** see the commits of the branch.
- **Next:** checks, draft pull request, ready. Then PR 2 (LEIT-1: a patron's value in a field of another category is kept), PR 3 (coverage of MARC fields and the import warning), PR 4 (type of provision and identifier rows), PR 5 (roles in the OPAC), PR 6 (MARC export warning, BF-10, BF-12 and three deviations, which Paulo sees before they are recorded).
- **Decisions:** no authority link for places yet: that is PR 30 of the plan. An Instance with a different place is refused with the text it has; an empty or blank one is filled.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir --test opac place_of_publication`, `cargo test -p elzevir-web --test staff_catalog links_an_authority`.
