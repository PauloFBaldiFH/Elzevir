# REST API for the public catalog and patron account (v0)

> Status: v0, task 4.7. Implemented: 4.7a (items 1 to 7, catalog and contract) and 4.7b (items 8 to 17, patron account with tokens). Based on [doc 03](../../architecture/03-reconstruction-strategy.md), Phase 4, task 4.7, [search and record](search-and-record.md), the [patron account](patron-account.md), and [OPAC visibility](../catalog/opac-visibility.md). Reference: Koha's `api/v1` (`api/v1/swagger/swagger.yaml`, `Koha/REST/V1/Auth.pm`). Task criterion: **OpenAPI contract published and tested**.

An app, a municipal website, or another library's dashboard reads the public catalog and, with a patron token, the patron's account as JSON. The API is outside the parity list (CLAUDE.md, "Koha parity"). It has its own design using JSON from the BIBFRAME model, with no copies of Koha paths or objects, which expose `biblio` columns and MARC tags (the golden rule in [ARCHITECTURE_VISION](../../ARCHITECTURE_VISION.md)). It takes these ideas from Koha: public routes separate from staff, a published and validated contract, and one token per client.

## 1. Behavior

### General

1. All routes are under `/api/v1` at the same address as OPAC and respond with `application/json; charset=utf-8`. None reads the OPAC or staff cookie session.
2. The contract is a hand-written **OpenAPI 3.0.3** document served at `GET /api/v1/openapi.json`. It includes every API route, with parameters and the schema of every response. Routes outside the document do not exist.
3. Errors always use `{"error": "<código>"}` with fixed English codes (the consuming interface translates them):
   - `not_found` (404): route, record, or resource does not exist or is not public;
   - `gone` (410): the record was public and was withdrawn from the catalog ([record bin](../catalog/record-bin.md), item 57);
   - `bad_request` (400): parameter or body is invalid;
   - `policy_not_accepted` (403): the library requires its privacy policy to be accepted, and the patron has not ([its specification](privacy-policy-consent.md), item 6);
   - `password_change_required` (403): the staff set the patron's password, and the library asks for another one first ([patron account](patron-account.md), item 88);
   - `unauthorized` (401): missing token, expired token, or rejected card number and password;
   - `locked` (429): the card number is locked because of attempts (item 13);
   - `refused` (409): circulation rejected the request, with `reason` (item 17);
   - `unavailable` (503): catalog, index, or circulation failed.
   An unknown route under `/api/v1` returns `not_found` in JSON instead of the OPAC 404 page.
4. Dates are `AAAA-MM-DD` in the library time zone. Monetary values are in integer cents as in the core (`Money`).
5. No CORS yet, so a browser on another domain cannot read the API. A server client or app can read it.

### Public catalog (4.7a)

6. `GET /api/v1/search?q=&page=`: the OPAC [search and record](search-and-record.md) search with the same bounds: query truncated to 256 characters, 20 results per page, pages 1 to 500, a nonnumeric page read as 1, and an empty query giving an empty list unless an order or a refinement below is asked. Hidden Instances are omitted. It also reads the OPAC's [advanced search](../catalog/advanced-search.md) parameters (item 61): rows (`in`, `m`, and `q2`…`q8` with `in`, `m` and `op` of the same number), filters (`f`, repeatable), years (`year_from`, `year_to`) and order (`sort`), read as the OPAC's Catalog scope reads them; staff-only fields, filters and orders are ignored, and a browse row searches its words. The response:
   - `query`, `total`, `page`, `has_next`;
   - `results`: for each Instance, `instance` (number), `work`, `hub` (or `null`), `title`, `contributor`, `date`, `call_number` (or `null`), `content` and `carrier` (stable `ContentKind` and `CarrierKind` names such as `text` and `print`, or `null`), `items` and `available` (counts).
