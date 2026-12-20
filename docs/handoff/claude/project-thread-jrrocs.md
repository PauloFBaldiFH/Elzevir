# Handoff: W1-8a PR 2b (file values reach the single resolution)

**Goal:** the `[circulation]` choices of `elzevir.toml` reach the store once
(`StoreConfig.circulation: CirculationFile`) and every operation reads them from
`CirculationPolicy::resolve`, each with its `Source`; requests stop carrying them.
Done when the full suite passes with no scenario re-recorded.

**Done:** domain `Source`/`Resolved`/`CirculationFile`; writer hands the file to
`WriteTx::circulation_policy`; store functions take `&CirculationPolicy`;
`RenewRequest.base`, `CheckinRequest.record_local_use` and `AutoRenew { base, notices }`
removed; binary `open_store_with` for serve, desk-day, auto-renew-koha, parity-koha,
due-notices-koha; spec items 9-11 of `docs/specs/operations/policy-choices.md`.

**Next:** full suite, delete this file, open PR ready. Then PR 3 (migration).

**Decisions:** `long_overdue` stays out (W1-8b). Web values still in `WebConfig`,
filled from `Loaded::policy()` (same resolution).

**How to check:** `cargo nextest run --workspace`, `cargo xtask ci`.
