# Handoff: claude/project-thread-divzot (lane A of evolution wave 2)

**Goal.** Lane A of evolution wave 2: W2-02 PR 1 (active branch in the session and the header, change recorded), then W2-01 (three PRs), W2-02 PR 2, W2-14, W2-15, W2-10 PR 1; W2-18 only after W2-07 is on main. One PR at a time, opened ready (auto-merge), branch restarted from main after each merge. Prompt: `/mnt/project-files/elzevir-raias/raia-13-barra-e-devolucao.md`.

**Done.** W2-02 PR 1 written (this commit): spec staff-profiles.md items 50 to 55, interface §22 item 2 "In force"; `StaffCommand::ActiveBranch` (`staff.active_branch`, permission StaffInterface), port `ActiveBranches` (store: audit row only, `last` reads `audit_log` by actor), session `branch`, header menu `POST /equipe/unidade` (`crates/elzevir-web/src/active_branch.rs`), desks start at the active branch, History line `trail-staff-active-branch`.

**Next.** Run all checks, delete this file, open PR. Then W2-01 PR 1 (bar POST executes check-in/renewal at the active branch; no-script answer is the desk).

**Decisions.** W2-02 PR 1 before W2-01 PR 1: check-in needs a branch and the bar has none (told coordination). Session starts at the account's last choice (read from audit_log), else the first branch. Any staff account may change (Koha `loggedinlibrary` permission comes back as W2-06 reach).

**Dead ends.** None.

**How to check.** `cargo nextest run -p elzevir --test patrons active_branch`.
