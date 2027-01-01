# Digital deposit — Stage 1 contract

Each Instance has at most one deposit with a stable page. Collection membership
is many-to-many and supports navigation. Cataloging staff manage the files.
An administrative file always requires staff access.

Publication requires an Instance visible in the OPAC and an intact, current
version of the public primary file. For public access, a hidden Instance or
draft returns 404, a withdrawn deposit page returns 410, and its files return
404. Only staff can retrieve a previous version. Withdrawing the current
primary version of a published deposit requires withdrawing the deposit as
well. Withdrawal never promotes an older version. Republishing requires
checking the publication conditions again.

The object store installs immutable bytes, verifies SHA-256, and holds the
reservation until the writer decides. The writer checks the operation key
before the expected revision and commits metadata, audit, and the reindexing
effect in one transaction. The in-memory simulation distinguishes interruption
before installation, interruption before commit, and loss of the response
after commit.

Active reads, uploads, and backups block maintenance. Abandoned temporary
files become eligible after 24 h. Unreferenced permanent objects become
eligible seven days after first observation, followed by another check under
mutual exclusion. Withdrawn and older versions retain their references. The
module tests use a thesis with a PDF, a spreadsheet, and an administrative
form. The deduplication case shows that access depends on the file association
even when the bytes are identical.

## Offline pilot (Stage 2)

The `elzevir repository --data-dir DIRETORIO` CLI operates under the
institution's exclusive `elzevir.lock`. The server and offline backup
already hold this lock. Online backup runs inside the server. The audit
identifies the local operator as reserved actor 0. The database must exist.
`elzevir repository --help` lists commands and parameters. Public IDs
are 128-bit hexadecimal numbers. To retry an upload, keep the operation key,
file, and expected revision.

Migration 62 stores metadata only. Objects are kept in the private directory
`repository/objects/sha256/ab/cd/HASH`. Temporary storage is on the same
volume. Defaults are 1 GiB per file, a 2 GiB free-space reserve, and 256 KiB
buffers. Maintenance starts in dry-run mode. Use `maintain --apply` to
record first observations and remove eligible files. The backup format at this
stage covers SQLite metadata. Preserving the bytes also requires copying the
object directory under mutual exclusion.

Before publishing a backup, the binary records the hashes referenced by its
SQLite image in the private `repository/maintenance/backup-pins.sqlite`
index. Collection consults the index even after restoring an earlier catalog.
As long as the local backup file exists, it protects its objects. After the
last local backup expires, the next observation starts the seven-day grace
period. Copies exported to another machine must include the objects.

## Portable full backup (Stage 3)

A full backup includes the objects referenced by any version in the SQLite
image, including older, withdrawn, and restricted versions. With objects,
the manifest uses format 3. Each `object-<sha256>` entry gives its size
in bytes and its lowercase hexadecimal SHA-256. Two files with identical
bytes occupy one entry. Permissions for each association remain in the
SQLite image. The copy includes restricted documents and uses the
institutional backup's age encryption.

`elzevir backup now` uses the online writer's consistent image or the
offline lock. Before publishing the file, the system authenticates the copy,
checks the size and hash of each entry, and compares the inventory against
the SQLite image. A missing or corrupt object prevents publication. The pilot
limit is 8,192 distinct objects per full backup, a manifest of up to 2 MiB,
and up to 512 GiB across the uncompressed entries.

To move the collection to another installation, use `backup export` to
obtain the archive and `backup key` to export the recovery key through
a separate channel. `backup verify --input ARQUIVO --recovery-key CHAVE`
authenticates and verifies the copy. Run `backup restore --input ARQUIVO --recovery-key CHAVE
--data-dir DESTINO --confirm-restore` with the destination institution
initialized and stopped. On success it prints `{"state":"completed","next":...}`
on standard output, like the other backup actions that print JSON.
Restore checks and installs objects before replacing
the catalog. It reuses intact objects and rejects collisions with different
content. Object installation uses hard links on the destination's private
volume and preserves 2 GiB of free space. A failure before the swap leaves the
active catalog in place. Installed objects without references follow the usual
collection grace period.

