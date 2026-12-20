# Handoff: W1-8a, the choice registry, single resolution and `ReturnBeforeExpiry`

## Goal

Roadmap card `W1-8a` (doc 03, evolution wave 1, group 1B.1), designed by
[ADR 0021](../../adr/0021-single-policy-resolution.md). Five pull requests,
one at a time, each from the latest `main`:

1. The choice registry `data/elzevir/policy-choices.json` and its generated
   code, with no consumer.
2. The single resolution (`elzevir_domain::policy` plus one store read),
   changing no value; the 13 circulation scenarios and the `koha-*` proofs
   pass without re-recording.
3. Migration `circulation_settings`, the command, `ReturnBeforeExpiry` in the
   domain.
4. The screen: one card per choice, impact preview, History, reversal.
5. The Koha switch (`MigrateKoha`) and the oracle scenario at both values
   (`OVERRIDE_SYSPREF_ReturnBeforeExpiry`; the oracle must be on).

Exit class N3. Pull requests open ready (not draft) only when complete, with
this file deleted in the last commit.

## Done

- PR 1 in progress on this branch.

## Next

- PR 1: registry JSON, `xtask/src/policy_choices.rs` (read, validate,
  generate), hand-written types in `elzevir-data`, spec
  `docs/specs/operations/policy-choices.md`, Fluent messages.

## Decisions

- Effects reuse lane 4's vocabulary: `RuleEffect` becomes an alias of a
  generic `DeclaredEffect` in `elzevir-data`, so rules and choices share one
  type.

## Dead ends

None yet.

## How to check

```sh
cargo xtask codegen --check
cargo nextest run -p elzevir-data -p xtask
cargo xtask ci
```
