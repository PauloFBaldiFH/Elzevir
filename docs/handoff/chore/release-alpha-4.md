# Elzevir 0.1.0-alpha.4

## Goal
Prepare the fourth alpha for the CLI and desktop, including the latest Report Studio holdings templates. Publish a prerelease from the tested main commit after validation.

## Done
Confirmed the published alpha.3 tag failed all eight package version checks and carries no assets. Checked concurrent work. PR #241 touches panel snapshots through an independent navigation change. This release updates only the displayed version.
45392e62d opened #1253. Aligned the two workspaces and Tauri. Both targeted tests regenerated their three snapshots and passed. Only version strings changed.

## Next
Align the two Cargo workspaces, lockfiles and Tauri configuration. Regenerate the three affected snapshots, check packaging and run tests before tagging.

## Decisions
Preserve existing tags. The user authorized publishing v0.1.0-alpha.4 after tests. Keep the normal release workflow and verify the published downloads.

## Dead ends
None.

## How to check
Run the pinned workspace gates, installer tests and tools/smoke-release.py. Check that the CLI, desktop, Tauri and tag versions agree.
