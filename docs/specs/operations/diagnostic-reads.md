# Reads with diagnostic hooks — foundation for P3

## Behavior

`ReadPool::read_with_hooks` borrows an existing connection from the pool
with mutable access to its connection-local hooks. SQLite still opens in
read-only mode, so mutable access cannot create tables or write data.

The caller may install a progress handler to interrupt a diagnostic query.
It must remove the handler before returning the connection. The next read
uses the same connection normally. The `read` API remains available and
delegates to the same borrowing mechanism without opening extra connections.

## Origin and parity

This is the read foundation for P3 diagnostics and retains the single writer
from doc 04. There is no Koha behavior to port. IPC and panel integration
follow in later slices. This enables only the hooks feature of the existing
rusqlite dependency.

## Verification

A pool with one connection cancels a query through the progress handler,
removes the handler, rejects CREATE TABLE with SQLITE_READONLY, and allows
the next read.