Older backups (formats 1 and 2) and database-only backups remain readable.
For those copies, verification covers the SQLite image and the other declared
entries. To recover digital documents, the operator must separately restore
the source object directory.

## Public OPAC access (Stage 4a)

The OPAC bibliographic record links to the published deposit. The stable page
`/repository/{deposit}` links back to the record and lists intact, current
public files. Each download link uses
`/repository/{deposit}/files/{file}/versions/{seq}`. IDs use 32 lowercase
hexadecimal digits. GET and HEAD apply the same authorization. A withdrawn page
returns 410. Hidden Instances, drafts, restricted associations, and older
versions return 404 to visitors. An authorized download with an unavailable
object returns 503.

Delivery uses an attachment, checks size and SHA-256 before sending headers,
and streams the entire file in chunks of up to 256 KiB. A request with
`Range` also goes through authorization and receives the whole file
(200). The slots of a download are those of stage 5, item 12.
Responses ask clients and intermediaries to revalidate with the origin on
each access. The CLI still handles deposits and publication.

## Tantivy discovery (Stage 4b)

The OPAC provides an entry at `/repository`. Without search terms, it lists
published deposits for visible Instances. The `q` parameter searches
bibliographic metadata and digital collection names. The `collection`
filter selects an exact ID, even when two collections have the same name. Each
result links to the deposit and its collections. Pages use the OPAC limits
(20 results, 256 query characters, and up to 500 pages).

The index keeps one document per Instance. The existing
`ReindexInstance` consumer updates deposit presence and collection
names and IDs. File labels, object contents, versions, and administrative data
are outside this projection. An index schema change uses the existing rebuild
from the outbox. A new result may be absent between the SQLite commit and the
Tantivy update. Before display, the query checks publication, visibility, and
collection membership in SQLite. Withdrawing a deposit may temporarily
shorten a result page.

Stage 5 replaces this entry and its separate query with the catalog search in
the Repository scope (items 2, 5 and 8). The checks in SQLite stay.

## Staff operations (Stage 4c)

At `/equipe/repositorio`, the cataloger opens the deposit by Instance
number or creates a draft for it. The record allows staff to create and
associate collections, register logical files, upload or replace versions,
publish, withdraw, and retrieve an exact version. Withdrawing the current
primary file of a published deposit requires confirming the withdrawal of
both. Older versions remain available for staff review.

All routes require a staff session with cataloging permission. Mutation forms
require a CSRF token. The audit records the session actor. Writes use the
server's single queue and the same transaction as the CLI. An upload reserves
an institution slot and can commit the version only after the end of the form
arrives. The upload uses the 1 GiB limit, the store's free-space reserve, and
the expected revision displayed in the form. A retry retains the operation key.
While the slot is taken, the upload answers 503 after reading at most 64 KiB of
the form (for up to 2 seconds), so that a short request receives the refusal
instead of a reset connection.

Stage 5 opens this screen from the Instance record and removes the Instance
number field (items 16 and 19). Permissions, CSRF, audit and the upload rules
stay.

## Integration with the catalog (Stage 5, task 9.11)

Approved by Paulo on 2026-12-06 after an audit of stages 1 to 4c. The
repository is a part of the catalog, not a separate system: a deposit belongs
to one Instance, search for deposits is the catalog search with a filter, and
a deposit's files are shown in its Instance's record. Stages 1 to 4c stay in
force except where an item below replaces them. The tables, the object store,
versions, audit, backup and the publication rules do not change.

### Principle

1. **One search box.** Neither the OPAC nor the staff interface draws a second
   search box for the repository. The header bar's scope selector chooses
   between the catalog and the repository ([interface](../../UI_BIBFRAME_INTERACTION_SPEC.md)
   §22 and §23).
2. **One query.** Repository search is the catalog query with the
   repository filter of item 5. It uses the same field boosts, word completion
   ([search](../catalog/search.md), item 5a), facets, sort and result list as
   catalog search. `SearchScope::Repository` and the `discover` function are
   removed.
3. **One record.** The OPAC record page and the staff Instance record show the
   deposit. No other page describes the resource.

