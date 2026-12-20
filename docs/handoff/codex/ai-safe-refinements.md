# IA13h · Review displayed labels before suggesting another clue

Goal. Avoid offering fragments of addresses or markup from a title and words shared with another displayed credit. Preserve candidates and public links.
Done. Rechecked 38dc3b0d2 and #1344 (seven Main jobs passed). No path overlap with #1353, #1352, #1351 or #241.
Next. Specify, reproduce, test, implement and validate.
Decisions. Use displayed labels only. No extra lookups, shared translations or report changes.
Dead ends. None.
How to check. Run discovery_clues tests, Chromium, cargo xtask ci and full workspace checks.
278834bcc opened #1355. Specified title and credit safeguards.
