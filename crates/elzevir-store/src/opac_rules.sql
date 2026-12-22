-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the OPAC does not show, by rule (docs/specs/catalog/opac-visibility.md, items 8 to
-- 17). The two views are the only place that decides: every public query reads one of
-- them. Run again, it adds only what is missing.
CREATE TABLE IF NOT EXISTS opac_item_rules (
    id        INTEGER PRIMARY KEY,
    criterion TEXT NOT NULL CHECK (criterion IN
        ('lost', 'damaged', 'withdrawn', 'not_for_loan', 'restricted',
         'home_branch', 'holding_branch', 'sublocation', 'collection', 'policy')),
    -- The status number, or the row of the registry. NULL is any status number but 0.
    value     INTEGER,
    CHECK (CASE WHEN criterion IN
        ('lost', 'damaged', 'withdrawn', 'not_for_loan', 'restricted')
        THEN value IS NULL OR value <> 0 ELSE value IS NOT NULL END)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS opac_item_rules_once ON opac_item_rules (criterion, coalesce(value, 0));
-- One search a criterion, however many rules there are: with 200,000 Items and 500 rules
-- the view below is read in 0.15 s, against 10 s with a pass over the rules for each Item.
CREATE INDEX IF NOT EXISTS opac_item_rules_by_value ON opac_item_rules (criterion, value);
CREATE TABLE IF NOT EXISTS opac_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    row_version INTEGER NOT NULL DEFAULT 1,
    -- Whether a record whose copies are all hidden is hidden too; NULL is the default, yes.
    hide_emptied_records INTEGER CHECK (hide_emptied_records IN (0, 1))
) STRICT;
INSERT OR IGNORE INTO opac_settings (id) VALUES (1);
-- The patron categories that see in the OPAC what the rules hide (item 26).
CREATE TABLE IF NOT EXISTS opac_exempt_categories (
    category_id INTEGER PRIMARY KEY REFERENCES patron_categories (id) ON DELETE CASCADE
) STRICT;

CREATE VIEW IF NOT EXISTS opac_hidden_items (id, instance_id) AS
SELECT it.id, it.instance_id FROM items it
WHERE EXISTS (SELECT 1 FROM opac_item_rules) AND (
    (it.lost <> 0 AND EXISTS (
        SELECT 1 FROM opac_item_rules r
        WHERE r.criterion = 'lost' AND coalesce(r.value, 0) IN (0, it.lost)))
    OR (it.damaged <> 0 AND EXISTS (
        SELECT 1 FROM opac_item_rules r
        WHERE r.criterion = 'damaged' AND coalesce(r.value, 0) IN (0, it.damaged)))
    OR (it.withdrawn <> 0 AND EXISTS (
        SELECT 1 FROM opac_item_rules r
        WHERE r.criterion = 'withdrawn' AND coalesce(r.value, 0) IN (0, it.withdrawn)))
    OR (it.not_for_loan <> 0 AND EXISTS (
        SELECT 1 FROM opac_item_rules r
        WHERE r.criterion = 'not_for_loan' AND coalesce(r.value, 0) IN (0, it.not_for_loan)))
    OR (it.restricted <> 0 AND EXISTS (
        SELECT 1 FROM opac_item_rules r
        WHERE r.criterion = 'restricted' AND coalesce(r.value, 0) IN (0, it.restricted)))
    OR EXISTS (
        SELECT 1 FROM opac_item_rules r
        WHERE r.criterion = 'home_branch' AND r.value = it.home_branch)
    OR EXISTS (
        SELECT 1 FROM opac_item_rules r
        WHERE r.criterion = 'holding_branch' AND r.value = it.holding_branch)
    OR EXISTS (
        SELECT 1 FROM opac_item_rules r
        WHERE r.criterion = 'sublocation' AND r.value = it.sublocation_id)
    OR EXISTS (
        SELECT 1 FROM opac_item_rules r
        WHERE r.criterion = 'collection' AND r.value = it.collection_id)
    OR EXISTS (
        SELECT 1 FROM opac_item_rules r
        WHERE r.criterion = 'policy' AND r.value = it.policy_id));

