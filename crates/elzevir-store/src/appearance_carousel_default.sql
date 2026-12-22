-- SPDX-License-Identifier: GPL-3.0-or-later
-- 239: a library that never saved the home carousel gets the new default, Coverflow that
-- turns by itself (docs/specs/opac/cover-carousel.md, items 7, 9 and 16). A saved choice
-- is in the audit log and stays, even when it is the old default.
UPDATE appearance SET carousel_model = 'coverflow', carousel_moves = 1
    WHERE NOT EXISTS (SELECT 1 FROM audit_log WHERE kind = 'appearance.carousel');