7. `GET /api/v1/instances/{id}`: the record for an Instance visible in OPAC. A hidden or missing Instance returns `not_found`, as does a nonnumeric `id`; one that was public and was deleted returns `gone`. The response includes what the record page shows, without MARC or Koha codes:
   - `instance`, `work`, `hub`, `title`, `work_title`, `other_titles`, `publisher`, `date`, `classification`, `summary`, `audience`, `genres`, `languages`, `content`, `carrier`;
   - `contributors` and `subjects`: lists of `{kind, name}`, with `kind` in `snake_case` (`person`, `organization`, `topic`, `place`…);
   - `identifiers` and `notes`: lists of `{kind, value}` (`isbn`, `issn`…; `general`, `contents`, `local`);
   - `relations`: list of `{kind, work}` (`translation_of`, `part_of`…);
   - `items`: each item with `branch` and `location` (registry name or `null`), `call_number`, `available`, and `status`, in OPAC order (item 7 of search and record): `lost`, `on_loan`, `in_transit`, `on_hold_shelf`, `withdrawn`, `damaged`, `restricted`, `not_for_loan`, or `available`, with `due` (the date) when checked out, and `note`, the Item's public note, when it has one ([item batches](../catalog/item-batches.md), item 19). Never the staff note, the barcode, accession number, or who has the item (LGPD).
   - `hosts` and `parts`: the hosts the record is part of and how many parts it has in the OPAC ([parts and host](../catalog/parts-and-host.md), item 26).

### Patron account with tokens (4.7b)

