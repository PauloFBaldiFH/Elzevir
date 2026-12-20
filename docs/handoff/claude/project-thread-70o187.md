# Handoff: W1-5b PR 2a (pending counts on the hub pages)

**Goal:** the Circulation and Patrons hub pages show a "Pending" section with counts that
open their work lists (interface §22 item 19), each count read through its domain's reading
port and equal to the list as it opens, with no patron named. Recent screens (PR 2b) and the
other hubs' counts (PR 2c) follow.

**Done:** registry `pending` list, xtask validation and codegen (`PENDING`), app ports
`CirculationPending`, `PatronsPending`, `HubPending`; store implementations in
`crates/elzevir-store/src/pending.rs`; hub page section; spec §22 item 19; tests in store
`holds_to_pull`, `notices`, `patron_details` and web `waiting_holds_page`,
`patron_details_page`, `holds_to_pull`; measure extended.

**Next:** full checks, delete this file, open the PR ready.

**Decisions:** overdue stays off the hub (no work list of its own); transfers to receive wait
for the active branch of W2-02 (the list is per receiving branch).

**How to check:** `cargo nextest run -p elzevir-store -p elzevir --test holds_to_pull --test
notices --test patron_details --test waiting_holds_page --test patron_details_page`.
