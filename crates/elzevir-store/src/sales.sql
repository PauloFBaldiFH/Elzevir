-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the library sells, and each sale (docs/specs/circulation/sales.md). Amounts are in
-- cents. The money of a sale is in the lines of the accounts, which may now have no patron
-- when they are of a sale.
CREATE TABLE IF NOT EXISTS sale_articles (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL COLLATE NOCASE CHECK (length(name) BETWEEN 1 AND 100),
    price       INTEGER NOT NULL CHECK (price >= 0),
    is_archived INTEGER NOT NULL DEFAULT 0 CHECK (is_archived IN (0, 1)),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS sale_articles_in_use
    ON sale_articles (name) WHERE is_archived = 0;
CREATE TABLE IF NOT EXISTS sale_article_branches (
    article_id INTEGER NOT NULL REFERENCES sale_articles (id),
    branch_id  INTEGER NOT NULL REFERENCES branches (id),
    PRIMARY KEY (article_id, branch_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS sale_article_branches_by_branch ON sale_article_branches (branch_id);

CREATE TABLE IF NOT EXISTS sales (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    branch_id INTEGER NOT NULL REFERENCES branches (id),
    sold_by   INTEGER,
    sold_at   TEXT NOT NULL,
    send_id   TEXT UNIQUE
) STRICT;
CREATE INDEX IF NOT EXISTS sales_by_branch ON sales (branch_id, id);

-- The table of the accounts again, with an optional patron and the sale of each line.
CREATE TABLE account_lines_new (
    id              INTEGER PRIMARY KEY,
    patron_id       INTEGER REFERENCES patrons (id),
    debit_type      TEXT,
    credit_type     TEXT,
    status          TEXT,
    amount          INTEGER NOT NULL,
    outstanding     INTEGER NOT NULL,
    item_id         INTEGER,
    loan_id         INTEGER,
    branch_id       INTEGER,
    staff_id        INTEGER,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    note            TEXT,
    send_id         TEXT,
    payment_method  TEXT,
    receipt_number  TEXT,
    counts_to_loans INTEGER CHECK (counts_to_loans IN (0, 1)),
    sale_id         INTEGER REFERENCES sales (id),
    CHECK ((debit_type IS NULL) <> (credit_type IS NULL)),
    CHECK (patron_id IS NOT NULL OR sale_id IS NOT NULL)
);
INSERT INTO account_lines_new
       (id, patron_id, debit_type, credit_type, status, amount, outstanding, item_id, loan_id,
        branch_id, staff_id, created_at, updated_at, note, send_id, payment_method,
        receipt_number, counts_to_loans)
SELECT id, patron_id, debit_type, credit_type, status, amount, outstanding, item_id, loan_id,
       branch_id, staff_id, created_at, updated_at, note, send_id, payment_method,
       receipt_number, counts_to_loans
FROM account_lines;
DROP TABLE account_lines;
ALTER TABLE account_lines_new RENAME TO account_lines;
CREATE INDEX account_lines_by_patron ON account_lines (patron_id);
CREATE UNIQUE INDEX account_lines_by_send ON account_lines (send_id) WHERE send_id IS NOT NULL;
CREATE INDEX account_lines_by_sale ON account_lines (sale_id) WHERE sale_id IS NOT NULL;

-- What each charge of a sale was for: the name and the price of that day.
CREATE TABLE IF NOT EXISTS sale_lines (
    line_id    INTEGER PRIMARY KEY REFERENCES account_lines (id),
    article_id INTEGER REFERENCES sale_articles (id),
    name       TEXT NOT NULL,
    quantity   INTEGER NOT NULL CHECK (quantity >= 1),
    unit       INTEGER NOT NULL CHECK (unit >= 0)
) STRICT;