8. `POST /api/v1/patron/tokens` with JSON body `{"card": "…", "password": "…"}` (every API body is up to 4 KiB; invalid body gives `bad_request`) signs in as OPAC login does ([patron account](patron-account.md), items 5 to 8): same Argon2 verification using a dummy hash, same rejection count. On acceptance, respond **201** with `{"token": "…", "expires_in": 1800}`.
9. The token is random (256 bits, as with the OPAC session ID), kept in memory only, separate from cookie sessions. It expires after **30 minutes of inactivity** (account item 9), and each request using it renews the period. Restarting the server clears all tokens.
10. Patron routes require `Authorization: Bearer <token>`. Missing, unknown, or expired token gives `unauthorized` with `WWW-Authenticate: Bearer`. The token is not in a cookie, so there is no CSRF.
11. `DELETE /api/v1/patron/tokens/current` ends the request's token (**204**).
12. Responses with patron data carry `Cache-Control: no-store` (patron account, item 11).
13. Five rejections for a card in 15 minutes lock that card for 15 minutes, counting OPAC and API together (same counter). A locked card receives `locked` without checking the password.
14. `GET /api/v1/patron/account`: `name`, `card`, `branch`, `category`, `expires`, `restrictions` (`{kind, until, message}`, with `kind` `suspension`, `overdues`, `failed_notice` or `staff`, `until` `null` when only staff can lift it, and `message` what the staff wrote for the patron on a `staff` restriction, else `null`), `owed` (cents), and `keeps_history`. No CPF or address. A patron removed after token issuance gets `unauthorized` and the token is ended.
15. `GET /api/v1/patron/loans`: loans in earliest-due order (`item`, `title`, `call_number`, `branch`, `due` (date), `due_at` (instant, UTC), `renewals`, `renewals_left`, `on_site`, and `note`, the patron's note as `{text, written_at}`, or `null` when there is none or the library takes no notes). `GET /api/v1/patron/debts`: account lines, newest first (`date`, `kind`, the lowercase Koha type code (`overdue`, `lost`, `payment`, `writeoff`, and others from [account](../circulation/account.md), item 27), `amount` positive for debits and negative for credits, `outstanding`, and `reason`, the text the staff wrote on a manual charge or credit ([account](../circulation/account.md), item 39), or `null`).
16. `GET /api/v1/patron/holds`: holds, oldest first (`hold`, `title`, `pickup` (branch name), `placed_on`, `status` `pending`, `in_transit`, or `waiting`, `position`, `expires_on`, `suspended`, `suspended_until`, the day the suspended hold resumes or `null`, and `cancellation`, what the patron may do to give the hold up: `cancel`, `request`, `requested` or `desk`, and `pickup_may_change`, whether item 16b takes the hold as it stands). `POST /api/v1/patron/holds` with `{"instance": n, "pickup": n}` places a record hold, and with `"item": n`, an item of that record, an item-level hold, as the OPAC does ([patron account](patron-account.md), item 21): **201** with `{hold, position}`. Hidden or missing record gives `not_found`. Rejection gives `refused` with `reason` among `unavailable`, `pickup`, `restricted`, `debt`, `already_held`, `too_many`, `on_shelf` (the library's rule `onshelfholds` takes no hold while an item is on the shelf: [holds](../circulation/holds.md), item 4.8), `item_not_allowed` and `item_required` (the library's rule `opacitemholds` forbids choosing the item, or requires it: [holds](../circulation/holds.md), item 4.9), and `not_allowed`. An `item` that is not one of the record's gives `unavailable`. `DELETE /api/v1/patron/holds/{id}` cancels the patron's own hold that has not been set aside (**204**). For a hold waiting for pickup, when the library's rule lets the patron ask, it records the request to cancel it instead (**202**, also when repeated): the hold ends when the staff collect the item ([holds](../circulation/holds.md), items 41 to 43; Koha: `Koha::REST::V1::Patrons::Holds::delete_public`). A hold in transit, or waiting where the rule does not allow asking, gives `refused` with `set_aside`. A hold for another patron or already cancelled gives `not_found`.
16a. `PUT /api/v1/patron/holds/{id}/suspension` with `{}` or `{"until": "AAAA-MM-DD"}` suspends the patron's own hold that has not been set aside, indefinitely or through the date (**204**), as in OPAC ([patron account](patron-account.md), item 25a). Repeating changes the date. `DELETE /api/v1/patron/holds/{id}/suspension` resumes it (**204**). If set aside, return `refused` with `set_aside`. A hold for another patron or unknown gives `not_found`. An unreadable body or date gives `bad_request`. With `patrons_suspend = false`, both return `not_found`.
16b. `PUT /api/v1/patron/holds/{id}/pickup` with `{"pickup": n}` moves the patron's own hold to another pickup branch (**204**), as in OPAC ([patron account](patron-account.md), item 25b). `refused` has `set_aside` when the item already waits for the patron, `not_allowed` when the library does not let patrons move a hold in this state, and `pickup` when the branch does not serve. A hold for another patron or unknown gives `not_found`. An unreadable body gives `bad_request`.
17. `POST /api/v1/patron/loans/{item}/renewal` renews the patron's own loan under server circulation rules ([renewal](../circulation/renewal.md)): **200** with the new due date, or `refused` with `reason` among `on_site`, `too_many`, `overdue`, `owing`, `on_hold`, `too_soon`, `no_due_date`, `restricted`, and `no_loan`. Look for `{item}` among the patron's own loans. An Item they do not have gives `not_found`.
17b. `PUT /api/v1/patron/loans/{item}/note` with `{"text": "…"}` writes or changes the patron's note about their own loan, and removes it with an empty text (**204**), as in OPAC ([notes about loans](../circulation/loan-notes.md), items 2, 3 and 10). `refused` has `not_allowed` when the library takes no notes and `too_long` above 500 characters. An Item they do not have on loan, or have for use in the library, gives `not_found`. An unreadable body gives `bad_request`.

### Reports of the library

18. `GET /api/v1/reports/{id}` gives the result of a report the library marked for it ([report studio](../operations/reports.md#reports-by-address)): `version`, `title`, `columns` (the headings), `rows` (each line as a list of texts, numbers, and `null`), `total`, and `totals` (what the columns come to, when the report has totals). The questions of the report are parameters, `q.` and the name of each. `Last-Modified` says when it ran, which is up to its validity ago. A report for the staff takes `Authorization: Bearer <key>` with a key made in Elzevir by an account that runs reports, and the answer carries `Cache-Control: no-store`; one marked public takes none. Besides the errors of item 3: `unauthorized` for a missing, unknown, or ended key, `forbidden` (403) when the account of the key may not read what the report reads, `bad_request` with `question`, the name of the parameter that is missing or wrong, `too_large` (422) for more than 10,000 lines or 4 MB, `too_slow` (422), and `busy` (429). With a key, a report that is not marked is `not_found`. Without one, every number that is not of a public report is `unauthorized`, so the answer never says what exists.

## 2. Edge cases

- `GET /api/v1/instances/abc` and `/api/v1/instances/99999999999999999999`: `not_found`.
- API route with wrong method: **405** with `{"error": "method_not_allowed"}`.
- If patron accounts are disabled on the server, routes under `/api/v1/patron` give `not_found`, like `/conta`.

## 3. Tests

- 4.7a: the OpenAPI document is valid JSON, version 3.0.3, and each path in it responds without a route-level 404. Each example test response runs through a minimal schema checker (types, `required`, `properties`, `items`, `nullable`, `enum`, `$ref`) using the document schema. No router route under `/api/v1` is outside the document.
- Search with hidden Instance, hidden record, checked-out (with `due`) and lost item, invalid `id` and unknown route.
- 4.7b, end to end on the real server, with each response passing the same schema checker: token issued, used, and ended; missing token and forged token; invalid body; account without CPF; debit from overdue check-in; accepted and rejected renewal (`too_many`); another patron's Item (`not_found`); OPAC session does not accept the token; hold placed, repeated (`already_held`), listed and cancelled; API attempts also lock in OPAC.