### OPAC

4. **Scopes in the bar.** The OPAC bar gains the scope buttons of the staff
   bar, with two scopes: Catalog (`escopo=acervo`, the default) and Repository
   (`escopo=repositorios`). The Repository scope appears only when the
   institution has the repository enabled. Without scripts the scopes are radio buttons of the
   same form. An unknown `escopo` value is treated as Catalog.
5. **The repository filter.** `GET /search?escopo=repositorios&q=` keeps only
   Instances with a published deposit, as stage 4b did. Without text, it lists
   them all. Before display, the query still checks publication, visibility and
   membership in SQLite (stage 4b). The page limits are the OPAC's (20 results,
   256 characters, up to 500 pages).
6. **Facet.** Search in the Repository scope shows a "Digital collection"
   facet named `digital_collection`. Its value is the collection's 32-digit ID,
   and its label is the collection's name, so two collections with the same
   name stay apart. Counts follow the facet rules ([facets](../catalog/facets.md),
   items 2 to 4). The facet is not offered in the Catalog scope.
   On the OPAC it is a menu in the strip above the results, and the chosen
   collection is a chip whose × drops it. The OPAC reads one
   `f=digital_collection:…` value, the last, and only in the Repository scope;
   other `f` values are ignored there. A chosen collection deleted since keeps
   the facet's name as its label. The REST API keeps the Catalog scope.
7. **Results.** A result with a published deposit carries a "Digital" badge
   with the icon of its primary file's format, in both scopes. The format
   groups are those of the `file_format` filter, each shown with the icon of
   an RDA content type: PDF and text documents as text, images as still image,
   audio, video as moving image, spreadsheets as dataset, and other files with
   the online carrier icon. The badge is read from SQLite with the page's
   results, so a withdrawal removes it before the index catches up.
8. **Old address.** `GET /repository?q=&collection=` answers 308 with
   `/search?escopo=repositorios&q=…&f=digital_collection:…`. An invalid
   collection ID is dropped from the redirect. `page` is kept.
9. **Record page.** `/record/{id}` gains "Digital files" after the
   family canvas, the first part of its "Online access" block
   ([electronic resources](../acquisitions/electronic-resources.md), item 35). It lists the current public files of a published deposit:
   label, role (primary first, then supplements in their order), format, size,
   and the actions "View" (item 13) and "Download". Labels and administrative
   files never appear. Like the copies, the block is read on each request
   and is never part of the body cached by record version
   ([OPAC search and record](../opac/search-and-record.md), item 9), because a
   deposit changes without changing the Instance. Within each role, files
   come in their position (item 19), and files that share a position by label.
   Sizes are shown
   in bytes below 1 KB, then in KB, MB or GB (powers of 1,024) with one
   decimal. The block's heading carries the permanent link to the deposit page
   (item 10). A published deposit with no listable file, such as one whose
   object is missing, shows the block with "No files are currently available
   for download." When the repository's metadata cannot be read, the record
   is shown without the block.
10. **Stable deposit page.** `/repository/{deposit}` remains the stable
    address that citations and OAI-PMH give. It shows the record body of its
    Instance with the "Digital files" block, in the OPAC layout. It keeps the
    answers of stage 4a: 410 for a withdrawn deposit, 404 for a hidden
    Instance, a draft or an unknown deposit.
11. **Home page.** The separate "Institutional repository" link on the OPAC
    home page is removed. The scope selector replaces it.

### Viewing and download

12. **Slots.** Search, the record page and the deposit page no longer take a
    repository slot. Only file transfers do: 64 per institution, and 6 for one
    visitor, by the network address, so that a few slow connections do not
    keep the others from downloading. A visitor whose address is not known
    counts only among the 64. With no slot left, a download answers 503, never
    a page. Two files are read for their check at once; a download waits up to
    20 seconds for its turn, and then answers 503. Since pages are no longer bounded, a page lists a current public file
    when its object is present with the recorded size, without reading its
    bytes. The download still checks size and SHA-256 before its headers
    (stage 4a), so a damaged file of the right size is listed and its download
    answers 503.
