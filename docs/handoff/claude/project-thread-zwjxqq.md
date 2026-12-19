# Handoff: claude/project-thread-zwjxqq

Roadmap item: `T-DOC-01` · Extended Definition of Done, in `CLAUDE.md`.
Roadmap: doc 03, section "Evolution roadmap (v7.5 audit)". `main` when this branch
restarted: `c7f0facdfe4b` (the merge of `T-DOC-02`, pull request #1275).

## Goal

`CLAUDE.md` says that the vertical slice also delivers, when it applies: entry through
a hub, history, a configuration surface when there is a choice, refusals explained with
their source, glossary terms, a declared exit class, the inverted probe, and the ten
interaction questions (decision F-02, approved by Paulo on 2026-12-19).

Done when: Paulo approves the pull request and it is on `main`. Documentation only.

## Done

- The addition after rule 7 in `CLAUDE.md`: lines a to h, the four proof classes, and
  the ten interaction questions. It adds to the seven rules and removes nothing.
- `cargo xtask ci` passes.

## Next

1. Wait for Paulo's review. The pull request stays a draft until then.
2. When he approves: delete this file in the last commit and mark the pull request ready.
3. After that: `T-DOC-10` (documentary coherence) in its own pull request. No
   implementation item starts before Paulo says so.

## Decisions

- This file reached `main` with pull request #1275, which was merged before its last
  commit removed it. This branch reuses it for `T-DOC-01` and removes it at the end.
- Session choice: the proof classes and the ten questions are written in `CLAUDE.md`
  itself, not only cited, so an agent that reads only `CLAUDE.md` can follow them.

## Dead ends

- None.

## How to check

```sh
cargo xtask ci
```

## Reversal

Revert the commit of this branch.
