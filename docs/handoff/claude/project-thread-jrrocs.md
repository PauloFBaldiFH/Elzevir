# Handoff: W1-8a PR 4 (choices screen, impact preview, history, reversal)

**Goal:** the institutional choices of `data/elzevir/policy-choices.json` get a screen under
Administration (hub `administration`, kind `policy`), with value, source, impact preview,
last change with undo (reversal = a new Save of the old value), and a History page for
Settings id 3 (`CIRCULATION_SETTINGS`). Done = screen + tests + spec items + all checks.

**Done:** app port `CirculationSettingsStore`, `Impact`, `LastChange`, `last_change`;
store impl (`circulation_settings.rs`).

**Next:** web handler + template + Fluent, registry lines, History page (`one!` macro in
`entity_trail.rs`), trail sentences, wiring in `main.rs`, spec items 17-20, integration
tests, checks, delete this file, open ready.

**Decisions:** preview counts open loans whose due date falls after / at the patron's
enrolment end; recorded loans never change.

**How to check:** `cargo nextest run --workspace`, `cargo xtask ci`, clippy, fmt, deny.
