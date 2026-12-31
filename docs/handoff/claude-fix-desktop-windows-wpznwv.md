# Handoff: Desktop check on Windows

- **Goal:** the `Desktop` workflow passes on Windows, macOS, and Linux.
- **Done:** `settle` in `desktop/src/journal/mod.rs` no longer trips
  `clippy::unnecessary_wraps` on Windows, where its only fallible line was
  compiled out (run 52655721682).
- **Next:** run `desktop.yml` by hand on this branch, fix whatever the Windows
  tests show (they had not run since 2026-12-19), delete this file, open the
  pull request.
- **Decisions:** `cfg!(unix)` instead of an `#[allow]`, so both systems compile
  the same function.
- **Dead ends:** none.
- **How to check:** `gh api -X POST repos/{owner}/{repo}/actions/workflows/desktop.yml/dispatches -f ref=claude/fix-desktop-windows-wpznwv`
