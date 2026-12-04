-- The guarantees' debt and the family debt limits of a category, in cents
-- (docs/specs/circulation/guarantors.md, item 10). NULL or 0 is off. No CHECK, so that
-- older fixtures can drop them; the writer checks.
ALTER TABLE patron_categories ADD COLUMN guarantees_limit INTEGER;
ALTER TABLE patron_categories ADD COLUMN family_limit INTEGER;
