# Restore validation guidance

## Goal

An operator can distinguish an unreadable source, unavailable temporary storage, insufficient temporary space, a newer format and a checksum mismatch before any replacement.

## Done

Read both archive verification paths, the personal and managed restore flows, the terminal renderer and #241. The shared reader checks declared bytes with a 16 MiB margin and enforces format limits, but the panel collapses these reasons into a generic retry.

Added compact bilingual tests at 80×18 and 80×24. The first missing notice fails as expected. Added a collector test with real Zstandard archives, a valid prior review and a check that no job is submitted. Dependency checks passed.

The collector reproduced the old generic notice. Added typed archive errors, private scratch creation and space checks, static panel notices and translations. Both compact sizes and all 19 restore-filtered binary tests now pass. The 64 Python tests passed.

Exercised all five notices in both languages with temporary fixtures in a Linux PTY. The database and configuration were unchanged. First-use and personal recovery passed. Extracted the notice selection after Clippy caught the draw function length. The version notice now names the Updates tab. The compact test checks above the file button, so the footer cannot hide a missing notice.

The final wording passed all 82 panel tests and 10 disposable PTY checks. The same ten cases over local OpenSSH produced byte-identical screenshots. Both successful restore paths passed with a new sign-in and IPC after restart. Pass only the I/O error kind to the classification helper to satisfy pedantic Clippy.

## Next

Finish workspace checks and remove this file before marking ready.

## Decisions

Keep the existing reader, lock and restore transaction. Expose only static message keys. A free-space measurement is a preliminary check on the temporary volume and cannot reserve space.

## Dead ends

Never infer archive authenticity from an unencrypted manifest or report a failed restore as successful.

## How to check

Run the panel and binary tests, tools/panel/capture_restore.py, and the workspace checks in CLAUDE.md. Confirm that validation failures revoke a previous review without submitting a job.
