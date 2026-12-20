# Preserve redo when a condition is reapplied

- Goal. Keep the history of actual report edits.
- Done. Reproduced on 1474d7704 in Chromium with a disposable Portuguese institution. After undo and reapplying the same comparison, the definition was unchanged but undo became enabled and redo disabled.
- Next. Exercise repeated comparisons and genuine changes in the browser journey.
- Decisions. Preserve focus and validation on reapplication. Leave typing sessions alone.
- Dead ends. None.
- How to check. Run the Studio journey, local gates and workspace tests. #1381 concerns favorites in another section.
- Coverage after 193854df8. Check the pending column redo, replay it, then change the field and undo the genuine edit.
- English regression in 7270a9093 failed at the enabled Undo button. Compare serialized definitions before recording an edit. Preserve validation and repaint focus. Bump the editor script version.
