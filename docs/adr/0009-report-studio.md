# ADR 0009 — Analytical SQL and blocks for item preview

**Status** — implemented and on `main` since pull request #1194. The baseline
of the decision is `34d8e654`. The scope of this decision is the institutional preview in
`inventory_v1`. [ADR 0027](0027-compiled-report-queries.md) moves block
reports out of it, and [ADR 0035](0035-sql-mode-over-the-report-model.md)
amends what is copied for a statement written by an operator, and for how
long it may run. The trust boundary below stands.

## Trust boundary

An operator can paste SQL, edit the JSON, or call the route directly. The account
and institution come from the session. On every open, execution, and download,
the application checks permissions again. Saving also revalidates permission
in the writer thread's transaction. The definition's owner comes from the server.
To receive the grant, the operator must be able to view inventory in **all**
branches of that institution. A single branch will require a separate projection
with a mandatory filter before copying. The SQL grant alone does not authorize preview.

Operational database tables and views share a connection and would require
proof for every new read path. We chose to copy only five integers per item
to a new in-memory connection. The pool's fixed query retrieves at most 1,001
rows by primary key in one statement. The final row detects truncation.
The connection returns to the pool before the operator's SQL is prepared.
Excluding withdrawn records would change the meaning of this inventory.
To count the current collection, the operator selects `withdrawn = 0`.

The ephemeral connection uses SQLite 3.54.1 through rusqlite 0.42.0, `query_only`,
`trusted_schema=OFF`, virtual tables disabled during preparation, and an authorizer
that denies actions by default. The preview grammar accepts one SELECT, one
source, and a restricted vocabulary. Preparation checks the entire statement.
The `:value` parameter receives a bound integer. Writes, transactions, schema
queries, and functions outside the allowlist are refused. The copy excludes
credentials, patron names, phone numbers, personal history, saved SQL, and
report titles.

The server accepts two concurrent execution or save jobs per instance.
The projection has up to 1,000 rows, and output has up to 100 rows and 16 columns.
The statement has up to 4 KiB and 256 tokens. Limits apply to depth, value size,
compiled program, and parameters. The progress handler cancels after up to
100 thousand VM instructions or when it observes 250 ms. The clock covers
preparation and execution on the isolated connection. It does not set an
end-to-end deadline. Output has a 128 KiB budget. Requesting an export starts
a new read. Manual cancellation and durable queues require separate work.
There is no cache across identities.

## Definitions and editor

The v1 IR stores the version, fields in order, and a typed predicate. A numeric
field connects to comparison with the parameter. A predicate connects to
the Boolean AND, OR, and NOT slots. The server enforces limits of five distinct
columns for inventory_v1, 32 nodes, and eight levels. Conversion accepts an ordered detail
projection or an ordered list of measures over the filtered inventory sample.
A measure pairs a catalog field with an operation. A field may occur with
different operations. Group keys and measures share the isolated SQLite
limit of 16 output columns. The snapshot reader projects each input field
once and maps every measure and grouping key to its input position.
Counts accept all published fields. SUM, AVG, MIN and MAX apply only to
quantities identified by the holdings catalog. Grouping fields must come first and match
the GROUP BY and ascending ORDER BY lists in order. This makes the first
100 groups deterministic. Other aggregates remain SQL with their original
text. Each conversion is an explicit action.

Full collection summaries accept aggregate blocks only. The application reduces
filtered detail pages from the existing snapshot reader, preserving the
source grain. Each distinct measure keeps its own set per group unless the
field alone identifies a source row. The shared entry limit bounds memory
and the reader enforces the existing isolation and cancellation boundaries.
No partial summary is displayed.

Native DOM controls reuse the same tree for dragging, keyboard use, and undo.
They add no production runtime. Blockly remains an alternative for a larger
catalog, pending comparison of accessibility, size, and cost. The interface
uses the staff themes and Fluent mechanism.

