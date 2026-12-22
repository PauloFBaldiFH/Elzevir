-- SPDX-License-Identifier: GPL-3.0-or-later
-- Why a rule restricted a patron, with the values the rule had then, as JSON
-- (`elzevir_domain::suspension::RestrictionOrigin`; docs/specs/circulation/suspension.md,
-- items 25 to 27; evolution roadmap item W2-32). NULL on the restrictions made before this,
-- whose origin was not recorded, and on the staff's, which have a reason and an author.
ALTER TABLE patron_restrictions
    ADD COLUMN origin TEXT CHECK (origin IS NULL OR kind <> 'MANUAL');
