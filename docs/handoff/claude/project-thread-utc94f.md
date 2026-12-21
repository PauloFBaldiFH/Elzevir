# T-E10: review of the Koha preference triage

- **Goal:** every one of the 916 preferences ends with a final destination and its reason; `check-sysprefs` passes with nothing in `revisar`; the rate is computed by a command. One pull request per group.
- **Done:** method (`planejada`, `item`, `chave`, `retomada`, `cargo xtask sysprefs-rate`) and group 1 (acquisitions, serials, accounting, logging).
- **Next:** circulation, patrons, catalog and search, OPAC, administration; then the check refuses `revisar` and `fora-v1` without `retomada`.
- **Decisions:** no count is written in a generated file (it would conflict at every merge). `planejada` generates `SysprefDestination::Config`, so no product rule changes. An entry fixed by a delivered item is not touched.
- **Dead ends:** `escolha` cannot be used for a planned choice, because a test of the registry requires an existing choice to name it.
- **How to check:** `cargo xtask ci`, `cargo test -p xtask sysprefs`, `cargo test -p elzevir-app koha`, `cargo test -p elzevir --test koha_switch_page`.
