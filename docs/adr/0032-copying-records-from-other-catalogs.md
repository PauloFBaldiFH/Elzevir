# ADR 0032: Copying records from other catalogs

- **Status:** accepted (Paulo, 2026-12-22). He approved the plan of the
  study on Z39.50, SRU and BIBFRAME as recommended. His choices are under
  "Paulo's choices".
- **Revises:** [draft sources](../specs/catalog/draft-sources.md), item 19
  (no sample servers), and the
  [interaction specification](../UI_BIBFRAME_INTERACTION_SPEC.md), section
  17.1 (servers in `elzevir.toml`). Both keep holding until the card named
  beside them is on `main`.
- **Roadmap:** the lane "Copy cataloging" of
  [doc 03](../architecture/03-reconstruction-strategy.md), cards `CC1-01`
  to `CC6-02`.
- **Specification it governs:** [copy cataloging](../specs/catalog/copy-cataloging.md),
  beside the [draft sources](../specs/catalog/draft-sources.md), the
  [Z39.50 client](../specs/catalog/z3950-client.md) and the
  [capture station](../specs/catalog/capture-station.md) it extends.

## Context

Elzevir already asks other catalogs by Z39.50 and SRU and turns an answer
into a draft inside the page. What surrounds the search is missing:

1. **The list of servers is a file.** Adding one takes an edit of
   `elzevir.toml` and a restart. Elzevir is meant for libraries with no
   technician. The servers registered in Koha are counted at the switch
   and not brought.
2. **Nothing limits or watches the search.** Every server is asked at
   once, a server that has been failing for a month is asked again each
   time, and nobody sees why it failed.
3. **An answer becomes a whole new family.** The cataloger cannot attach
   the edition to a Work the library already has, bring only the Work, or
   compare with what is there. The matching that section 17.1 asks for
   covers only the Instance.
4. **Only MARC21 comes in.** UNIMARC catalogs are out of reach although
   the conversion exists, and native BIBFRAME is read from nobody, although
   the Library of Congress and Alma offer it over SRU.

## Decision

### 1. One port, extended

The `DraftSource` port, the protocol code of `elzevir-sources` and the
capture station stay and grow. There is no second search subsystem. The
protocol crate keeps no network and no clock beyond a deadline it is
given; the binary keeps the connections.

### 2. The list of servers is data of the library

The servers move from `elzevir.toml` to the database, with a screen in
Administration, a permission, History, import and export. Ports,
certificates and the servers Elzevir itself offers stay in the file,
because they belong to the installation. Servers in the file enter the
list once, on the first start with the new version.

A password is kept in a secret file on the server, as the AI Center does
([ADR 0028](0028-one-assistant-with-typed-tools.md)). It is never in the
database, in an export, in a log, or back on the screen.

### 3. One search is one job with limits

A search is a single job on the server. It asks the marked servers in
small groups, one connection per host, with a shared limit per provider,
because it is the provider that blocks. Each step (name, connection, TLS,
answer) has its own time limit. Each answer reaches the page as it
arrives, over one stream that closes with the search.

A server that keeps failing is paused, for longer each time. The state is
visible, and a person may lift it. When most servers fail together, the
library's own network is blamed and nobody is paused.

### 4. Elzevir steps back, it does not get around

When a server blocks or asks for less, Elzevir slows down, pauses that
server and goes to another source. It does not change its address, does
not pass itself off as a browser, does not solve challenges, and does not
ignore an invalid certificate.

Discovery tests only addresses that somebody published: directories,
library pages, imported lists and the servers' own `explain`. It never
sweeps address ranges or ports. A server enters use only when a person
marks it.

### 5. The person chooses Work, Instance, or both

The panel in the page shows the Work and the Instance of a draft beside
what the library has. The cataloger brings both, only the Instance under
an existing Work, or only the Work. Elzevir suggests a Work with the
reason and never links one by itself. Completing an existing record adds
only the marked fields and erases nothing.

### 6. BIBFRAME through SRU first

BIBFRAME enters by the SRU record schemas that carry it, then by the
address of a record. MARC21 and UNIMARC stay for the servers that offer
nothing else, converted at the boundary. SPARQL, ActivityPub and Linked
Data Notifications are left out until a library needs one.

The record received is kept as it came, with its origin and date,
whatever its format.

## Paulo's choices

| # | Question | Choice |
|---|---|---|
| 1 | Does Elzevir ship a starting list of public servers? | Yes, as a separate data file, with every server unmarked |
| 2 | Does the list move to the database, edited on a screen? | Yes |
| 3 | Is discovery limited to published addresses? | Yes |
| 4 | May the community catalog receive records from the library? | No. It is read only |
| 5 | Is harvesting by OAI-PMH part of this lane? | No. Discovery only notes the addresses |
| 6 | May the discovery command ask real servers? | Yes, slowly, with a list Paulo sees first |
| 7 | When does the lane start? | Documents and client fixes now; the rest follows the migration queue |

## Consequences

- Three migrations: the servers, their health, and the origin of a Work
  brought without an Instance.
- The starting list is data, not code: `data/elzevir/`, with the source
  and the test date of each line. The core knows no institution.
- The [parity](../specs/catalog/copy-cataloging.md#8-parity) of the
  client is the query: the same search gives the same Z39.50 and SRU
  request as in Koha. What Koha does not have is proven by our own tests.
- `X-03` (what the Z39.50 and SRU servers of Elzevir still lack) and
  `W4-17` (BIBFRAME by OAI-PMH) are untouched. `W3-10` uses this search,
  so whichever comes second adapts to the first.

## Alternatives rejected

- **Porting the Python panel of koha.nexus.** It would add a second
  runtime to a system delivered as one program. Its server list, limits
  and pause rules are reused as data and as rules.
- **Grouping limits by autonomous system (ASN).** It needs an outside
  database kept up to date. Host, address and provider name serve.
- **A linking rule that acts alone above a score.** A wrong link joins two
  Works in silence and is hard to find later.
- **WebSocket.** The page only receives; server-sent events are enough.
