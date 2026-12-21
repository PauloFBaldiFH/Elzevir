# Handoff: W2-25 PR 1, the notice center

- **Goal:** `/equipe/circulacao/central-de-avisos` shows the notices by state and channel, why a failed one failed, sends one again, and says whether the daily runs ran; the patron record has a "Notices sent" section. Done when a failed notice shows its reason and can be sent again (evolution roadmap `W2-25`).
- **Done:** specification (`notices.md`, items 41 to 50).
- **Next:** `MarkNotice` with a reason, `ResendNotice`, `NoticeQueue::{center, runs}`; screen; patron section; tests. Then PR 2 (missing notices) and PR 3 (texts with preview).
- **Decisions:** no table and no migration: the reason lives in the logged `circ.mark_notice`, found through the patron's `audit_entities`. The list names no title, so it is not a second reading history.
- **How to check:** `cargo nextest run -p elzevir-store --test notices` and `cargo nextest run -p elzevir --test notice_center`.
