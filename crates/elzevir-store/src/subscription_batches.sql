-- SPDX-License-Identifier: GPL-3.0-or-later
-- The subscriptions changed or renewed at once (docs/specs/serials/subscription-batches.md,
-- item 11; ADR 0026, decision 10). The register of batches takes their domain, so it is
-- rebuilt with foreign keys off (schema.rs, `NOTICE_REBUILDS`): the merges of records and the
-- batches of patrons point at it.
DROP TABLE IF EXISTS operation_batches_new;
CREATE TABLE operation_batches_new (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    domain      TEXT NOT NULL
                CHECK (domain IN ('patrons', 'records', 'items', 'imports', 'subscriptions')),
    change      TEXT NOT NULL CHECK (json_valid(change)),
    author_id   INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    started_at  INTEGER NOT NULL,
    finished_at INTEGER,
    asked       INTEGER NOT NULL CHECK (asked > 0),
    changed     INTEGER NOT NULL DEFAULT 0 CHECK (changed >= 0),
    undone_at   INTEGER,
    undone_by   INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    CHECK (undone_by IS NULL OR undone_at IS NOT NULL)
) STRICT;
INSERT INTO operation_batches_new (id, domain, change, author_id, started_at, finished_at,
                                   asked, changed, undone_at, undone_by)
    SELECT id, domain, change, author_id, started_at, finished_at, asked, changed, undone_at,
           undone_by
      FROM operation_batches;
DROP TABLE operation_batches;
ALTER TABLE operation_batches_new RENAME TO operation_batches;

-- What a batch changed in each subscription, as `HeldBySubscription` writes it. `state` is
-- 0 changed, 1 given back, 2 left since it had changed. The suggestion is the one the
-- renewal added, which the undoing deletes while it is pending.
CREATE TABLE IF NOT EXISTS subscription_batch_rows (
    batch_id        INTEGER NOT NULL REFERENCES operation_batches (id) ON DELETE CASCADE,
    subscription_id INTEGER NOT NULL REFERENCES subscriptions (id) ON DELETE CASCADE,
    before          TEXT NOT NULL CHECK (json_valid(before)),
    after           TEXT NOT NULL CHECK (json_valid(after)),
    suggestion_id   INTEGER REFERENCES suggestions (id) ON DELETE SET NULL,
    state           INTEGER NOT NULL DEFAULT 0 CHECK (state IN (0, 1, 2)),
    PRIMARY KEY (batch_id, subscription_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS subscription_batch_rows_by_subscription
    ON subscription_batch_rows (subscription_id);
CREATE INDEX IF NOT EXISTS subscription_batch_rows_by_suggestion
    ON subscription_batch_rows (suggestion_id) WHERE suggestion_id IS NOT NULL;
