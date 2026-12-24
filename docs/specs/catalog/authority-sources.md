# Authority sources (v0)

> Status: v0, task 4.4. Based on the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md) §17.1, [draft sources](draft-sources.md), [Z39.50 client](z3950-client.md), [capture station](capture-station.md), and [authorities](authorities.md). Task criterion: **the authorized name and identifier reach the block without automatic saving**.

Someone linking an author or subject to a Work wants the authorized form from an authority database (Library of Congress, National Library, VIAF, another network) instead of typing the name from memory. This task puts authority search behind the same infrastructure as draft sources, as Koha does with its authority Z39.50 servers (`C4::Breeding::Z3950SearchAuth`): Z39.50 or SRU servers that return MARC21 authority records, configured by each library.

The task has two parts, each in its own PR:

- **4.4a, search:** configuration, queries, authority record reading, and the port, with `elzevir authority-search` (items 1 to 15).
- **4.4b, screen:** search in the "+ Authority" panel, approval, and the identifier saved with the link (items 16 to 24).

## 1. Behavior

### Configuration (4.4a)

1. An authority server is a server of the library's list ([copy cataloging](copy-cataloging.md), section 1) that holds authority records. In `elzevir.toml`, whose servers enter the list once, it is a `[[draft_sources]]` entry with `records = "authority"`. Without the key or with `records = "bibliographic"`, the server is bibliographic, as before. This applies to `kind = "sru"` and `kind = "z3950"` with the same keys.
2. Authority servers do not appear in the capture station or in `elzevir draft-search`. Bibliographic servers do not appear in authority search. Each search follows the order of the library's list.
3. For SRU, an authority server's `fields` map uses keys `personal_name`, `corporate_name`, `meeting_name`, `name`, `subject`, `uniform_title`, and `any`. `any` and `subject` serve both kinds. The other bibliographic keys (`isbn`, `title` and so on) are errors on authority servers, and the other authority keys are errors on a bibliographic server.
4. An authority draft's origin is `sru:<name>` or `z3950:<name>`, as with bibliographic search.

### Query (4.4a)

5. The query contains the **name** (text, up to 256 characters, nonempty) and the **class** from the authorities panel (person, family, organization, event, topic, place, title, genre/form, period).
6. The class selects the Koha search field (`C4::Breeding::_auth_build_query`):

   | Class | Koha field | Bib-1 | `fields` key |
   |---|---|---|---|
   | person | `authorpersonal` | `1=1` | `personal_name` |
   | organization | `authorcorp` | `1=2` | `corporate_name` |
   | event | `authormeetingcon` | `1=3` | `meeting_name` |
   | family | `nameany` | `1=1002` | `name` |
   | title | `uniformtitle` | `1=6` | `uniform_title` |
   | topic, place, genre/form, period | `subject` | `1=21` | `subject` |

7. In Z39.50, the query is a Type-1 term with the attribute from the table in UTF-8, as in [bibliographic search](z3950-client.md) (item 7). In SRU, it is `<índice>="<nome>"` with the index for the key in the table. If that key is missing, use the `any` index. If both are missing, use the name without an index, with the same escaping as in [bibliographic search](draft-sources.md) (items 8 and 9).
8. Pages of 20 records through page 50, as in bibliographic search.

### Authority record (4.4a)

9. Each record arrives as MARC21 (MARCXML for SRU, ISO 2709 for Z39.50 with the character set in item 21 of the Z39.50 client). The MARCXML reader accepts authority records only here. Import continues to reject them. A record that is not an authority (leader 06 other than `z`) or has no `1XX` heading is skipped and counted, as with unreadable records.
10. The **heading** comes from the first `100`, `110`, `111`, `130`, `148`, `150`, `151`, or `155`, read by the same rule as the corresponding subject field in import (`600` to `655`, [MARC21 mapping](marc21-mapping.md)): the name with its parts (dates, numbering, title) or the term, and subdivisions `$v`, `$x`, `$y`, and `$z` following ` -- `. The approved heading is thus the same as what import would write.
11. The **class** comes from the tag: `100` is person (family with first indicator `3`), `110` organization, `111` event, `130` title, `148` period, `150` topic, `151` place, and `155` genre/form.
12. **Dates** are `$d` of `100`, when present.
13. The **identifier** is the control number in MARC21 `$0` form, `(<003>)<001>`, keeping spaces from `001`. With no `003`, use only `001`. Without `001`, the record has no identifier but remains on the list.
14. The list also shows up to three **variant forms** (`400` to `455`), each read like the heading, to distinguish namesakes.
15. `elzevir authority-search --data-dir <pasta> --name <nome> --class <classe> [--page <n>]` queries authority servers and prints the total and one line per record (heading, class, identifier, and variants) for each server, as with `draft-search`.

