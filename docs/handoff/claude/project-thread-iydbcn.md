# Handoff: privacy policy

- **Goal:** `PRIVACY.md` and `PRIVACY.pt-BR.md`, stating only what the code does, linked in the staff menu and on the patron's Privacy page. Needed for the Microsoft Store.
- **Done:** texts, spec `docs/specs/operations/privacy-policy.md` with the list of connections, links, tests.
- **Next:** run the checks, delete this file, open the pull request ready for review.
- **Decisions:** contact is GitHub issues until Paulo chooses another. Behavior that the policy describes (covers on by default, loans in the change log) is not changed here.
- **How to check:** `cargo test -p elzevir --test privacy_page`, `cargo test -p elzevir-web-templates`, `cargo xtask ci`.
