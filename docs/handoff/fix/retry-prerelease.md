# Prerelease recovery

## Goal
Recover an existing prerelease tag after a packaging failure without changing the tag, signing policy or source commit. Make Tauri failures recognizable in Actions annotations.

## Done
Verified the alpha.4 commit, both failed release attempts and all five successful CLI jobs. Checked concurrent PRs. No overlap.
fa9868203 opened #1274. Wrote the retry contract and Git fixtures. The two positive cases fail before implementation.
97269fbda added the spec and tests. Three selector tests pass. The original tag resolves to 695ec4be1. Implemented shared pinned checkouts, a remote tag check and fixed failure categories.
845fc347c implemented retries. Both workflows pass actionlint. All 67 Python tests pass. Exercised version mismatches, Tauri diagnostics, successful exits and annotation redaction locally.

## Next
Specify and test manual retry validation. Reuse the existing release and desktop jobs with a pinned commit. Check diagnostics and all gates.

## Decisions
A retry must start on main, refer to an existing prerelease tag on its history, and build the same commit everywhere. Verify the tag again before publishing. Never include signing material in annotations.

## Dead ends
The log archive is on a host unavailable to this environment. Actions reports only exit status 1 on all three desktop platforms.

## How to check
Exercise annotated and lightweight tags, invalid refs, unrelated history, a changed target and a desktop version mismatch. Review the workflow diff and run workspace gates.
