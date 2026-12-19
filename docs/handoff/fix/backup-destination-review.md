# Backup destination review

- Goal. Keep the manual backup destination and exact archive details visible.
- Done. Spec, four regressions and implementation in eaebb512b through a3f85a9ed. Real creation, cancellation and export of the older copy passed locally and over OpenSSH. During visual review the 112×18 side-by-side view clipped the Portuguese type heading and lost the modification heading in both languages. Returned #1272 to draft and specified alignment. The new regression reproduces the missing UTC heading at 112×18. Labels now share the same layout as entries. All 108 panel tests and package Clippy pass.
- Next. Recheck the real terminal sessions and workspace gates, then remove this file.
- Decisions. Preserve the existing columns, actions and archive format.
- Dead ends. None.
- How to check. Run cargo test --locked -p elzevir-panel and inspect the picker in both languages.