13. **Viewing in the browser.** "View" uses
    `/repository/{deposit}/files/{file}/versions/{seq}?view=1`. Only the
    current version of a public file can be viewed, and only when its media
    type is `application/pdf`, `image/png`, `image/jpeg`, `image/gif` or
    `image/webp`, or a recording ([below](#audio-and-video-on-the-record-w7-16)).
    On the record page "View" opens the file in a panel over the
    record (Paulo, 2026-12-06): a PDF in a frame, for the browser's own viewer,
    and an image as an image, with the file's label and "Download" above it.
    `Esc` or the close button closes the panel and lets go of the file. Without
    scripts the link opens the file in a new tab. The answer uses
    `Content-Disposition: inline`, `X-Content-Type-Options: nosniff` and
    `X-Frame-Options: SAMEORIGIN`, so only the site's own pages can frame it.
    An image gets
    `Content-Security-Policy: sandbox; default-src 'none'; frame-ancestors 'self'`.
    A PDF gets `default-src 'self'; frame-ancestors 'self'; form-action 'none'`,
    with no `sandbox` directive, because a sandboxed document can stop the
    browser's PDF viewer. These replace the policy every other page carries,
    which forbids framing. The browser test of part e opens both in Chromium
    and Firefox; headless browsers download a PDF instead of drawing it, so for
    the PDF the test checks the answer and that nothing was refused.
    Any other type is sent as an attachment, as before, and nothing may frame
    it. Koha also opens PDF files inline and sends the rest as attachments
    (`Koha::UploadedFile::httpheaders`). Elzevir adds the image types because
    they cannot run scripts.
14. **Ranges.** A download or a view with one `Range` request answers 206 with
    that range, after the same authorization and the SHA-256 check of the
    whole object. Several ranges, or an invalid range, receive the whole file
    (200). An unsatisfiable range answers 416.

### Staff

15. **Repository scope.** The staff scope `repositorios` (`Alt+P`) leads to
    `/equipe/acervo?q=…&f=deposit:any`. It requires cataloging permission and
    an enabled repository, and uses the catalog tone. The catalog listing
    gains the `deposit` filter with the values `any`, `draft`, `published`
    and `withdrawn`, shown as segmented buttons in the strip when the scope is
    Repository. A listing with a `deposit` filter is in the Repository scope:
    the bar arrives with that scope chosen. A search sent in the Repository
    scope keeps its `deposit` value, or gains `any` when it has none. A search
    sent in the Catalog scope drops the `deposit` filter. Staff search finds
    drafts and withdrawn deposits, and hidden Instances, as staff catalog
    search does.
16. **Digital files card (Paulo, 2026-12-06).** In the cataloging canvas
    ([interface](../../UI_BIBFRAME_INTERACTION_SPEC.md), §5.1), an Instance
    with a deposit has a "Digital files" card in the Items column, under its
    item pills, joined to the Instance by a connecting line labelled "digital
    copy". An Instance without one offers "+ Digital files" among the
    Instance block's actions, which creates the draft and opens the deposit
    screen. Both are drawn only for an operator with cataloging permission
    and only when the repository is enabled, so a library of printed books
    sees no empty cards.
    - The card shows the deposit's state at once, and the current version of
      each file when the family opens: label, role, format icon and size. A
      file only staff may read is marked. A file without a current version
      shows as having none.
    - "View", for PDF and the images of item 13, opens the file inside the
      card: the card grows to the width of the Items column and the height of
      the window, like the item grid, and shows the PDF in a frame or the
      image. `Esc` closes the viewer, and a second `Esc` leaves the focus.
      The file comes from the staff download route with `view=1`, under the
      headers of item 13, staff files included. Every other type is only
      downloaded.
    - "Manage" goes to `/equipe/acervo/instancia/{id}/deposito`, which answers
      303 to the deposit's own screen, `/equipe/repositorio/{deposit}`. For an
      Instance without a deposit it shows the title and the button that
      starts one. Starting it twice opens the same deposit.
    - `/equipe/repositorio` without an Instance answers 308 to
      `/equipe/acervo?f=deposit:any`, and `/equipe/repositorio?instance=N`
      answers 308 to the Instance's deposit screen. The Instance number field
      is removed.
    The card carries no patron data and nothing from the deposit's audit.
17. **"New".** The "New" menu entry "Digital deposit" opens the catalog in the
    Catalog scope, since a new deposit belongs to an Instance that has none
    yet, with a notice to focus the Instance and use its "+ Digital files"
    action. The home page and the menu show one Repositories module, which leads
    to the Repository scope.
18. **Print Instances.** A deposit may belong to any Instance. When the
    Instance is described as `bf:Print`, the deposit screen shows an
    informative note that the files are a digital copy of a printed edition.
    The note blocks nothing and asks for no other Instance (Paulo,
    2026-12-06). The class is read with the deposit screen, so a change of
    class shows the next time the screen opens.
19. **Deposit screen.** It uses the staff cards. A head card carries the
    Instance's title, the deposit's state, the hidden-Instance note, the link
    to the public page of a published deposit, and "Publish" or "Withdraw
    deposit". Each file is a card with its label, role, access, and the
    format, size and number of its current version, in the order of item 9.
    Its versions are a table, newest first, with number, upload date and time
    in the library's time zone, the operator's login, file name, size and
    status (current, older or withdrawn), and the actions "Download" and
    "Withdraw" on each row. Every version can be downloaded, withdrawn ones
    included (stage 4c). "Withdraw" opens a confirmation in the row and is
    absent from withdrawn versions; on the current public primary file of a
    published deposit the confirmation also requires ticking that the deposit
    is withdrawn too, as stage 4c requires. A file without versions says so. On a narrow
    screen each row becomes a block with its column names. No action asks for
    a typed version number. Uploading keeps the operation key and expected
    revision of stage 4c, and adding files and collections keep their forms.
    Each file card has "Move up" and "Move down", which move the file one
    place among the files of its role (the primary file is alone in its
    role); the first and the last of a role cannot move past the end, and a
    request that tries is refused. A move numbers that role's files from 0
    in their listed order, so files added before positions existed, which
    share position 0 and list by label, keep their order. A new file goes
    last in its role. The order is the one the canvas card and the OPAC use
    (item 9). Moving is audited as `repository.move` and changes neither the
    index nor any cached page.

### Index

20. The index document of an Instance gains, for staff, the deposit state
    (`draft`, `published` or `withdrawn`), and, for everyone, the media types
    of the current public files of a published deposit. Version history,
    file labels, object contents and administrative data stay outside the
    index. The public filter of item 5 uses only published deposits.
    Filters name them `f=deposit:…` (`any`, `draft`, `published`, `withdrawn`),
    `f=digital_collection:…` and `f=file_format:…` (the groups of item 22). The
    OPAC reads every `deposit` value as `published`. The repository facets are
    counted only in a search with a `deposit` filter, and no typed field name
    reaches the deposit fields.
21. The `ReindexInstance` effect that a deposit command already commits keeps
    the document current. Creating a draft and every change of state commit
    it too, hidden Instances included, so the staff filter stays current. The
    schema change rebuilds the index from the outbox, as before.

### Advanced search

22. In the Repository scope, the filter icon opens the advanced search panel
    ([advanced search](../catalog/advanced-search.md)) with the Repository's
    menus after the catalog's: deposit state (staff only), digital collection,
    and file format (PDF, image, audio, video, text, spreadsheet, other). The
    OPAC refuses the deposit state even when it is typed into the URL.
    - **Staff.** The deposit state is one choice among "Any state", "Draft",
      "Published" and "Withdrawn", as radio buttons without family counts,
      since the index never counts it; the current state is chosen, and the
      menu's badge counts a state other than "Any state". It is never a chip,
      and "Clear" keeps it, as the strip's segmented buttons do (item 15). A
      digital collection is named from the repository, in its menu and in its
      chip; one no longer registered shows its ID. In the Catalog scope the
      Repository's menus are left out, because their facets are counted only
      with a `deposit` filter (item 20).
    - **OPAC.** The bar's filter icon is shown in both scopes and leads to
      the scope chosen: `/search?escopo=repositorios&advanced=1` in the
      Repository scope. Its panel searches published deposits with the rows,
      the year range, the sort, the catalog's menus and the digital collection
      and file format menus, and its live count is `GET /search/contagem`
      with `escopo=repositorios`. The scope travels with the panel as a
      hidden field and stays in the chips' and pages' links. Several digital
      collections keep a deposit in any of them, also when SQLite confirms
      each hit (item 6). The panel never offers the state, and a `deposit`
      filter typed into the address is dropped: the scope already keeps
      published deposits only (item 20). When the institution has no
      repository, the scope is the Catalog's.

### BIBFRAME and interchange

23. **No stored statements.** The deposit is not copied into the Instance's
    statements. Exports derive it at the boundary from the repository tables,
    the same way they derive items and branches. Only published deposits of
    visible Instances are exported, and only their current public files.
24. **RDF.** Each exported deposit is a `bf:Item` with the IRI
    `<base>/deposits/{deposit}`, `bf:itemOf` its Instance, and
    `bf:electronicLocator` the stable page. Each primary file adds a
    `bf:electronicLocator` to its download address and a
    `bf:digitalCharacteristic` with `bf:FileType` (the media type) and
    `bf:FileSize` (bytes). Public access is a `bf:usageAndAccessPolicy` with
    `bf:AccessPolicy` "open access". A supplement is a
    `bf:supplementaryContent` of the Instance, a `bf:SupplementaryContent`
    with the IRI `<base>/deposits/{deposit}/files/{file}`, the file label
    and its `bf:electronicLocator`. The Instance lists the deposit's Item in
    `bf:hasItem`. The addresses of the stable page and the downloads appear
    only when the export knows the server's address, as for covers; the
    IRIs are always there. A file is exported only while its object passed
    its last integrity check. Reading the RDF back keeps neither the
    deposit's Item (its IRI is not an Item of the catalogue) nor the
    supplements whose IRI is under `<base>/deposits/`, so a round trip never
    turns them into Items or statements.
25. **Digital collections.** Each digital collection keeps its own registry
    (Paulo, 2026-12-06) and is exported as a `bf:Collection` with the IRI
    `<base>/digital-collections/{id}`, its name in `rdfs:label`, and
    `bf:hasPart` the deposit's `bf:Item`. Digital collections remain separate
    from item collections.
26. **MARC.** Export writes one `856 40` for the deposit: `$u` the stable
    page, `$q` the primary file's media type and `$s` its size in bytes. It
    writes no `$y`, so the record does not depend on the interface language.
    A deposit whose primary file is missing or failed its integrity check
    gets `$u` alone. UNIMARC gets the same field with indicators `4#`
    (UNIMARC defines only the access method). The address comes from
    `server.public_address` (Paulo, 2026-12-06): the OAI-PMH, SRU and
    Z39.50 servers use only that setting, since a harvester keeps what it
    read and a record must not change with the host a request used; the
    staff's record and selection downloads fall back to the requested host,
    as the BIBFRAME IRIs do; `elzevir export` takes `--public-address`.
    Without an address the export writes no `856` for the deposit. Any `856`
    already in the record whose `$u` ends with the deposit's page path is
    replaced, so the field is never written twice. Import of an `856` whose
    `$u` is the stable page of a deposit in this catalog (a web address
    whose path ends with `/repository/` and the 32 lowercase hexadecimal
    digits of an existing deposit, whatever the host, since the server may
    have moved) does not become a `bf:electronicLocator`, so a round trip
    never duplicates it. A copy of the record on another Instance names no
    deposit page.
27. **OAI-PMH and citations.** The Dublin Core of OAI-PMH gains the stable page
    in `dc:identifier` and the primary file's media type in `dc:format`, as
    the citation export already does for `dc:identifier`
    ([citation and interchange](../catalog/citation-and-interchange.md), item 5).
    Both come from the `856` of item 26, which the Dublin Core of OAI-PMH and
    SRU already reads (`856 $u` and `856 $q`), so they appear when
    `server.public_address` is set.

### Koha migration

28. The switch reads Koha's uploaded files (`Koha::UploadedFiles`) with
    `public = 1` whose hash a record's `856 $u` names through
    `opac-retrieve-file.pl?id=`. Each one becomes a public primary file of a
    published deposit of that record's Instance, with the same bytes (SHA-256
    checked), its file name and media type, and the `856` is not kept as an
    electronic locator. A second file for the same record becomes a
    supplement. A missing file, a private upload, or a record without an
    Instance is listed in the switch report with its reason.
    - **Where the bytes are.** Koha keeps the files outside the database, at
      `upload_path/{dir}/{hashvalue}_{filename}` (`Koha::UploadedFile::full_path`;
      `upload_path` comes from `koha-conf.xml`). `koha-dump --uploaded_files`
      puts that directory in its archive. `switch-from-koha` takes it as
      `--koha-uploads DIR`. A temporary upload (`permanent = 0`) is under
      Koha's temporary directory instead, which Koha still serves while the
      file exists (it purges them only when `UploadPurgeTemporaryFilesDays`
      is set, and it is empty by default); `koha-dump --uploaded_temp_files`
      archives it, and the switch takes it as `--koha-temporary-uploads DIR`.
      Without the option for a file's kind, that file is not read and the
      report counts it.
    - **What is read.** `uploaded_files`: `hashvalue`, `filename`, `dir`,
      `filesize`, `public` and `permanent`. Only the rows that an Instance's
      `bf:electronicLocator` (or the locator of a `bf:SupplementaryContent`)
      names come: an address whose query has `id={hashvalue}` and whose
      path ends with `opac-retrieve-file.pl`, whatever the host. Several
      rows with the same hash (Koha refuses this only within one category)
      take the first by `id`, as `opac-retrieve-file.pl` does with `->next`.
    - **Left out, by reason:** not public (`opac-retrieve-file.pl` refuses
      it), no such hash, no file at the path, a file whose size differs
      from `filesize`, a file larger than the repository's upload limit, a
      path that leaves the directory (a `dir` or `filename` with `..` or
      `/`), its folder not given, or refused by the repository. The locator
      stays on the Instance for each one left out, so nothing the reader
      had disappears silently. A deposit whose first file cannot be stored,
      or whose record is hidden from the OPAC, stays a draft for the staff,
      with every locator kept.
    - **Media type.** Koha keeps none: it serves a name ending in `.pdf` as
      `application/pdf` and anything else as `application/octet-stream`
      (`Koha::UploadedFile::httpheaders`). The switch recognizes PDF, PNG,
      JPEG, GIF and WebP by their first bytes and keeps
      `application/octet-stream` for the rest.
    - **Writing.** Each Instance gets one deposit, recorded as created,
      published and its files added by the command line (operator 0) at
      the time of the switch. Files keep the record order of the `856`s:
      the first is the primary, the others supplements, all public, each
      labelled with its Koha file name. The deposit is published only
      after its primary file is stored and verified. Then the migrated
      locators are removed from the Instance; its MARC export writes the
      deposit's `856` instead (item 26).
    - **Oracle.** The oracle copy has no case: 646 uploads, all temporary
      and none public, and no record links to `opac-retrieve-file.pl`
      (checked 2026-12-06). The proof is `opac-retrieve-file.pl` recorded on
      the oracle with five fictional uploads, removed afterwards
      (`crates/elzevir-app/tests/data/koha-uploads-oracle.tsv`): Koha served
      the public permanent and the public temporary files and refused the
      private one and the missing one, and the switch brings exactly the
      ones Koha served. Koha sent the PNG as `application/octet-stream`;
      Elzevir keeps `image/png`.

### Edge cases

29. A hidden Instance, a draft, a withdrawn deposit, a restricted file or an
    older version never reaches a visitor through search, facets, the record
    page, viewing, RDF, MARC or OAI-PMH.
30. Between the SQLite commit and the index update, a result may still show or
    lack a deposit. The record page and the deposit page always read SQLite.
31. Withdrawing a deposit removes the badge and the record block at once, and
    the search result after the next index update.

### Out of this stage

- Full-text search inside files, thumbnails and an embedded viewer beyond the
  browser's own.
- Licences per file. Embargoes, the licence of a deposit and the works that
  patrons send are in [academic output](academic-output.md).
- Statistics of views and downloads.

## Audio and video on the record (W7-16)

A recording of the library, such as an interview of an oral history collection,
plays on the page of its record, for anyone who can see the record.

1. **The player.** A file that a browser plays has "Listen" or "Watch" in place
   of "View". It opens the panel of stage 5, item 13, with the browser's own
   player, and starts. Nothing of the recording is requested before the click:
   its address waits in a `<template>`, which a browser does not load. Closing
   the panel stops the recording and lets go of it. Without scripts the link
   opens the recording in a new tab. The "Digital files" card of the cataloging
   canvas (stage 5, item 16) plays it in the same way.
2. **The formats** are a closed list, sent under one media type each:
   `audio/mpeg`, `audio/mp4`, `audio/ogg`, `audio/webm`, `audio/wav`,
   `audio/flac`, `audio/aac`, `video/mp4`, `video/webm`, and `video/ogg`, with
   the other names in use for them (`audio/x-m4a`, `audio/x-wav`, and so on). A
   version sent as `application/octet-stream`, as some systems do, is known by
   the extension of its name. Any other format is downloaded, as before. Which
   of the formats play depends on the browser, which says when it cannot.
   Koha has the list as a preference (`HTML5MediaExtensions`, `webm`, `ogg`,
   `ogv`, `oga`, and `vtt` at first).
3. **Pieces.** A player asks for ranges. A range with an open end gets at most
   1 MiB, and the answer says which bytes it carries (RFC 9110, 15.3.7), so the
   player asks for the next piece and a paused player holds nothing. A range
   with both ends gets all of it, with sixteen transfers of this kind at a time
   per institution, apart from the two of the downloads; with none free it gets
   a piece. A request without a range is a download (stage 5, items 12 and 14).
4. **The check of the bytes.** Each request passes the authorization of the
   record and the deposit. The SHA-256 of the whole object is checked on the
   first request since the program started, and again when the stored file has
   another size or was written again. Checking it on every piece would read a
   recording of an hour some hundreds of times. A download is still checked
   every time.
5. **Captions and transcripts.** On the deposit screen, a supplement can be said
   to be the captions or the transcript of a recording of the same deposit.
   - Captions are a WebVTT file (`.vtt`), the one format every browser reads.
     Another format is refused, both when it is said to be captions and when a
     new version of the captions is sent, and the refusal says what to do.
     Captions show over the recording, the first file of them on from the
     start. A sound with captions plays in the video player, because browsers
     draw captions there alone.
   - A transcript is a link under the player. It opens in the browser when it is
     a PDF and is downloaded otherwise.
   - A text goes with one recording. A recording is not the text of another, and
     only a supplement can be a text, so the primary file, labels, and
     administrative files cannot.
   - Both stay in the list of files. A text only staff may read is not offered to
     the public, and one whose recording the public cannot read stays as a file
     like any other.
   - The change is audited as `repository.text` and shows in the history of the
     deposits.
6. **Recordings in a site of the library.** An address of the record
   ([search and record](../opac/search-and-record.md), item 22) plays when it is
   of one of the sites the library names in
   `technical.cataloging.player_sites`, starts with `https://`, and ends in the
   extension of a format of item 2. It keeps its link, with "Listen" or "Watch"
   beside it. The library names up to five sites, by the name of the server, and
   none at first. Only the page of such a record lets the browser load
   recordings from outside, from those sites alone, by its
   `Content-Security-Policy`. An address of any other site is a link, because a
   player there would tell a third party who is reading what. Koha plays any
   address with an extension of its list.
7. **Not in it.** Frames of YouTube and the like (`HTML5MediaYouTube`), which
   stay links. Koha also puts a user name and a password from the record into
   the address of the recording (`C4::HTML5Media`, subfields `l`, `h`, and `k` of field 856), which
   Elzevir does not. No format is converted, and no recording is cut or
   compressed by the server.
