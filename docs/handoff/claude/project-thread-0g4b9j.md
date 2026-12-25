# Handoff: W7-01, pull request 1 (module registry and router)

- **Goal:** card `W7-01` of doc 03, slice 1 of 3: a registry of modules, and a router that answers 404 for every address of a module that is off. No migration. Done when the test requests every route of every module as an administrator with the module off and gets the answer of an address that never existed.
- **Decisions:** the repository starts **on** (it is on in every library today; a module that existed before the registry must not disappear with an update). New modules start off. The answer is read from memory shared by all languages.
- **Next:** slice 2 (writer, tasks, reports, API, assistant), slice 3 (table, screen, refusals, Koha switch report).
- **How to check:** `cargo xtask ci`; `cargo test -p xtask`; `cargo test -p elzevir --test modules`.
