# Handoff: T-E8, align the Koha reference with the oracle

Branch `claude/project-thread-5csjem`. Roadmap card `T-E8` (doc 03, "Evolution roadmap (v7.5 audit)"). Exit class N3.

## Goal

`reference/koha` and `koha-lock.json` pin the Koha version the oracle runs. The scenarios of the touched
areas are recorded again and compared; every difference is either a Koha behavior change (port the rule,
failing test first) or recording noise, or an approved deviation. Slices: PR 1 (submodule, lock,
generated inventory, triage, and the version-checked recording), PR 2 (re-record and compare the other
`scenarios/circulacao/` recordings), PR 3+ (one ported rule per PR), final PR (version mentions in
`CLAUDE.md` and architecture docs).

## Done

- 2026-12-19: the oracle runs `koha-common 26.05.06-1` (package query over SSH; staff page assets
  carry `26.0506000`). Upstream tag `v26.05.06-1` is commit `c1c966b62dab` and is the latest 26.05 tag.
- PR 1 work (this commit): submodule and `koha-lock.json` at `v26.05.06-1`; `extract.pl` regenerated
  `sysprefs.json` (`AmazonLocale` renamed `AmazonLocaleTld`, new `SCOLoadHoldsByDefault`) and
  `marc21_framework.json` (new subfields 1xx/2xx/3xx/8xx and one relabel, from the MARC21 framework
  update in 26.05.06); `cargo xtask codegen`; triage entries; `KOHA_REFERENCE` test value;
  `vencimento-emprestimo-padrao.koha.json` re-recorded with `oracle-record` in `-03:00`.
- Checks on 2026-12-19: `cargo fmt`, `clippy`, `cargo xtask ci`, `cargo nextest run --workspace`
  (4682 passed). `cargo deny check` was not run locally (tool not installed); CI runs it.

## Next

1. Paulo reviews and merges PR 1 (#1278); restart this branch from `main` afterwards.
2. PR 2: re-record the other `scenarios/circulacao/*.koha.json` with their recorders
   (`tools/{checkout,checkin,holds,fines,circ-rules,sip2}-recorder/`), diff against the old ones,
   classify each difference.
3. PR 3+: for `C4/Reserves.pm`, `C4/Circulation.pm` and `C4/SIP/Sip/MsgType.pm` changes, failing test
   then the rule, or a deviation approved by Paulo.
4. Final PR: version mentions (`CLAUDE.md`, `reference/README.md`, `docs/known-deviations.md`, specs).

## Decisions

- `SCOLoadHoldsByDefault` gets destination `revisar`, like its self-checkout siblings
  (`SCOLoadCheckoutsByDefault` and the others). Deciding the self-checkout group is T-E10's work.
- `AmazonLocaleTld` keeps the destination of `AmazonLocale` (`fora-v1`).
- PR 1 must carry the re-recording of `vencimento-emprestimo-padrao`: it is the only recording that
  `replay::check` compares with the pinned version, so bumping the lock without it turns CI red.
- The oracle records in `America/Sao_Paulo` (Paulo, 2026-12-19). It was found in UTC after the
  2026-12-17 upgrade; Paulo set the system time zone back, and `C4::Context->tz` was checked before
  the recording in this PR. Check it again before every recording session.

## Dead ends

- `sudo koha-shell library -c ...` is refused on the VM; feed the command on standard input instead.

## How to check

```sh
git submodule update --init --depth 1 reference/koha
perl tools/koha-extractor/extract.pl --check
cargo xtask codegen --check && cargo xtask check-sysprefs
cargo test -p elzevir-data -p elzevir-scenarios
```
