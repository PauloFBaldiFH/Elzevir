# Handoff: RS1-01, the report model (pull request 1 of 2)

- **Goal:** `RS1-01` of doc 03 ("Report Studio: phases R1 to R4"), first slice: the model with Item, Instance, and Work. Done when the model is declared once in `elzevir_app::reports::model`, compared by test with the database schema and with `data/elzevir/personal-data.json`, and specified in `docs/specs/operations/reports.md`.
- **Done:** see `git log`.
- **Next:** pull request 2: Hub, Agent, Subject, and branch; the catalog projections read owner and permissions from the model.
- **Decisions:** catalog entities stay institution-wide, as the projections declare today; a personal field cannot be declared without its permission; labels reuse the messages of the cataloging screens where one exists.
- **Dead ends:** none.
- **How to check:** `cargo nextest run -p elzevir-app -p elzevir-store -p elzevir-web model`, then the checks of `CLAUDE.md`.
