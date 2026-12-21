# Handoff: lane 18, W2-36 identity port

- **Goal:** every sign-in asks one identity port; the existing sign-in tests pass unchanged.
- **Done:** spec `docs/specs/operations/identity.md`, port `crates/elzevir-app/src/identity.rs`, entries in web, API and SIP2.
- **Next:** run every check, delete this file, open the pull request ready.
- **Decisions:** `staff::log_in` and `patron_account::log_in` stay as the local provider, so their tests do not change; admission is `StaffAccount::admitted`.
- **How to check:** `cargo nextest run --workspace`, `cargo xtask ci`.
