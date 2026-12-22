# Code tables: names imported from Koha and edited on screen (v0)

> **Attention (2026-11-14):** the complete BIBFRAME directive ([ADR 0003](../../adr/0003-complete-bibframe.md), [spec](complete-bibframe.md)) replaces this spec at stage 4. Item types cease to exist, branches get their own registry, and locations and collections become lists of names per branch. This spec remains in effect until then.
>
> Status: v0, requested by Paulo on 2026-11-14 during review of the item grid. Based on the [bibliographic model](bibliographic-model.md) §2 (tables `branches`, `item_types`, `terms`), [items](items.md) item 29 (every screen shows the name instead of the code), and [command line](command-line.md). Criterion: **after importing the names from Koha, every screen shows the Koha name where one exists, instead of a Koha code like `B1` or `T1`**.
>
> **Partly superseded by stage 4c** ([complete BIBFRAME](complete-bibframe.md) item 23d). The `/equipe/admin/codigos` screen was removed. Names are edited in `/equipe/admin/cadastros`. The `koha-codes` command remains and writes through the boundary.

Two parts, each in its own PR:

- **a, names from Koha:** the `catalog.name_codes` command and the `elzevir koha-codes` role (items 1 to 13).
- **b, screen:** the page listing and renaming the codes (items 14 to 19).

## 1. Behavior

### Tables

1. There are four: **branches** (`branches.name`), **item types** (`item_types.description`), **locations**, and **collections** (`terms.label`, vocabularies `Location` and `Collection`). Records and batches store the code, which stays fixed. People read the name.

### Command

2. `catalog.name_codes` (`CatalogCommand::NameCodes`) receives a list of `(tabela, código, nome)` and, in one transaction:
   - updates the name of a code already in the table if it differs;
   - creates a code with that name if it does not already exist (so the grid list includes Koha branches and item types that have no item here yet).
3. Leading and trailing spaces are trimmed from both code and name. An empty code, an empty name, a code over 64 characters, or a name over 256 characters is rejected (`CatalogRefusal::BadCodeName`, with the position), and nothing is written.
4. The response gives the counts of codes created, renamed, and already identical.
5. Renaming leaves every record as it was because records store the code. Consequently, the Instances' `row_version` stays the same. The OPAC caches pages by record version. Renaming while the server is running (the screen, part b) clears those pages.

### `elzevir koha-codes --data-dir DIR --url URL --user USUÁRIO`

6. Logs in to the Koha staff interface at `URL` as `USUÁRIO`, using the password from `ELZEVIR_KOHA_PASSWORD` (never from the command line, which stays in the history and the process list). Login uses the form from the screen (`mainpage.pl`, `login_op=cud-login` with the CSRF token from the page), so it requires neither `RESTBasicAuth` nor an OAuth key in Koha.
7. If Koha is behind a proxy requiring a second HTTP username and password, supply them through `ELZEVIR_KOHA_BASIC_USER` and `ELZEVIR_KOHA_BASIC_PASSWORD`.
8. Reads through the REST API all at once (`_per_page=-1`):
   - `GET /api/v1/libraries`: `library_id` → name (`name`);
   - `GET /api/v1/item_types`: `item_type_id` → `description`;
   - `GET /api/v1/authorised_value_categories/LOC/authorised_values`: `value` → `description`;
   - `GET /api/v1/authorised_value_categories/CCODE/authorised_values`: the same for collections.
9. Descriptions arrive as stored by Koha, including parentheses ("(Estantes gerais)"). Anyone wanting a different name can rename it on screen.
10. Input limits: each response is at most 4 MiB and 10,000 entries. An entry without a code or a name is skipped and counted. The command validates the rest (item 3).
11. Writes everything in a single `catalog.name_codes` call. The report on standard output gives the number read, created, renamed, and unchanged per table. Skipped entries go to standard error.
12. Exits **0** on a successful write and **1** if login fails, a response is not JSON in the expected format, the password was omitted, or the command rejects the request. Nothing is written in these cases.
13. Like the other roles, it locks the data directory ([command line](command-line.md), item 10). It runs with the server stopped.

13a. The switch from Koha reads the names of locations and collections from the dump ([cutover](../migration/koha-cutover.md), item 8a), so it does not need this command. It uses `catalog.name_koha_places`, which follows items 3 and 4 and names only the places that still have their code as the name.

### Screen (part b)

14. `GET /equipe/admin/codigos` lists all four tables, with the code and name on each row, for anyone with cataloging permission (no session: redirect to login; missing permission: 403). The staff home page links to it.
15. Each row is a regular HTML form with no JavaScript. The name is edited inline, and `Enter` (or "Save") sends `POST /equipe/admin/codigos` with the table, code, name, and session CSRF token. The server writes using `catalog.name_codes` on behalf of the signed-in user (`audit_log`), clears the cached OPAC pages (item 5), and redirects back to the table with the "Saved" notice.
16. The last row of each table adds a new code and its name through the same `POST`. An existing code only changes its name.
17. A missing or overly long code or name (item 3) returns the page with 422 and the Fluent message. No session: 401. Wrong token or missing permission: 403. Unknown table: 400.
18. Deleting codes is out of scope because an item can point to one.
19. All interface text comes through Fluent. Names are data and appear as saved.

## 2. Origin in Koha

- Branches: `admin/branches.pl`, table `branches` (`branchcode`, `branchname`); API `Koha::REST::V1::Libraries`.
- Item types: `admin/itemtypes.pl`, table `itemtypes` (`itemtype`, `description`); API `Koha::REST::V1::ItemTypes`.
- Location and collection: `admin/authorised_values.pl`, categories `LOC` and `CCODE` (`authorised_value`, `lib`, `lib_opac`); API `Koha::REST::V1::AuthorisedValues`.
- Koha permission for API reads: `catalogue`.

## 3. Parity

`livre`: the names are for display. MARC export still uses codes (`952 $a`, `$b`, `$c`, `$8`, `$y`).

Tests:
- `crates/elzevir-app/src/koha_codes.rs`: reading all four responses, with fixtures of actual oracle responses (2026-11-14) reduced to the fields in use; limits; skipped entries.
- `crates/elzevir-store/tests/codes.rs`: creating, renaming, and retaining; rejection without any write.
- `crates/elzevir-web/tests/staff_catalog.rs` (`a_cataloguer_lists_and_renames_the_codes`): permissions, token, rejection, and saving through the screen.
- `crates/elzevir/tests/koha_codes.rs`: the binary against a simulated local Koha (CSRF login and all four routes), saving the names. Missing password and refused login exit with 1.
