# Handoff: the backup comes back anywhere, and the notice queue does not stop

- **Goal:** lot 1 of the plan in `AUDIT_OPERACAO_E_DOMINIO.md` (branch `claude/auditoria-operacao-e-dominio`): E-1, E-2, E-3 and E-9, one commit each. Paulo sees what changes and says "aprovo" before the pull request opens.
- **Done:** E-1 (a missing secret stops its channel alone), with its tests, specifications and the operations guide. E-2 and E-3 (`crates/elzevir/src/notice_queue.rs`: one refusal does not hold the others, five days, refused keys, send all again). E-9 (`notice_mail::new_message` gives every e-mail its `Message-ID`).
- **Next:** every check of `CLAUDE.md`.
- **Decisions:** the key is named, never the variable, because somebody may have written the secret there. A stopped WhatsApp does not fall through to SMS, which costs money. No migration: `sent_at` of a pending notice keeps when it was first refused.
- **How to check:** `cargo test -p elzevir --test health_page`, `cargo test -p elzevir --bin elzevir -- config:: notice_`.
