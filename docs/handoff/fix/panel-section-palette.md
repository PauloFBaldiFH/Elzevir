# Section palette

- Goal. Make Ctrl+P safe to explore without moving the underlying section or losing the operator's place.
- Done. Read the current control panel contract and inspected the runtime and presentation paths. Reviewed main through 536de263d, merged #902 and the overlapping #241. Its launcher and administrator changes do not address palette focus or cancellation. Reproduced Arrow Down changing the background from Service to Settings, Esc keeping the wrong section and Tab moving independently of the highlight. Specified a single highlight and cancellation in a9f40b8c7. Four regression tests failed on the old code in 08549ce61. One additional regression reproduced identical fills on hover and selection. Added one palette cursor, isolated navigation, direct shortcuts, inline help and separate pointer feedback. All 103 panel tests and package Clippy pass. Pressing f in the palette also refreshes the underlying view.
- Next. Check keyboard and pointer flows. Remove this file before review.
- Decisions. Reuse the section list, navigation order and operation guards. Avoid changes to backup and service operations.
- Dead ends. None.
- How to check. Run cargo test --locked -p elzevir-panel. Open Ctrl+P in Service, move down and press Escape. Test mixed Tab and arrow navigation and compact windows in both languages.