### Screen (4.4b)

16. With at least one authority server in the library's list, in use or listed ([copy cataloging](copy-cataloging.md), items 4a to 4f), the "+ Authority" panel ([authorities](authorities.md), item 6) has a **"Search sources"** button. Without a server, the button is hidden and the route in item 18 returns 404.
17. The button queries with the name and class already entered in the panel. One search asks every server ([copy cataloging](copy-cataloging.md), items 13 to 15b), and each response appears on arrival, as in the [capture station](capture-station.md) (items 4 and 5): matches (with "Next page"), no matches, no response, or refused.
18. `GET /equipe/acervo/fontes-de-autoridade/{id}?name=&class=&page=`, with the class by its form name (`person`, `genre_form`, `temporal`…), queries only the server with that number in the list, among the ones the operator asks, and returns the response HTML fragment. An empty or overlong name or an unknown class returns 422. An unknown server returns 404. A session and `cataloguing` permission are required.
19. **"✓ Approve" writes nothing**. It fills the panel with the record class and heading and keeps the identifier in a hidden row field, displayed as "From <server>: <identifier>." The server does not keep search results. The heading and identifier return from the browser as entered text and follow the panel's usual rules. Changing the name by hand after approval discards the identifier because it no longer describes the entered name.
20. Linking ([authorities](authorities.md), item 8) accepts the approved identifier and writes it as `$0` (authority record) of the linked contribution or subject, like the identifiers from MARC ([authorities](authorities.md), item 16). Place of publication does not store an identifier in this task, and any identifier submitted with it is rejected (422 on the field). A heading linked with an identifier follows the identity rule for headings with identifiers from migration 61. It becomes a separate authority for that link instead of reusing another of the same name without an identifier.
21. The identifier has at most 256 characters (longer returns 422 on the field). It is text and enters `$0` as received. The authority block shows it like other identifiers ([authorities](authorities.md), item 16), which become links only when they are web addresses.
22. Exported MARC writes the identifier as `$0` of `1XX`/`7XX` or `6XX` of the linked Work.
23. The received authority record is not stored. Only the heading, class, and identifier reach the panel. Elzevir does not yet have its own authority records (outside this task).
24. Query logging follows the [capture station](capture-station.md), item 15, using the dedicated authority-source event.

### Reviewing a source page (IA11a)

25. Before approval, flag a class different from the requested one, a missing control number and a query matching a variant but not the full heading. Use the [duplicate review](authority-merge.md) spelling comparison. A search can legitimately return several classes.
26. Within this page of one source, point out different known dates or different known control numbers for the same name and class. Compare personal names without a trailing, separately supplied date after a space. Keep qualifications and subdivisions. Compare control numbers exactly, including agency and internal spaces. Preserve repeated spaces on screen. Flag the same number on different headings or classes. Missing values do not contradict known ones.
27. These are prompts to check the source, never identity decisions. Keep source order, identifiers and the existing class/role restrictions. Display the prompts separately from untrusted source text. Only explicit approval fills the form. No additional lookup, ranking, save or change to the CLI.
28. Recheck the session and the active account's staff and cataloguing grants before sending a validated query and before returning the results. Discard a late answer on logout (401), lost grants or changed identity (403), or directory failure (503). Do not cache the fragment.

## 2. Origin in Koha

- Search: `C4::Breeding::Z3950SearchAuth` and `_auth_build_query`, through servers in `z3950servers` with `recordtype = 'authority'`. Screen at `cataloguing/z3950_auth_search.pl`.
- Approval: `ImportBreedingAuth` saves the record in the reservoir, and the authority editor opens with it. Nothing goes to the catalog before saving.
- Intentional differences:
  - search remains inside the "+ Authority" panel, without a separate window;
  - Elzevir keeps only the heading and identifier, without storing the authority record (it has no authority records of its own);
  - the query uses one field selected by class. Koha offers all fields in the form.

## 3. Parity

`livre` (interface and configuration). The query follows Koha attributes. Tests use authority records saved as fixtures, never the network.

## 4. Outside this task

- Individual database APIs (id.loc.gov, VIAF, Wikidata) beyond SRU and Z39.50.
- Elzevir's own authority records and authority import.
- Authority lookup in the block of an already saved agent or subject (replace the name or add an identifier).
