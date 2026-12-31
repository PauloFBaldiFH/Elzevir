# Harvesting records from other repositories (`W7-15`)

> Status: v1, parts a to d. Fronts and reasons in the [study of Koha's modules](../../architecture/koha-modules-study.md); the card is in [doc 03](../../architecture/03-reconstruction-strategy.md). The other direction, Elzevir answering harvesters, is [oai-pmh.md](../opac/oai-pmh.md).

A library in a consortium fills its catalog from the repositories and catalogs of the other members, and an open journal portal gives good records for an online collection. Elzevir asks them by [OAI-PMH 2.0](https://www.openarchives.org/OAI/openarchivesprotocol.html), and what arrives goes through the [import](universal-import.md) that every file goes through: the batch, the preview, the [matching](record-matching.md), the confirmation by a person, and the [undoing](undoing-an-import.md).

Delivered in four parts, the last two in one pull request:

| Part | What it brings |
|---|---|
| **a** | The client, the conversion of Dublin Core, and one harvest on the command line that ends in a batch |
| **b** | The list of repositories, its screen, permission and History, the harvest from the screen, and what was deleted at the other side |
| **c** | The daily harvest, the report by e-mail, and Koha's `oai_servers` at the switch |
| **d** | Authorities |

## 1. One harvest (part a)

1. **What is asked.** An address, a set (optional), a format and a first day (optional). Elzevir sends `ListRecords` with them and follows each `resumptionToken` to the end. The address is `http` or `https` with no query and no fragment.
2. **Formats.** `marc21`, `marcxml` and `marc-xml` carry MARCXML, read as MARC21 or UNIMARC as in a file. `oai_dc` is converted (section 2). The name goes to the repository as it was written, because repositories do not agree on it. Any other name is accepted when what arrives is MARCXML.
3. **What becomes of a record:**

   | Header and content | What happens |
   |---|---|
   | A record that can be read | Goes to the batch |
   | `status="deleted"` | Counted and listed by its identifier. Never touches the catalog |
   | Content that is not MARC or Dublin Core, or breaks the limits of a record | Counted and listed by its identifier, with the reason |
   | No identifier | Counted as unreadable, as Koha skips it |
   | The same identifier twice | The last one stays, and the first is counted as repeated. The protocol lets a record change during a harvest |

4. **The number and where it is from.** A MARC record keeps its `001` and `003`, and a `001` without a `003` gets the host of the address as its `003`. The [rule of the control number](record-matching.md) then finds it again. A record without a `001`, and one converted from Dublin Core, takes the identifier of the repository as its `001`, and the host of the address as its `003`. The second harvest of the same repository therefore finds what the first brought, also without ISBN or ISSN. UNIMARC has no field for whose a number is, so a UNIMARC record is found again only by ISBN or ISSN, when the operator chooses that rule. Koha keeps the same tie in tables of its own (`import_oai_biblios`).
5. **The batch.** The records go to one MARCXML batch of the operator, and the command prints its identifier. It starts with the rule of the control number: a record that came before is replaced, a new one enters, and the copies of the other library stay out, because they are not here. Koha does the same with each record (`ModBiblio` and `AddBiblio`), but without asking. The operator sees each replacement in the preview and may choose another rule. From there on it is a batch like any other. A harvest that brings no record makes no batch, and says so.
6. **An empty answer is an answer.** `noRecordsMatch` means nothing is new since that day. Any other error of the protocol (`badArgument`, `cannotDisseminateFormat`, `noSetHierarchy`, `badResumptionToken`) stops the harvest with the words of the repository.
7. **Courtesy and limits.** One request at a time, with a second between them. `Retry-After` is obeyed up to 120 seconds, three times for each page. A page has 8 MiB and 60 seconds at most, a harvest 100,000 records, 10,000 pages and 256 MiB of MARCXML. A token that was used before ends the harvest as an error, so that a repository in a loop is not asked for ever. Past a limit the harvest stops, keeps nothing, and says which limit and the remedy: a set or a later first day.
8. **Interrupted.** When a page does not come, nothing enters: a batch cut in half would look like a whole one. The harvest starts again from the beginning.
9. **Addresses.** The rules of every address Elzevir asks hold ([copy cataloging](copy-cataloging.md), section 4): the certificate must be valid, at most three redirects are followed, and an address inside a private network is refused, also when a name or a redirect leads to it. The command has `--own-network` for the repository of the library itself.
10. **Who may.** Who may import records. The operator is the owner of the batch.

## 2. Dublin Core

11. `oai_dc` has fifteen elements of plain text. Koha needs an XSLT for it, written by the library or taken from the ones it installs. Here the conversion is built in, by the [crosswalk of the Library of Congress](https://www.loc.gov/marc/dccross.html) from unqualified Dublin Core to MARC21, so nobody has to write one:

   | Element | MARC21 | Remark |
   |---|---|---|
   | `title` | `245 $a`; the others `246 $a` | Without a title the record is unreadable, because a Work needs one |
   | `creator` | `100` or `110` for the first, `700` or `710` for the others, with `$e author` | Dublin Core does not say whether it is a person or an organization. The Library of Congress uses `720`, which the catalog has no place for. A name with a comma is taken as a person, as repositories write it, and any other as an organization; the preview shows it |
   | `contributor` | `700` or `710` with `$e contributor` | By the same rule |
   | `subject` | `653 $a` | No list is named |
   | `description` | `520 $a` | |
   | `publisher` | `264 _1 $b` | |
   | `date` | `264 _1 $c` | The first, as written |
   | `type` | `655 _7 $a` with `$2 local` | |
   | `format` | `500 $a`, with the name before | |
   | `identifier` | `856 40 $u` when it is an `http` address; `020 $a`, `022 $a` or `024 7_ $a` when it is an ISBN, an ISSN or a DOI; else `024 8_ $a` | |
   | `source`, `relation`, `coverage`, `rights` | `500 $a`, with the name before | The fields of the crosswalk (`786`, `787`, `540`) would not show in the catalog |
   | `language` | `041 $a` when it is a code of three letters or a known code of two; else `546 $a` | |

12. Nothing is left out: an element of another name, and a second `publisher` or `date`, goes to a `500` with its name. Blank elements are ignored.

## 3. The list of repositories (part b)

13. A repository has a name, an address, a set, a format, whether it may be inside the library's own network (item 9), and one state: in use or paused. Koha: `oai_servers`, all its columns but `add_xslt`; what it holds, records or authorities, is in section 5. A name is of one repository only, and a library keeps up to 200.
14. **The harvest from the screen.** The page of a repository asks for a harvest, which goes on in the server while the person works on something else, one at a time. It shows how far it is, and has a button to stop it. A harvest that stopped, by a person or by itself, keeps nothing (item 8). One that a stop of the server interrupted starts again when the server is back. The page shows the last twenty: when, by whom, from which day, how many records came, how many were the same, deleted or refused, which ones were refused and why, and the batch. The batch is of the person who asked, as every import batch is, and nobody else opens it from here.
15. **From which day.** The first harvest asks for everything. The next ones propose the day the last one that ended well was asked for, minus one day, because the clocks of the two sides differ. The operator changes it, or clears it to ask for everything again (Koha: `--days` and `--force`). When the address, the format or the set changes, the proposal is everything again, since what the new question brings never came.
16. **What did not change.** A record equal to the one the catalog keeps from the last import, by its number and agency, does not go to the batch again, and is counted. Deviation, on purpose: Koha compares the `datestamp` (`skipped`), and here the content is compared. A repository that dates everything anew brings no false news, and a record of a batch that nobody confirmed comes again. A person may ask for the equal ones too (Koha: `--force`), for example to undo what was edited here. A record without an agency, as in UNIMARC, is always sent.
17. **Deleted at the other side.** Each record a repository says it deleted, that came from it in a harvest of this list, and that is still in the catalog, is a line with the title here, its copies and a link. A person opens it and deletes it here, or keeps it, which takes it off the list. A record that comes back in a later harvest leaves the list too. Deviation, on purpose: in Koha the harvest deletes the record at once ([known deviations](../../known-deviations.md)).
18. **Who may.** Harvesting, stopping and keeping a record need what an import needs. Adding, changing and deleting a repository need the permission of the servers of the catalog, as in Koha (`parameters.manage_oai_servers` beside `manage_search_targets`). The History of the list says who did each of these. How a harvest goes is on its page, and the audit keeps the numbers of each step without the identifiers.
18a. **No switch of a module.** Harvesting is another way into the import, as a file is, and Koha has no preference for it either. Nothing is asked of anybody until a person adds a repository and asks for a harvest.

## 4. By itself (part c)

19. **Every day.** A repository may be harvested every day, by the task `harvests` ([tasks](../operations/tasks.md), item 2), from the day of item 15. The task is off while no repository in use is marked. It never confirms: what comes waits in a batch, of the account that turned the daily harvest on, because every batch is of somebody. That account sees on the Catalog card of the staff home how many of these batches wait, and how many repositories had a last daily harvest that failed, until the batch is confirmed or cancelled, or a harvest ends well.
19a. **The account must still be able to import.** When it is gone, or lost the permission, the harvest of the day fails at once with this reason. Whoever may import turns the daily harvest off and on again, and the next batches are theirs.
19b. **A batch nobody confirmed.** The next harvest asks from the day before the last one, so a record that is still waiting comes again only if it changed in these two days. Confirming both batches is safe: the second finds the record by its number.
20. **The report by e-mail** (Koha: `OAI-PMH:HarvestEmailReport` and the letter `OAI_HARVEST_REPORT`). Each repository may have an address that hears how each daily harvest went, well or not: the numbers of items 3 and 16, or why it failed, and who has the batch. It has no title and no identifier. It goes once, through the mail server of the notices, after the harvest of a day only, because who asks for a harvest on the screen sees it there. When it cannot go, or the library has no mail server, the line of the harvest says so. Koha has one address for all the repositories.
21. **The switch from Koha** brings each row of `oai_servers`, paused, with its address, set, format and name, and with the address of `OAI-PMH:HarvestEmailReport`. An address written without `http://` gets it, for Koha's page asks for "host + port + path". A name that another repository has gets a number. The report names the ones that had an XSLT, the ones that cannot be asked as they were, with the reason, and the ones of authorities, whose first harvest needs a look at the likely duplicates (item 18g).
21a. **None comes marked for every day.** In Koha this is a line in the `crontab` of the server, which the dump does not have.
21b. **The first harvest after the switch.** The ties of `import_oai_biblios` do not come. A record that Koha harvested and that has its own `001` and `003` is found again by its number (item 4). One without them, as those converted by an XSLT, is not, and the report says to choose the rule of the ISBN or ISSN in the first batch.

## 5. Authorities (part d)

18b. **What a repository holds.** Each repository says whether it holds records of documents or authorities (Koha: `recordtype`), and the command has `--authorities`. Items 1 to 10 hold for both. Simple Dublin Core says nothing of authorities, so that format is refused with them. When this choice changes, the next harvest proposes everything again (item 15).
18c. **What is new** goes to a batch of the [import of authorities](universal-import.md), with the permission that import needs, and a person reviews it and confirms it. The page of the batch has a button for each file, which reviews it as MARCXML without a mapping to write. The button is there for a file of MARCXML uploaded by hand too. The origin of the authorities is the host of the address.
18d. **What cannot enter** is told on the page with its identifier and the reason. The import of authorities takes a file whole or not at all, so one bad record would keep out all the others, and the harvest tells them apart first:

   | Record | Reason told |
   |---|---|
   | Not a MARC21 authority, or without a usable heading. A UNIMARC authority is here too: its import asks a person to approve whose the numbers are, which nothing in the record says | Not a MARC21 authority that can enter |
   | With the number of another record of the same harvest | Has the number of another |
   | With a "see also" (`5XX $0`) to an authority that neither came nor is here, or that is of another kind, and the ones that lead to it | Leads to an authority that is not here |

18e. **What changed or was deleted at the other side.** An authority that says the same is counted and stays out. The comparison is with what came, so an edit made here is not taken for a change there. One that changed is a line with its heading here, its heading there and how many Works have it. A person corrects the authority here, or does not, and marks the line as seen. It returns only when the repository changes it again. One that was deleted is a line too. Deviation, on purpose: Koha writes over the authority (`ModAuthority`), also when it was edited here, and deletes it (`DelAuthority`), without asking ([known deviations](../../known-deviations.md)). An authority changes the heading of every Work that has it, and the import of authorities never changes one.
18f. **Large harvests.** One file takes 8,192 authorities and 8 MiB. A larger harvest makes more files, up to 64, in the same batch, and authorities that lead to each other are in the same file, because each file enters by itself. When a single group of them is larger than a file, the harvest says to ask for one set.
18g. **Beside the ones already here.** An authority is found again by its origin, its agency and its number. One that the library typed, or that came from Koha, with the same heading is another authority, and the [list of likely duplicates](authorities.md) shows the pair for a person to merge. Koha has the same limit: it ties only what the harvest itself brought (`import_oai_authorities`).
18h. **By itself.** The daily harvest, the message and the staff home (items 19 to 20) hold for authorities. The batch stops waiting once each of its files was confirmed.

## 6. In Koha

`Koha/OAI/Client/Harvester.pm` (`init`, `processRecord`, for `biblio` and `authority`), `misc/cronjobs/harvest_oai.pl`, `admin/oai_servers.pl`, and `t/db_dependent/Koha/OAIHarvester.t`. What each option became:

| Koha | Here |
|---|---|
| Endpoint, set, format, record type | Kept |
| `--days`, `--force` | Kept (items 15 and 16), with the content compared in place of the `datestamp` |
| Add, update, skip by `datestamp`, count of each | Kept, with the change made by the confirmation and not by the harvest |
| Deletes the record at a remote word, even one edited here | A line for a person to decide (item 17) |
| Overwrites a record edited here | The match is reviewed, and the operator chooses to keep or replace |
| Writes over a changed authority, and deletes one | A line for a person to decide (item 18e) |
| `add_xslt` | Left out. It exists because Koha reads nothing but MARC, and Dublin Core is converted here. A file of instructions run over records from outside is also something the library would have to keep safe. A repository with a format of its own can export a file for the import |
| Report by e-mail | Kept (item 20) |

## 7. Evidence

Part a is proven against recorded answers written for the tests, with fictional records, and against Elzevir's own `/oai`. No public repository was asked: that needs the network and a repository that agrees. Exit class N2.

Part c is proven in the database (`crates/elzevir-store/tests/harvest_sources.rs`), with a day that ends in a batch and in a message (`crates/elzevir/src/harvest_run.rs`), on the screen (`crates/elzevir/tests/harvest_sources_page.rs`), and with a switch from a dump (`crates/elzevir/tests/koha_switch_page.rs`). Exit class N2, awaiting N4.

Part d is proven in what is told apart (`crates/elzevir-app/src/import/harvest/authorities_tests.rs`), in the database and through the import of authorities (`crates/elzevir-store/tests/harvest_authorities.rs`), and on the screen from the daily harvest to the confirmation (`crates/elzevir/tests/harvest_sources_page.rs`). Exit class N2, awaiting N4.

Part b is proven through the running server with a repository that stands in for another library (`crates/elzevir/tests/harvest_sources_page.rs`), in the database (`crates/elzevir-store/tests/harvest_sources.rs`), and with a harvest stopped by a person and by the server (`crates/elzevir/src/harvest_run.rs`). Exit class N2, awaiting N4.