Private definitions and revisions stay in the institution's database. The
migration is additive. Each write compares the revision and preserves earlier
revision text. The audit records the operation, previous identifier, and
revision without SQL or the parameter value. A full database backup includes
the tables. Before returning to a binary version that does not recognize the
migration, restore the pre-upgrade backup to a separate directory. The screen
does not expose history or restoration.

## Evolution beyond inventory v1

The five fields define the initial Item projection. Future analytical sources share a typed catalog grounded in the native BIBFRAME model and the operational domains. Source grain, relationship cardinality and authorization govern what each source can expose and count. The [expansion plan](../architecture/report-studio-expansion.md) records the delivery sequence and acceptance tests.

Exact holdings totals have separate Work and Instance projections.
`works_v1` and `instances_v1` retain their existence probes and saved field
contracts. Follow `bf:hasInstance` and `bf:hasItem` through the inverse
stored references. Count Instances independently of the Item rows. Reduce
the Item path to one row per selected parent before membership filtering.
An identifier match includes the entire Work at Work level and only the
matching Instance at Instance level. The isolated copy stays bounded by
the number of parents.

The first text field in the projection is a bounded vocabulary code.
`work_languages_v1` resolves the term in the language vocabulary and checks
its byte length before copying it. Only three lowercase ASCII letters pass
the catalog validator. Invalid codes become NULL. This permits grouping and
export by a recognizable code while keeping free text and the terms table
outside the SQL connection. The integer parameter still filters by local ID.
Both editors reject numeric operations on the code.

The Work relationship projection derives its text from the closed set of
BIBFRAME properties on `WorkRelationKind`. Unknown numbers yield NULL and
stay available in the integer kind column. No free text from either Work
enters the isolated connection.

The Instance identifier projection uses the same closed vocabulary as RDF
for identifier classes. Unknown codes map to NULL. Values and qualifiers
are never selected. Ordered detail cursors use the parent key declared by
the source and the stored position. An identifier's parent is its Instance.

Each membership declares its parent field. Both editors require this
field as the first argument. The snapshot looks up each predicate against
its own distinct parents. Work and Instance predicates can thus share a
query and operand budget without sharing IDs or expanding Item rows.
Identifier kinds belong to the Instance. Only their existence is tested.

Testing a Work's Instances for an identifier type is a separate path
available only at Work grain. Each existence check may match a different
Instance. The Instance and Item predicates remain local to one Instance.
The fixed lookup starts at the indexed Work reference and probes each
Instance's identifier positions. Only matching Work and type keys enter
the isolated query.

When a relationship filter declares two target fields, its operands form
one ordered pair. This covers both Agent and role on one contribution
and target Work and kind on one outgoing link. The snapshot tests both
values on a single row. The isolated query receives only matched keys
scoped to the predicate. Independent matches could cross unrelated rows.

### Work link lookup cost

The preview bounds the number of source Works and requested pairs. One
pair can still have many positions. An index on the destination alone
implicitly includes the source and position in this WITHOUT ROWID table.
It must visit the records to exclude an absent kind. Replace that index
with `(related_work_id, work_id, kind)`. This retains incoming and target-only
lookups, keeps position as a tie breaker and bounds the lookup of an absent
kind to an index seek. The tradeoff is more index space and a one-time
rebuild. Compare both layouts with the [Studio benchmark](../../crates/elzevir/benches/work_links.rs).

A kind-only probe has no destination. The primary key can narrow the
search to one Work but still has to visit all its positions on a miss.
Keep a separate `(work_id, kind)` index for this case. It costs one extra
entry per link on disk and on writes. The preview can then test each
requested code with a seek even when many positions repeat. Compare
`cover` with `cover and kind` in the same benchmark, for both a hit and a
miss with one and 1,000 links per Work.

## Technical references

- [Authorization during preparation](https://sqlite.org/c3ref/set_authorizer.html)
- [Query interruption](https://sqlite.org/c3ref/progress_handler.html)
- [SQLite limits](https://sqlite.org/limits.html)
- [Koha reports](https://koha-community.org/manual/latest/en/html/reports.html)
