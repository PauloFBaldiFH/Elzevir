# IA6b circulation preview explanations

## Goal

Explain a successful, authorized Studio circulation comparison in place.
Use only typed cells from that preview. Finish after all checks and normal integration.

## Done

- IA6a #1005 merged at `faf972c1`. #1007, #1009 and #241 currently use
  separate paths.
- `e40f9a60` opened draft #1008. `b85e1a45` added the specification and two
  failing HTTP tests. `c28656f3` added typed subtotals and unit tests.
- `5b9308a1` wired localized HTML notes. `a103e7f1` integrated #1006 with
  separate import keys. 33 targeted tests, cargo-deny, BIBFRAME extraction,
  62 Python tests and Chromium passed. Keyboard disclosure made no request,
  edits preserved the last snapshot and 1,001 branches triggered both notices.

## Next

1. Check the remaining gates and workspace nextest. Recheck main and open work.
2. Remove this handoff in the final commit. Push before marking ready.
3. Monitor required checks and confirm integration.

## Decisions

Use the ordinary HTML preview after authorization. No provider, extra query,
new persistence or new permission. Distinguish filtered and truncated scopes.
Keep terms tied to the rendered period and snapshot even after form edits.
The single ReportStudio constructor is in report_studio/mod.rs. No external
workspace constructors or deserializers. Keep the report engine ports intact.

## Dead ends

None yet.

## How to check

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
cargo deny check
cargo nextest run --workspace --all-targets --locked --no-fail-fast
git diff --check origin/main...HEAD
```

Test English and Brazilian Portuguese, keyboard access, empty and truncated
previews, reordered fields, revoked access and downloads.