-- Hidden by the flag of the record, or because the rules hide every copy it has and the
-- public has nothing else to use there: no published deposit, no address of the resource
-- itself (a top-level `bf:electronicLocator`; 3 is the Instance's kind).
CREATE VIEW IF NOT EXISTS opac_hidden_instances (id) AS
SELECT i.id FROM instances i
WHERE i.opac_hidden = 1
   OR (EXISTS (SELECT 1 FROM opac_item_rules)
       AND coalesce((SELECT hide_emptied_records FROM opac_settings), 1) = 1
       AND EXISTS (SELECT 1 FROM items it WHERE it.instance_id = i.id)
       AND NOT EXISTS (
           SELECT 1 FROM items it WHERE it.instance_id = i.id
              AND NOT EXISTS (SELECT 1 FROM opac_hidden_items h WHERE h.id = it.id))
       AND NOT EXISTS (
           SELECT 1 FROM repo_deposits d WHERE d.instance_id = i.id AND d.state = 'published')
       AND NOT EXISTS (
           SELECT 1 FROM statements s JOIN ontology_names p ON p.id = s.property
           WHERE s.parent IS NULL AND s.subject_kind = 3 AND s.subject_id = i.id
             AND p.name = 'electronicLocator'
             AND (s.iri LIKE 'http://_%' OR s.iri LIKE 'https://_%')));

-- The Instances that had a copy hidden during the command being written. The command
-- handler marks their reindex effects and empties the table, as `availability_changes`.
CREATE TABLE IF NOT EXISTS opac_copy_changes (
    instance_id INTEGER PRIMARY KEY
) STRICT;

-- With rules, a change of what they read reindexes the record and moves its OAI-PMH
-- datestamp.
CREATE TRIGGER IF NOT EXISTS opac_rules_item_changed
    AFTER UPDATE OF lost, damaged, withdrawn, not_for_loan, restricted, home_branch,
        holding_branch, sublocation_id, collection_id, policy_id ON items
    WHEN EXISTS (SELECT 1 FROM opac_item_rules)
        AND (OLD.lost <> NEW.lost OR OLD.damaged <> NEW.damaged
            OR OLD.withdrawn <> NEW.withdrawn OR OLD.not_for_loan <> NEW.not_for_loan
            OR OLD.restricted <> NEW.restricted OR OLD.home_branch <> NEW.home_branch
            OR OLD.holding_branch <> NEW.holding_branch
            OR OLD.sublocation_id IS NOT NEW.sublocation_id
            OR OLD.collection_id IS NOT NEW.collection_id
            OR OLD.policy_id <> NEW.policy_id) BEGIN
    INSERT INTO availability_changes (instance_id) SELECT NEW.instance_id
        WHERE NOT EXISTS (SELECT 1 FROM availability_changes
                          WHERE instance_id = NEW.instance_id);
    INSERT INTO opac_copy_changes (instance_id)
        SELECT instance_id FROM opac_hidden_items
        WHERE id = NEW.id AND NOT EXISTS (SELECT 1 FROM opac_copy_changes
                                          WHERE instance_id = NEW.instance_id);
    UPDATE instance_datestamps SET changed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
        WHERE instance_id = NEW.instance_id;
END;
CREATE TRIGGER IF NOT EXISTS opac_rules_item_added AFTER INSERT ON items
    WHEN EXISTS (SELECT 1 FROM opac_item_rules) BEGIN
    UPDATE instance_datestamps SET changed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
        WHERE instance_id = NEW.instance_id;
END;
CREATE TRIGGER IF NOT EXISTS opac_rules_item_moved AFTER UPDATE OF instance_id ON items
    WHEN EXISTS (SELECT 1 FROM opac_item_rules) BEGIN
    UPDATE instance_datestamps SET changed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
        WHERE instance_id IN (OLD.instance_id, NEW.instance_id);
END;
-- Whether the public saw a record before the command being written took its first Item: a
-- record goes to the bin after its Items, when no rule reads anything of it any more
-- (record-bin.md, item 58). Emptied by the command handler, as `opac_copy_changes`.
CREATE TABLE IF NOT EXISTS opac_record_changes (
    instance_id INTEGER PRIMARY KEY,
    was_hidden INTEGER NOT NULL CHECK (was_hidden IN (0, 1))
) STRICT;
CREATE TRIGGER IF NOT EXISTS opac_rules_item_removing BEFORE DELETE ON items
    WHEN EXISTS (SELECT 1 FROM opac_item_rules) BEGIN
    INSERT INTO opac_record_changes (instance_id, was_hidden)
        SELECT OLD.instance_id,
               EXISTS (SELECT 1 FROM opac_hidden_instances WHERE id = OLD.instance_id)
        WHERE NOT EXISTS (SELECT 1 FROM opac_record_changes
                          WHERE instance_id = OLD.instance_id);
END;
CREATE TRIGGER IF NOT EXISTS opac_rules_item_removed AFTER DELETE ON items
    WHEN EXISTS (SELECT 1 FROM opac_item_rules) BEGIN
    UPDATE instance_datestamps SET changed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
        WHERE instance_id = OLD.instance_id;
END;
CREATE TRIGGER IF NOT EXISTS opac_rules_deposit_changed AFTER UPDATE OF state ON repo_deposits
    WHEN EXISTS (SELECT 1 FROM opac_item_rules) BEGIN
    UPDATE instance_datestamps SET changed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
        WHERE instance_id = NEW.instance_id;
END;

-- A registry row used again under the same number never inherits a rule.
CREATE TRIGGER IF NOT EXISTS opac_rules_branch_removed AFTER DELETE ON branches BEGIN
    DELETE FROM opac_item_rules
        WHERE criterion IN ('home_branch', 'holding_branch') AND value = OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS opac_rules_sublocation_removed AFTER DELETE ON sublocations BEGIN
    DELETE FROM opac_item_rules WHERE criterion = 'sublocation' AND value = OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS opac_rules_collection_removed AFTER DELETE ON collections BEGIN
    DELETE FROM opac_item_rules WHERE criterion = 'collection' AND value = OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS opac_rules_policy_removed AFTER DELETE ON circulation_policies BEGIN
    DELETE FROM opac_item_rules WHERE criterion = 'policy' AND value = OLD.id;
END;
