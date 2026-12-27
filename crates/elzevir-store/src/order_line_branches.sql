-- How many of the copies of an order line go to each branch of a network
-- (docs/specs/acquisitions/orders.md, item 18a). Once some copies arrive, the line keeps
-- what is still to come and the line split from it keeps what came.
CREATE TABLE IF NOT EXISTS order_line_branches (
    line_id INTEGER NOT NULL REFERENCES order_lines (id) ON DELETE CASCADE,
    branch_id INTEGER NOT NULL REFERENCES branches (id),
    copies INTEGER NOT NULL CHECK (copies BETWEEN 1 AND 1000),
    PRIMARY KEY (line_id, branch_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS order_line_branches_by_branch
    ON order_line_branches (branch_id);
