-- SPDX-License-Identifier: GPL-3.0-or-later
-- 162: deleted Items (docs/specs/catalog/item-batches.md, items 22 and 27). A deleted
-- Item moves to `deleted_items` with its columns, its statements, the title of its
-- Instance, and when and by whom (Koha: `deleteditems`). The history that names an Item
-- keeps its number once the Item is gone, so the ended loans, transfers and holds, the
-- notices sent and the local uses no longer refer to `items`. The store gives a new Item a
-- number above every deleted one, so a number is never given again. Staff who catalogue
-- may delete Items (Koha: `tools.items_batchdel`). Every step can run again.
CREATE TABLE IF NOT EXISTS deleted_items (
    id                      INTEGER PRIMARY KEY,
    instance_id             INTEGER NOT NULL,
    title                   TEXT NOT NULL,
    barcode                 TEXT,
    inventory_number        TEXT,
    home_branch             INTEGER NOT NULL,
    holding_branch          INTEGER NOT NULL,
    policy_id               INTEGER NOT NULL,
    call_number             TEXT,
    copy_number             TEXT,
    sublocation_id          INTEGER,
    collection_id           INTEGER,
    not_for_loan            INTEGER NOT NULL,
    damaged                 INTEGER NOT NULL,
    lost                    INTEGER NOT NULL,
    withdrawn               INTEGER NOT NULL,
    restricted              INTEGER NOT NULL,
    price_cents             INTEGER,
    replacement_price_cents INTEGER,
    acquired_on             TEXT,
    last_seen               TEXT,
    lost_on                 TEXT,
    damaged_on              TEXT,
    withdrawn_on            TEXT,
    -- The Item's statements, as JSON, so it can be read back whole.
    statements              TEXT NOT NULL DEFAULT '[]',
    deleted_at              TEXT NOT NULL,
    -- No reference: the staff account may go, the record of the deletion stays.
    deleted_by              INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS deleted_items_by_barcode ON deleted_items (barcode)
    WHERE barcode IS NOT NULL;

CREATE TABLE returned_loans_new (
    id               INTEGER PRIMARY KEY,
    item_id          INTEGER NOT NULL,
    patron_id        INTEGER REFERENCES patrons (id),
    branch_id        INTEGER NOT NULL REFERENCES branches (id),
    issued_at        TEXT NOT NULL,
    due              TEXT NOT NULL,
    on_site          INTEGER NOT NULL CHECK (on_site IN (0, 1)),
    returned_at      TEXT NOT NULL,
    return_branch_id INTEGER NOT NULL REFERENCES branches (id),
    renewals         INTEGER NOT NULL DEFAULT 0,
    category_id      INTEGER REFERENCES patron_categories (id),
    loan_id          INTEGER,
    renewed_at       TEXT
);
INSERT INTO returned_loans_new (id, item_id, patron_id, branch_id, issued_at, due, on_site,
                                returned_at, return_branch_id, renewals, category_id, loan_id,
                                renewed_at)
SELECT id, item_id, patron_id, branch_id, issued_at, due, on_site, returned_at,
       return_branch_id, renewals, category_id, loan_id, renewed_at
FROM returned_loans;
DROP TABLE returned_loans;
ALTER TABLE returned_loans_new RENAME TO returned_loans;
CREATE INDEX returned_loans_by_patron ON returned_loans (patron_id)
    WHERE patron_id IS NOT NULL;
CREATE INDEX returned_loans_by_local_day ON returned_loans (substr(returned_at, 1, 10));
CREATE INDEX returned_loans_by_item ON returned_loans (item_id);

-- A transfer under way keeps its Item: deleting an Item in transit is refused (item 24).
CREATE TABLE transfers_new (
    id          INTEGER PRIMARY KEY,
    item_id     INTEGER NOT NULL,
    from_branch INTEGER NOT NULL REFERENCES branches (id),
    to_branch   INTEGER NOT NULL REFERENCES branches (id),
    reason      TEXT NOT NULL,
    sent_at     TEXT NOT NULL,
    arrived_at  TEXT
);
INSERT INTO transfers_new (id, item_id, from_branch, to_branch, reason, sent_at, arrived_at)
SELECT id, item_id, from_branch, to_branch, reason, sent_at, arrived_at FROM transfers;
DROP TABLE transfers;
ALTER TABLE transfers_new RENAME TO transfers;
CREATE UNIQUE INDEX transfers_open ON transfers (item_id) WHERE arrived_at IS NULL;
CREATE TRIGGER availability_transfer_added AFTER INSERT ON transfers BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
END;
CREATE TRIGGER availability_transfer_changed AFTER UPDATE OF arrived_at ON transfers BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = NEW.item_id;
END;
CREATE TRIGGER availability_transfer_removed AFTER DELETE ON transfers BEGIN
    INSERT OR IGNORE INTO availability_changes (instance_id)
        SELECT instance_id FROM items WHERE id = OLD.item_id;
END;

CREATE TABLE ended_holds_new (
    id                  INTEGER PRIMARY KEY,
    patron_id           INTEGER REFERENCES patrons (id),
    instance_id         INTEGER NOT NULL REFERENCES instances (id),
    item_id             INTEGER,
    pickup_id           INTEGER NOT NULL REFERENCES branches (id),
    placed_on           TEXT NOT NULL,
    ended_at            TEXT NOT NULL,
    outcome             TEXT NOT NULL CHECK (outcome IN ('CANCELLED', 'FILLED')),
    cancellation_reason TEXT
);
INSERT INTO ended_holds_new (id, patron_id, instance_id, item_id, pickup_id, placed_on,
                             ended_at, outcome, cancellation_reason)
SELECT id, patron_id, instance_id, item_id, pickup_id, placed_on, ended_at, outcome,
       cancellation_reason
FROM ended_holds;
DROP TABLE ended_holds;
ALTER TABLE ended_holds_new RENAME TO ended_holds;
CREATE INDEX ended_holds_by_patron ON ended_holds (patron_id, ended_at);

CREATE TABLE notice_items_new (
    notice_id INTEGER NOT NULL REFERENCES notices (id),
    item_id   INTEGER NOT NULL,
    due       TEXT,
    renewal   TEXT,
    PRIMARY KEY (notice_id, item_id)
);
INSERT INTO notice_items_new (notice_id, item_id, due, renewal)
SELECT notice_id, item_id, due, renewal FROM notice_items;
DROP TABLE notice_items;
ALTER TABLE notice_items_new RENAME TO notice_items;

CREATE TABLE local_uses_new (
    id        INTEGER PRIMARY KEY,
    item_id   INTEGER NOT NULL,
    branch_id INTEGER NOT NULL REFERENCES branches (id),
    used_at   TEXT NOT NULL
) STRICT;
INSERT INTO local_uses_new (id, item_id, branch_id, used_at)
SELECT id, item_id, branch_id, used_at FROM local_uses;
DROP TABLE local_uses;
ALTER TABLE local_uses_new RENAME TO local_uses;
CREATE INDEX local_uses_by_local_day ON local_uses (substr(used_at, 1, 10));

INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'delete_items' FROM staff_permissions WHERE permission = 'cataloguing';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'delete_items' FROM staff_profile_permissions
    WHERE permission = 'cataloguing';
