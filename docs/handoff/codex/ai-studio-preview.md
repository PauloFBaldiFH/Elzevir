# IA6b circulation preview explanations

## Goal

Explain a successful, authorized Studio circulation comparison in place.
Use only typed cells from that preview. Finish after all checks and normal integration.

## Done

- `c28656f3` added the application calculation. The HTML preview now carries
  localized notes after live authorization. #1006 landed in separate import sections.

- `b85e1a45` added the specification and server tests. Typed counting and unit
  tests now cover omitted labels, zero, empty, malformed, partial and large counts.

- `e40f9a60` opened #1008 in draft. Specification and two red server tests added.
  Both fail on the missing disclosure as expected before implementation.

IA6a #1005 merged at `faf972c1`. Reviewed the roadmap, report spec, architecture
vision, Studio preview, templates and reads. #1006 adds import messages and
re-exports separately. #1007 and #241 have no overlapping files. Main CI is running.

## Next

1. Validate the merged tree. Remove this handoff in the last commit before
   marking ready, then confirm required checks and integration.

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
