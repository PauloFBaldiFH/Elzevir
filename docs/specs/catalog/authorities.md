# Authorities (v0)

> Status: v0, task 2.9: rename an agent (2.9a), link an authority by role (2.9b), rename a subject (2.9c), and place of publication and external identifiers (2.9d). Based on the [interaction spec](../../UI_BIBFRAME_INTERACTION_SPEC.md), §16.3, and [editing](editing.md). Task criterion: **renaming an agent increments the `row_version` of linked Instances and appears in the OPAC and exported MARC**.

## 1. Behavior

1. One agent (`bf:Person`, `bf:Family`, `bf:Organization`, or `bf:Meeting`) is shared by all records that name it as a contributor. Editing it changes all of them at once.
2. For catalogers, the authority card of the focused family opens the agent block (`GET /equipe/acervo/autoridade/{id}/campos`; no session: sign-in page; missing `cataloguing` permission: 403; unknown agent: 404). The block has the authorized name and shows before saving how many Works and how many records (Instances of those Works) the change affects.
3. Saving sends `catalog.update_agent` (`POST /equipe/acervo/autoridade/{id}`, with the session and CSRF token, as with other edits) with the version read. The command:
   - rejects an old version (409, as with other edits);
   - rejects a name that is empty or over 2,000 characters;
   - rejects another agent's name of the same type because combining them is a merge (§7 of the interaction spec), rather than a rename;
   - in the same transaction, increments the version of the agent, every Work naming it, and every Instance of those Works, and records a reindexing effect for each Instance. This rejects a save from a Work form opened before the rename rather than writing the old name back, the OPAC cache keyed by version shows the new name, and search finds it after indexing.
4. MARC export writes the new name in `100`/`110`/`111`/`700`/`710`/`711` of the linked records because the contribution differs from the source record. The rest of the record is exported as received.
5. The command is written to `audit_log` with the operator and time, like other commands. The history of a Work or Instance omits the rename because it did not edit the Work.

### Link an authority (2.9b)

6. For catalogers, the Authorities column header has a "+ Authority" button. It opens a panel below the family (non-modal), for the focused Work or, if none has focus, the first Work of the family. The panel title identifies the Work (`GET /equipe/acervo/obra/{id}/autoridade/nova`; no session: sign-in page; missing `cataloguing`: 403).
7. The panel has one row: **class** (person, family, organization, event, topic, place, title, genre/form, period), **name**, **role** in the Work (contributor or subject), **contributor role** (relator code such as `ill`), and **thesaurus** for the subject (such as `lcsh`). While a name is typed, the panel suggests saved agents for the contributor role and subjects for the subject role. Choosing a suggestion fills in the class (and thesaurus). A name without an identical suggestion is a new authority and is marked as such.
8. Linking sends `catalog.link_authority` (`POST /equipe/acervo/obra/{id}/autoridades`, with session and CSRF token). The role rule lives in the command rather than JavaScript. The command type accepts only agents as contributors (`bf:contribution`) and any class as subjects (`bf:subject`). It rejects the request (422 on the field) when the name is empty or longer than 2,000 characters, when a non-agent class is sent as a contributor, or when the Work already has that authority in that role (same name and class, same relator for contributors, same thesaurus for subjects). Unknown Work returns 404.
9. The authority is found by class and name (and thesaurus, for subjects) or created, and goes **after** the Work's other contributions or subjects. A contributor linked this way is never the main entry. The main entry is chosen in the Work form because it changes the call number and MARC `1XX`.
10. In the same transaction, the Work's version (a form opened before the change cannot write the old list back) and every Instance's version increase, with a reindexing effect. The OPAC page and exported MARC (`700`/`710`/`711`, `600`/`610`/`611`/`630`/`648`/`650`/`651`/`655`) show the link. The Work's history lists the change as "Contributions" or "Subjects." After linking, the screen reloads.

### Subjects in the column (2.9c)

11. The Authorities column also shows the subjects displayed by the family's Works (the first three per Work, as on the Work card), once each, with the class icon (topic, place, period, genre/form; an agent as a subject uses the agent icon) and a "Subject" badge. Each connects to the Work by a line labeled "about." The main contributor's line remains "written by." The family row summary still lists agents only.
12. For catalogers, a subject card opens the subject block (`GET /equipe/acervo/assunto/{id}/campos`), with the heading and scope (how many Works and records the change affects), as for an agent.
13. Saving sends `catalog.update_subject` (`POST /equipe/acervo/assunto/{id}`), which follows item 3 with two differences: a heading is taken if another subject has it in the same class, thesaurus, and subdivisions (combining them is a merge), and a subject with typed subdivisions (`madsrdf:ComplexSubject`) accepts only a heading with the same number of parts after ` -- `, because the type of each subdivision is positional. Subdivisions are changed in the Work form. The subject version comes from migration 40.
14. Exported MARC writes the new heading to `6XX` in linked records. The OPAC and search show it after indexing.

### Place of publication and external identifiers (2.9d)

15. The "+ Authority" panel has a third role, **place of publication** (`bf:place` of `bf:provisionActivity`), which only accepts the place class and applies to **one Instance** of the Work: the first, or the one selected from a panel list when the Work has more than one, using title, publication, and ISBN from the card (`?instancia=` in the panel and on submission). No Instance or a different class is rejected on the field. An Instance from another Work gets 404. The same place already on the Instance gets "already linked." The Instance's place is saved, its version increases, and only that record is reindexed. Its history lists "Place." Exported MARC writes the place to `260`/`264 $a`. The OPAC page still omits the place (showing publisher and date only), as before.
16. Under the scope, an agent or subject block shows **identifiers in other databases** (`bf:identifiedBy`, MARC `$0` and `$1`) carried by the Works that name it, each once and up to 50, as chips. A web address opens in a new tab with the database name (LC, VIAF, Wikidata, ISNI, ORCID, GND, WorldCat) or domain. A control number appears as is. Identifiers remain attached to each Work's contributions and subjects, as in MARC. They are edited in the Work form.

## 2. Origin in Koha

- `C4::AuthoritiesMarc::merge` propagates an authority change to bibliographic records linked by `$9`, in batches (`AuthorityMergeLimit`, above which it uses the `merge_authorities.pl` cron job). Here the agent is the row that records reference. Renaming changes one row, and only version updates and reindexing propagate.

## 3. Parity

`livre`: interface and model. LCGFT labels (2.9e) are in the complete BIBFRAME spec, item 12. A dedicated place registry (the Instance's place is currently text) is deferred until after Phase 2.

Tests: `crates/elzevir-app/src/authorities.rs` (rename and role validation), `crates/elzevir/tests/opac.rs` (renaming an agent and a subject and linking in the real store: versions, position, rejections, OPAC page, search, and exported MARC), and `crates/elzevir-web/tests/staff_catalog.rs` (routes, permissions, scope, form, and rejections).
