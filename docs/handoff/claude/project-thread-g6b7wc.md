# Handoff: W2-26 PR 1, the patron changes their password while signed in

## Goal

Evolution roadmap item W2-26, PR 1 of 3 (lane C of wave 2): `GET`/`POST /conta/senha/trocar`
with the current password, the new one twice, Koha's `OpacPasswordChange` as
`[opac] password_change` (on by default). Spec: `docs/specs/opac/patron-account.md`,
items 59 to 63. Proof: tests in `crates/elzevir/tests/` against the running server. No
migration, no new permission.

## Done

- Spec items 59 to 63.

## Next

1. App `elzevir_app::own_password` (port `OwnPasswords`, `change`, refusals).
2. Command `PatronCommand::ChangeOwnPassword` (kind `patrons.change_own_password`):
   commands.rs kind and audit payload, audit_entities (app and store), store dispatch,
   Fluent `trail-patrons-change-own-password`.
3. Store impl of `OwnPasswords` (patron_desk.rs).
4. Web: `opac_password_change.rs`, template, link on `/conta`, end other sessions,
   `WebConfig::password_change`, config `[opac] password_change`, main.rs wiring,
   `import-koha-prefs` for `OpacPasswordChange` 0, sysprefs triage entry.
5. Tests, checks, delete this file, open the PR ready.

## Decisions

- Wrong current password counts toward the per-card limit (item 7); other sessions of the
  patron end (item 63). Both differ from Koha on purpose.

## Dead ends

- (none yet)

## How to check

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo nextest run -p elzevir -E 'test(/own_password/)'
cargo xtask ci
```
