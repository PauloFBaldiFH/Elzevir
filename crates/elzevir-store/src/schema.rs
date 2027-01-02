// SPDX-License-Identifier: GPL-3.0-or-later
//! Migrations. Connections are opened in `schema_opening.rs`. Migrations are plain SQL, applied in order by the
//! writer connection at open time and tracked in `PRAGMA user_version`. A migration is
//! never edited after it ships; changes are new migrations. Every table with rows that
//! users edit carries a `row_version` column
//! (docs/architecture/05-implementation-decisions.md, §3).

use elzevir_app::marc_mapping::{
    source_admin, source_books, source_cancelled, source_classification, source_content,
    source_fixed, source_forms, source_hosts, source_numbering, source_parts,
    source_periods_and_numbers, source_provision, source_relations, source_responsibility,
    source_titles, source_typed_notes,
};
use rusqlite::Connection;

pub(crate) use self::backfills::describe;
use self::backfills::{
    FromSource, backfill_agent_identifiers, backfill_audience, backfill_descriptions,
    backfill_from_source, backfill_leader_conventions, backfill_match_keys, backfill_name_parts,
    backfill_notes, backfill_opac_hidden, backfill_physical, backfill_publication,
    backfill_sort_keys, backfill_subdivisions, backfill_subject_agents, check_extra_is_empty,
    check_foreign_keys,
};
#[cfg(any(test, feature = "ready-database"))]
pub(crate) use self::opening::open_and_migrate;
#[cfg(test)]
pub(crate) use self::opening::open_as_of;
pub(crate) use self::opening::{TEMPORARY, open_reader, open_writer};
use crate::StoreError;

/// Ordered migrations; migration `n` (1-based) moves `user_version` from `n - 1` to `n`.
const MIGRATIONS: &[&str] = &[
    // 1: infrastructure tables.
    "CREATE TABLE audit_log (
         seq        INTEGER PRIMARY KEY,
         kind       TEXT NOT NULL,
         command    TEXT NOT NULL CHECK (json_valid(command))
     ) STRICT;
     CREATE TABLE effect_outbox (
         id         INTEGER PRIMARY KEY,
         audit_seq  INTEGER NOT NULL REFERENCES audit_log (seq),
         kind       TEXT NOT NULL,
         payload    TEXT NOT NULL CHECK (json_valid(payload)),
         done       INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1))
     ) STRICT;
     CREATE INDEX effect_outbox_pending ON effect_outbox (id) WHERE done = 0;",
    // 2: staff accounts and their permissions.
    "CREATE TABLE staff_accounts (
         id            INTEGER PRIMARY KEY,
         login         TEXT NOT NULL UNIQUE,
         password_hash TEXT NOT NULL,
         row_version   INTEGER NOT NULL DEFAULT 1
     ) STRICT;
     CREATE TABLE staff_permissions (
         staff_id   INTEGER NOT NULL REFERENCES staff_accounts (id) ON DELETE CASCADE,
         permission TEXT NOT NULL,
         PRIMARY KEY (staff_id, permission)
     ) STRICT, WITHOUT ROWID;",
    // 3: the bibliographic model (docs/specs/catalog/bibliographic-model.md). Columns
    // `kind`, `vocabulary` and `format` hold the stable numbers of `elzevir_domain::catalog`.
    "CREATE TABLE branches (
         id          INTEGER PRIMARY KEY,
         code        TEXT NOT NULL UNIQUE,
         name        TEXT NOT NULL,
         row_version INTEGER NOT NULL DEFAULT 1
     ) STRICT;
     CREATE TABLE item_types (
         id          INTEGER PRIMARY KEY,
         code        TEXT NOT NULL UNIQUE,
         description TEXT NOT NULL,
         row_version INTEGER NOT NULL DEFAULT 1
     ) STRICT;
     CREATE TABLE terms (
         id          INTEGER PRIMARY KEY,
         vocabulary  INTEGER NOT NULL CHECK (vocabulary BETWEEN 1 AND 255),
         code        TEXT NOT NULL,
         label       TEXT NOT NULL,
         UNIQUE (vocabulary, code)
     ) STRICT;
     CREATE TABLE agents (
         id          INTEGER PRIMARY KEY,
         kind        INTEGER NOT NULL CHECK (kind BETWEEN 1 AND 255),
         heading     TEXT NOT NULL,
         UNIQUE (kind, heading)
     ) STRICT;
     CREATE TABLE subjects (
         id          INTEGER PRIMARY KEY,
         kind        INTEGER NOT NULL CHECK (kind BETWEEN 1 AND 255),
         heading     TEXT NOT NULL,
         thesaurus   INTEGER REFERENCES terms (id)
     ) STRICT;
     -- Two headings without a thesaurus are the same subject; a plain UNIQUE would let
     -- them both in, because NULLs never collide.
     CREATE UNIQUE INDEX subjects_identity ON subjects (kind, heading, coalesce(thesaurus, 0));
     CREATE TABLE works (
         id             INTEGER PRIMARY KEY,
         title          TEXT NOT NULL,
         classification TEXT,
         classification_scheme INTEGER REFERENCES terms (id),
         summary        TEXT,
         extra          TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(extra)),
         row_version    INTEGER NOT NULL DEFAULT 1
     ) STRICT;
     CREATE TABLE work_languages (
         work_id   INTEGER NOT NULL REFERENCES works (id) ON DELETE CASCADE,
         position  INTEGER NOT NULL,
         language  INTEGER NOT NULL REFERENCES terms (id),
         PRIMARY KEY (work_id, position)
     ) STRICT, WITHOUT ROWID;
     CREATE TABLE contributions (
         work_id   INTEGER NOT NULL REFERENCES works (id) ON DELETE CASCADE,
         position  INTEGER NOT NULL,
         agent_id  INTEGER NOT NULL REFERENCES agents (id),
         role      INTEGER REFERENCES terms (id),
         is_primary INTEGER NOT NULL DEFAULT 0 CHECK (is_primary IN (0, 1)),
         PRIMARY KEY (work_id, position)
     ) STRICT, WITHOUT ROWID;
     CREATE INDEX contributions_by_agent ON contributions (agent_id);
     CREATE TABLE work_subjects (
         work_id    INTEGER NOT NULL REFERENCES works (id) ON DELETE CASCADE,
         position   INTEGER NOT NULL,
         subject_id INTEGER NOT NULL REFERENCES subjects (id),
         PRIMARY KEY (work_id, position)
     ) STRICT, WITHOUT ROWID;
     CREATE INDEX work_subjects_by_subject ON work_subjects (subject_id);
     CREATE TABLE instances (
         id                 INTEGER PRIMARY KEY,
         work_id            INTEGER NOT NULL REFERENCES works (id),
         title              TEXT NOT NULL,
         edition            TEXT,
         place              TEXT,
         publisher          TEXT,
         date               TEXT,
         extent             TEXT,
         series             TEXT,
         extra              TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(extra)),
         row_version        INTEGER NOT NULL DEFAULT 1
     ) STRICT;
     CREATE INDEX instances_by_work ON instances (work_id);
     CREATE TABLE instance_identifiers (
         instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
         position    INTEGER NOT NULL,
         kind        INTEGER NOT NULL CHECK (kind BETWEEN 1 AND 255),
         value       TEXT NOT NULL,
         qualifier   TEXT,
         PRIMARY KEY (instance_id, position)
     ) STRICT, WITHOUT ROWID;
     CREATE INDEX instance_identifiers_by_value ON instance_identifiers (kind, value);
     CREATE TABLE source_records (
         instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
         format      INTEGER NOT NULL CHECK (format BETWEEN 1 AND 255),
         record      BLOB NOT NULL
     ) STRICT;
     CREATE TABLE items (
         id                INTEGER PRIMARY KEY,
         instance_id       INTEGER NOT NULL REFERENCES instances (id),
         barcode           TEXT UNIQUE,
         home_branch       INTEGER NOT NULL REFERENCES branches (id),
         holding_branch    INTEGER NOT NULL REFERENCES branches (id),
         item_type         INTEGER NOT NULL REFERENCES item_types (id),
         call_number       TEXT,
         location          INTEGER REFERENCES terms (id),
         collection        INTEGER REFERENCES terms (id),
         copy_number       TEXT,
         not_for_loan      INTEGER NOT NULL DEFAULT 0,
         damaged           INTEGER NOT NULL DEFAULT 0,
         lost              INTEGER NOT NULL DEFAULT 0,
         withdrawn         INTEGER NOT NULL DEFAULT 0,
         restricted        INTEGER NOT NULL DEFAULT 0,
         price_cents       INTEGER,
         replacement_price_cents INTEGER,
         acquired_on       TEXT,
         extra             TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(extra)),
         row_version       INTEGER NOT NULL DEFAULT 1
     ) STRICT;
     CREATE INDEX items_by_instance ON items (instance_id);",
    // 4: Hubs, relations between Works, material types and inventory numbers (ADR 0002).
    "CREATE TABLE hubs (
         id          INTEGER PRIMARY KEY,
         title       TEXT NOT NULL,
         extra       TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(extra)),
         row_version INTEGER NOT NULL DEFAULT 1
     ) STRICT;
     ALTER TABLE works ADD COLUMN hub_id INTEGER REFERENCES hubs (id);
     CREATE INDEX works_by_hub ON works (hub_id) WHERE hub_id IS NOT NULL;
     ALTER TABLE works ADD COLUMN material_type INTEGER;
     ALTER TABLE instances ADD COLUMN material_type INTEGER;
     CREATE TABLE work_relations (
         work_id         INTEGER NOT NULL REFERENCES works (id) ON DELETE CASCADE,
         position        INTEGER NOT NULL,
         kind            INTEGER NOT NULL,
         related_work_id INTEGER NOT NULL REFERENCES works (id),
         CHECK (work_id <> related_work_id),
         PRIMARY KEY (work_id, position)
     ) STRICT, WITHOUT ROWID;
     CREATE INDEX work_relations_by_related ON work_relations (related_work_id);
     ALTER TABLE items ADD COLUMN inventory_number TEXT;
     CREATE INDEX items_by_inventory_number ON items (inventory_number)
         WHERE inventory_number IS NOT NULL;",
    // 5: match keys for importing without duplicates (docs/specs/catalog/record-matching.md).
    // The keys of records stored before this migration are filled in by
    // `backfill_match_keys`, because computing them needs Rust (ISBN-13, MARC 999).
    "CREATE TABLE match_keys (
         rule        INTEGER NOT NULL CHECK (rule BETWEEN 1 AND 255),
         key         TEXT NOT NULL,
         instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
         PRIMARY KEY (rule, key, instance_id)
     ) STRICT, WITHOUT ROWID;
     CREATE INDEX match_keys_by_instance ON match_keys (instance_id);",
    // 6: notes of an Instance (MARC21 500, 505, 590), task 2.1.
    "CREATE TABLE instance_notes (
         instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
         position    INTEGER NOT NULL,
         kind        INTEGER NOT NULL CHECK (kind BETWEEN 1 AND 255),
         text        TEXT NOT NULL,
         PRIMARY KEY (instance_id, position)
     ) STRICT, WITHOUT ROWID;",
    // 7: target audience of a Work (MARC21 521), task 2.1.
    "ALTER TABLE works ADD COLUMN audience TEXT;",
    // 8: listing order of families (Hubs and Works outside a Hub), task 2.3.
    "ALTER TABLE works ADD COLUMN sort_key TEXT NOT NULL DEFAULT '';
     ALTER TABLE hubs ADD COLUMN sort_key TEXT NOT NULL DEFAULT '';
     CREATE INDEX works_in_listing ON works (sort_key, id) WHERE hub_id IS NULL;
     CREATE INDEX hubs_in_listing ON hubs (sort_key, id);",
    // 9: the staff account a command comes from (catalogo/edicao.md, item 18); no foreign key.
    "ALTER TABLE audit_log ADD COLUMN actor INTEGER;",
    // 10: name lookups for the cataloguing suggestions (docs/specs/catalog/editing.md, item 37).
    "CREATE INDEX agents_by_heading ON agents (heading COLLATE NOCASE);
     CREATE INDEX subjects_by_heading ON subjects (heading COLLATE NOCASE);",
    // 11: BIBFRAME statements (docs/specs/catalog/complete-bibframe.md, items 10a to 10g).
    // A top-level statement names its subject (1 Hub, 2 Work, 3 Instance, 4 Item); a
    // nested one names the statement whose resource it describes.
    "CREATE TABLE ontology_names (
         id    INTEGER PRIMARY KEY,
         name  TEXT NOT NULL UNIQUE
     ) STRICT;
     CREATE TABLE lc_concepts (
         id      INTEGER PRIMARY KEY,
         scheme  TEXT NOT NULL,
         code    TEXT NOT NULL,
         UNIQUE (scheme, code)
     ) STRICT;
     CREATE TABLE statements (
         id            INTEGER PRIMARY KEY,
         subject_kind  INTEGER CHECK (subject_kind BETWEEN 1 AND 4),
         subject_id    INTEGER,
         parent        INTEGER REFERENCES statements (id) ON DELETE CASCADE,
         position      INTEGER NOT NULL,
         property      INTEGER NOT NULL REFERENCES ontology_names (id),
         literal       TEXT,
         language      TEXT CHECK (language IS NULL OR literal IS NOT NULL),
         concept       INTEGER REFERENCES lc_concepts (id),
         entity_kind   INTEGER CHECK (entity_kind BETWEEN 1 AND 4),
         entity_id     INTEGER CHECK ((entity_id IS NULL) = (entity_kind IS NULL)),
         iri           TEXT,
         class         INTEGER REFERENCES ontology_names (id),
         label         TEXT CHECK (label IS NULL OR class IS NOT NULL),
         CHECK ((parent IS NULL) = (subject_kind IS NOT NULL AND subject_id IS NOT NULL)),
         CHECK ((literal IS NOT NULL) + (concept IS NOT NULL) + (entity_kind IS NOT NULL)
                + (iri IS NOT NULL) + (class IS NOT NULL) = 1)
     ) STRICT;
     CREATE INDEX statements_of_subject ON statements (subject_kind, subject_id, position)
         WHERE parent IS NULL;
     CREATE INDEX statements_of_parent ON statements (parent, position) WHERE parent IS NOT NULL;",
    // 12: the classes of each entity (bibframe-completo.md, item 10h).
    "CREATE TABLE entity_classes (
         subject_kind  INTEGER NOT NULL CHECK (subject_kind BETWEEN 1 AND 4),
         subject_id    INTEGER NOT NULL,
         position      INTEGER NOT NULL,
         class         INTEGER NOT NULL REFERENCES ontology_names (id),
         PRIMARY KEY (subject_kind, subject_id, class)
     ) STRICT, WITHOUT ROWID;",
    // 13: `extra` gives way to the statements (bibframe-completo.md, item 7). Nothing ever
    // wrote it; `check_extra_is_empty` refuses to drop a column that holds data.
    "ALTER TABLE hubs DROP COLUMN extra;
     ALTER TABLE works DROP COLUMN extra;
     ALTER TABLE instances DROP COLUMN extra;
     ALTER TABLE items DROP COLUMN extra;",
    // 14: registries of sublocations and collections per branch, contact data of the
    // branches, and the edge table of Koha codes (bibframe-completo.md, items 23a, 23b).
    "ALTER TABLE branches ADD COLUMN address TEXT;
     ALTER TABLE branches ADD COLUMN phone TEXT;
     ALTER TABLE branches ADD COLUMN email TEXT;
     ALTER TABLE branches ADD COLUMN url TEXT;
     CREATE TABLE sublocations (
         id          INTEGER PRIMARY KEY,
         branch_id   INTEGER NOT NULL REFERENCES branches (id),
         name        TEXT NOT NULL,
         row_version INTEGER NOT NULL DEFAULT 1,
         UNIQUE (branch_id, name)
     ) STRICT;
     CREATE TABLE collections (
         id          INTEGER PRIMARY KEY,
         branch_id   INTEGER NOT NULL REFERENCES branches (id),
         name        TEXT NOT NULL,
         row_version INTEGER NOT NULL DEFAULT 1,
         UNIQUE (branch_id, name)
     ) STRICT;
     CREATE TABLE koha_codes (
         kind      INTEGER NOT NULL CHECK (kind BETWEEN 1 AND 4),
         local_id  INTEGER NOT NULL,
         code      TEXT NOT NULL,
         PRIMARY KEY (kind, local_id)
     ) STRICT, WITHOUT ROWID;
     CREATE INDEX koha_codes_by_code ON koha_codes (kind, code);
     ALTER TABLE items ADD COLUMN sublocation_id INTEGER REFERENCES sublocations (id);
     ALTER TABLE items ADD COLUMN collection_id INTEGER REFERENCES collections (id);",
    // 15: codes leave the core (items 23a, 23b): a branch is its name, an Item points at
    // the registries, and the location and collection terms go. `migrate` turns foreign
    // keys off around it, since `branches` is rebuilt under the tables that reference it.
    "CREATE TABLE branches_without_code (
         id          INTEGER PRIMARY KEY,
         name        TEXT NOT NULL,
         row_version INTEGER NOT NULL DEFAULT 1,
         address     TEXT,
         phone       TEXT,
         email       TEXT,
         url         TEXT
     ) STRICT;
     INSERT INTO branches_without_code (id, name, row_version, address, phone, email, url)
         SELECT id, name, row_version, address, phone, email, url FROM branches;
     DROP TABLE branches;
     ALTER TABLE branches_without_code RENAME TO branches;
     ALTER TABLE items DROP COLUMN location;
     ALTER TABLE items DROP COLUMN collection;
     DELETE FROM terms WHERE vocabulary IN (3, 4);",
    // 16: circulation policies take the place of item types (item 23c). Each item type
    // becomes a policy with the same id and its name; the type code goes to the edge.
    // Renaming the table first carries the reference of `items` along; the rebuild then
    // drops `code`. Foreign keys are off, as for migration 15.
    "INSERT OR REPLACE INTO koha_codes (kind, local_id, code) SELECT 4, id, code FROM item_types;
     ALTER TABLE item_types RENAME TO circulation_policies;
     CREATE TABLE circulation_policies_without_code (
         id          INTEGER PRIMARY KEY,
         name        TEXT NOT NULL,
         row_version INTEGER NOT NULL DEFAULT 1
     ) STRICT;
     INSERT INTO circulation_policies_without_code (id, name, row_version)
         SELECT id, description, row_version FROM circulation_policies;
     DROP TABLE circulation_policies;
     ALTER TABLE circulation_policies_without_code RENAME TO circulation_policies;
     ALTER TABLE items RENAME COLUMN item_type TO policy_id;",
    // 17: a library's translation of its Koha item types into classes and coded
    // statements, kept at the MARC edge (item 23e).
    "CREATE TABLE koha_type_statements (
         code      TEXT NOT NULL,
         entity    INTEGER NOT NULL CHECK (entity BETWEEN 1 AND 2),
         position  INTEGER NOT NULL,
         property  TEXT NOT NULL,
         scheme    TEXT NOT NULL,
         value     TEXT NOT NULL,
         PRIMARY KEY (code, entity, position)
     ) STRICT, WITHOUT ROWID;",
    // 18: titles other than the preferred one become statements (item 29, part 5a); the
    // migration only fills them from the stored source records.
    "SELECT 1;",
    // 19: notes with a type, custodial history and frequency become statements (item 29,
    // part 5b); the migration only fills them from the stored source records.
    "SELECT 1;",
    // 20: production, distribution, manufacture and copyright dates become statements, and
    // every place and publisher of the publication is kept (item 29, part 5c); the
    // migration only fills them from the stored source records.
    "SELECT 1;",
    // 21: series and related works become relations of the Work (item 29, part 5d); the
    // migration only fills them from the stored source records.
    "SELECT 1;", // 22: geographic coverage, languages of the parts, scripts and electronic locations
    // become statements (item 29, part 5e); the migration only fills them from the stored
    // source records.
    "SELECT 1;",
    // 23: the extent keeps `300 $a $f $g`; physical details, dimensions and accompanying
    // material become statements (item 29, part 5e), filled from the stored source records.
    "SELECT 1;",
    // 24: the administrative metadata (Leader/05, `001`, `003`, `005`, `008/00-05`, `040`)
    // becomes a statement of the Instance (item 29, part 5e); the migration only fills it
    // from the stored source records.
    "SELECT 1;",
    // 25: the coded publication of `008` (type of date, dates, country) becomes statements
    // (item 29, part 5e); the migration only fills them from the stored source records.
    "SELECT 1;",
    // 26: the statement of responsibility (`245 $c`) becomes a statement of the Instance
    // (item 29, part 5f); the migration only fills it from the stored source records.
    "SELECT 1;",
    // 27: a subject keeps what each subdivision names (item 29, part 5f), as the codes of
    // its kinds separated by commas; two headings with other subdivisions are two subjects.
    // The migration fills them from the stored source records.
    "ALTER TABLE subjects ADD COLUMN subdivisions TEXT NOT NULL DEFAULT '';
     DROP INDEX subjects_identity;
     CREATE UNIQUE INDEX subjects_identity
         ON subjects (kind, heading, coalesce(thesaurus, 0), subdivisions);",
    // 28: an agent keeps where each part of its heading after the first starts (item 29,
    // part 5f), as `kind@start` pairs separated by commas. The migration fills them from
    // the stored source records.
    "ALTER TABLE agents ADD COLUMN name_parts TEXT NOT NULL DEFAULT '';",
    // 29: a contribution keeps the identifiers its record gives the agent (`$0`, `$1`) and
    // the relator term as written beside the code (item 29, part 5f). They are the record's:
    // records of one agent do not all link it. The migration fills them from the stored
    // source records.
    "CREATE TABLE contribution_identifiers (
         work_id       INTEGER NOT NULL,
         contribution  INTEGER NOT NULL,
         position      INTEGER NOT NULL,
         kind          INTEGER NOT NULL CHECK (kind BETWEEN 1 AND 255),
         value         TEXT NOT NULL,
         PRIMARY KEY (work_id, contribution, position),
         FOREIGN KEY (work_id, contribution) REFERENCES contributions (work_id, position)
             ON DELETE CASCADE
     ) STRICT, WITHOUT ROWID;
     ALTER TABLE contributions ADD COLUMN role_term TEXT;",
    // 30: a subject that names an agent says which kind (600 person or family, 610
    // organization, 611 meeting) and keeps the parts of its name; every subject keeps the
    // links its record gives the heading (item 29, part 5f). Kind 3 was any agent and is
    // now a person; the migration reads the other kinds, the parts and the links from the
    // stored source records.
    "ALTER TABLE subjects ADD COLUMN name_parts TEXT NOT NULL DEFAULT '';
     CREATE TABLE subject_identifiers (
         work_id   INTEGER NOT NULL,
         subject   INTEGER NOT NULL,
         position  INTEGER NOT NULL,
         kind      INTEGER NOT NULL CHECK (kind BETWEEN 1 AND 255),
         value     TEXT NOT NULL,
         PRIMARY KEY (work_id, subject, position),
         FOREIGN KEY (work_id, subject) REFERENCES work_subjects (work_id, position)
             ON DELETE CASCADE
     ) STRICT, WITHOUT ROWID;",
    // 31: the description conventions of Leader/18 (AACR 2, ISBD) join the administrative
    // metadata (item 29, part 5f); the migration only fills them from the stored source
    // records.
    "SELECT 1;",
    // 32: every classification field (`050`, `080`, `082`, `084`) becomes a statement of the
    // Work (item 29, part 5f), beside the main number the Work keeps; the migration only fills
    // them from the stored source records.
    "SELECT 1;",
    // 33: the positions of a book in `008/18-34` (illustrations, coded audience, nature of
    // the contents, conference, festschrift, index, literary form, biography) become
    // statements of the Work (item 29, part 5f); the migration only fills them from the
    // stored source records.
    "SELECT 1;",
    // 34: the time periods of `045` become statements of the Work and the numbers of
    // national bibliographic agencies of `016` statements of the Instance (item 29, part
    // 5f); the migration only fills them from the stored source records.
    "SELECT 1;",
    // 35: the forms of the Work of `380` become `bf:genreForm` statements (item 29, part
    // 5f); the migration only fills them from the stored source records.
    "SELECT 1;",
    // 36: the category of material leaves (bibframe-completo.md, item 14b). An Instance
    // whose own category was digital (7) under a Work that was not keeps it as the class
    // `Electronic`, as the import now gives it; then the columns go.
    "INSERT OR IGNORE INTO ontology_names (name) VALUES ('Electronic');
     INSERT OR IGNORE INTO entity_classes (subject_kind, subject_id, position, class)
         SELECT 3, i.id,
                COALESCE((SELECT MAX(position) + 1 FROM entity_classes
                          WHERE subject_kind = 3 AND subject_id = i.id), 0),
                (SELECT id FROM ontology_names WHERE name = 'Electronic')
         FROM instances i JOIN works w ON w.id = i.work_id
         WHERE i.material_type = 7 AND w.material_type IS NOT 7;
     ALTER TABLE works DROP COLUMN material_type;
     ALTER TABLE instances DROP COLUMN material_type;",
    // 37: the history of an entity (docs/specs/catalog/history.md): when each command
    // ran, and which Works and Instances it touched. Older edits of a Work or an Instance
    // are found from their commands; when they ran was not kept.
    "ALTER TABLE audit_log ADD COLUMN at TEXT;
     CREATE TABLE audit_entities (
         entity_kind INTEGER NOT NULL,
         entity_id   INTEGER NOT NULL,
         audit_seq   INTEGER NOT NULL REFERENCES audit_log (seq),
         PRIMARY KEY (entity_kind, entity_id, audit_seq)
     ) STRICT, WITHOUT ROWID;
     INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
         SELECT 2, json_extract(command, '$.Catalog.UpdateWork.work'), seq
         FROM audit_log WHERE kind = 'catalog.update_work'
         UNION ALL
         SELECT 3, json_extract(command, '$.Catalog.UpdateInstance.instance'), seq
         FROM audit_log WHERE kind = 'catalog.update_instance'
         UNION ALL
         SELECT 3, json_extract(command, '$.Catalog.SaveItems.instance'), seq
         FROM audit_log WHERE kind = 'catalog.save_items';",
    // 38: an Instance can be hidden from the OPAC (docs/specs/catalog/opac-visibility.md);
    // the records already stored take it from their `942 $n`.
    "ALTER TABLE instances ADD COLUMN opac_hidden INTEGER NOT NULL DEFAULT 0
         CHECK (opac_hidden IN (0, 1));",
    // 39: an agent is edited once for every record that names it
    // (docs/specs/catalog/authorities.md); an edit names the version it read.
    "ALTER TABLE agents ADD COLUMN row_version INTEGER NOT NULL DEFAULT 1;",
    // 40: a subject is edited once for every record that names it, as an agent is.
    "ALTER TABLE subjects ADD COLUMN row_version INTEGER NOT NULL DEFAULT 1;",
    // 41: the work lists read a person's commands, and the imports of a day, from the
    // newest (docs/specs/catalog/facets.md, items 15 and 16).
    "CREATE INDEX audit_by_actor ON audit_log (actor, seq) WHERE actor IS NOT NULL;
     CREATE INDEX audit_by_kind ON audit_log (kind, at);
     CREATE INDEX audit_entities_by_seq ON audit_entities (audit_seq);",
    // 42: lists of families the team saves (docs/specs/catalog/batch.md, part c). A
    // family is kept by its head as the listing writes it (`h12`, `w7`); `added` orders
    // a list, the last added first.
    "CREATE TABLE saved_lists (
         id          INTEGER PRIMARY KEY,
         name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
         row_version INTEGER NOT NULL DEFAULT 1
     ) STRICT;
     CREATE TABLE saved_list_families (
         list_id INTEGER NOT NULL REFERENCES saved_lists (id),
         head    TEXT NOT NULL,
         added   INTEGER NOT NULL,
         PRIMARY KEY (list_id, head)
     ) STRICT, WITHOUT ROWID;
     CREATE INDEX saved_list_families_by_added ON saved_list_families (list_id, added);",
    // 43: the imports from a file, newest first, without reading each command's JSON at
    // every page of "imported today" (docs/specs/catalog/facets.md, item 16). The
    // condition must stay word for word the one `worklist::CHOSEN_IMPORTS` names.
    "CREATE INDEX audit_imports ON audit_log (at)
     WHERE kind = 'catalog.import_record'
        OR (kind = 'catalog.add_record'
            AND json_extract(command, '$.Catalog.AddRecord.source') IS NOT NULL);",
    // 44: patrons and their categories (docs/specs/circulation/patrons.md). A category
    // has exactly one of the two periods. Dates are ISO text, as everywhere else.
    "CREATE TABLE patron_categories (
         id               INTEGER PRIMARY KEY,
         name             TEXT NOT NULL UNIQUE,
         enrolment_months INTEGER,
         enrolment_until  TEXT,
         row_version      INTEGER NOT NULL DEFAULT 1,
         CHECK ((enrolment_months IS NULL) <> (enrolment_until IS NULL))
     );
     CREATE TABLE patrons (
         id              INTEGER PRIMARY KEY,
         cardnumber      TEXT NOT NULL UNIQUE,
         surname         TEXT NOT NULL,
         first_name      TEXT,
         cpf             TEXT UNIQUE,
         date_of_birth   TEXT,
         email           TEXT,
         phone           TEXT,
         address         TEXT,
         branch_id       INTEGER NOT NULL REFERENCES branches (id),
         category_id     INTEGER NOT NULL REFERENCES patron_categories (id),
         enrolled        TEXT NOT NULL,
         expires         TEXT NOT NULL,
         staff_note      TEXT,
         reading_history INTEGER NOT NULL DEFAULT 0,
         row_version     INTEGER NOT NULL DEFAULT 1
     );
     CREATE INDEX patrons_by_name ON patrons (surname, first_name);",
    // 45: circulation rules (docs/specs/circulation/rules.md). NULL is "any"; one value
    // per kind and scope, which the unique index enforces with NULL counted as 0.
    "CREATE TABLE circulation_rules (
         id          INTEGER PRIMARY KEY,
         kind        TEXT NOT NULL,
         branch_id   INTEGER REFERENCES branches (id),
         category_id INTEGER REFERENCES patron_categories (id),
         policy_id   INTEGER REFERENCES circulation_policies (id),
         value       TEXT NOT NULL
     );
     CREATE UNIQUE INDEX circulation_rules_scope ON circulation_rules
         (kind, coalesce(branch_id, 0), coalesce(category_id, 0), coalesce(policy_id, 0));",
    // 46: each branch's calendar (docs/specs/circulation/calendar.md). Weekdays count
    // from Sunday = 0, as in Koha; dates are ISO text. A branch takes its calendar with it.
    "CREATE TABLE calendar_weekly (
         branch_id   INTEGER NOT NULL REFERENCES branches (id) ON DELETE CASCADE,
         weekday     INTEGER NOT NULL CHECK (weekday BETWEEN 0 AND 6),
         title       TEXT NOT NULL,
         description TEXT,
         PRIMARY KEY (branch_id, weekday)
     );
     CREATE TABLE calendar_annual (
         branch_id   INTEGER NOT NULL REFERENCES branches (id) ON DELETE CASCADE,
         month       INTEGER NOT NULL CHECK (month BETWEEN 1 AND 12),
         day         INTEGER NOT NULL CHECK (day BETWEEN 1 AND 31),
         title       TEXT NOT NULL,
         description TEXT,
         PRIMARY KEY (branch_id, month, day)
     );
     CREATE TABLE calendar_dates (
         branch_id   INTEGER NOT NULL REFERENCES branches (id) ON DELETE CASCADE,
         day         TEXT NOT NULL,
         open        INTEGER NOT NULL CHECK (open IN (0, 1)),
         title       TEXT NOT NULL,
         description TEXT,
         PRIMARY KEY (branch_id, day)
     );",
    // 47: current loans (circulacao/emprestimo.md), one per Item; RFC 9557 times (zoned).
    "CREATE TABLE loans (
         id        INTEGER PRIMARY KEY,
         item_id   INTEGER NOT NULL UNIQUE REFERENCES items (id),
         patron_id INTEGER NOT NULL REFERENCES patrons (id),
         branch_id INTEGER NOT NULL REFERENCES branches (id),
         issued_at TEXT NOT NULL,
         due       TEXT NOT NULL,
         on_site   INTEGER NOT NULL CHECK (on_site IN (0, 1))
     );
     CREATE INDEX loans_by_patron ON loans (patron_id);",
    // 48: ended loans and transfers between branches (docs/specs/circulation/check-in.md).
    // An ended loan keeps its patron only when the patron's reading history is kept.
    "CREATE TABLE returned_loans (
         id          INTEGER PRIMARY KEY,
         item_id     INTEGER NOT NULL REFERENCES items (id),
         patron_id   INTEGER REFERENCES patrons (id),
         branch_id   INTEGER NOT NULL REFERENCES branches (id),
         issued_at   TEXT NOT NULL,
         due         TEXT NOT NULL,
         on_site     INTEGER NOT NULL CHECK (on_site IN (0, 1)),
         returned_at TEXT NOT NULL,
         return_branch_id INTEGER NOT NULL REFERENCES branches (id)
     );
     CREATE INDEX returned_loans_by_patron ON returned_loans (patron_id)
         WHERE patron_id IS NOT NULL;
     CREATE TABLE transfers (
         id          INTEGER PRIMARY KEY,
         item_id     INTEGER NOT NULL REFERENCES items (id),
         from_branch INTEGER NOT NULL REFERENCES branches (id),
         to_branch   INTEGER NOT NULL REFERENCES branches (id),
         reason      TEXT NOT NULL,
         sent_at     TEXT NOT NULL,
         arrived_at  TEXT
     );
     CREATE UNIQUE INDEX transfers_open ON transfers (item_id) WHERE arrived_at IS NULL;",
    // 49: renewals (docs/specs/circulation/renewal.md); an ended loan keeps its count.
    "ALTER TABLE loans ADD COLUMN renewals INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE loans ADD COLUMN renewed_at TEXT;
     ALTER TABLE returned_loans ADD COLUMN renewals INTEGER NOT NULL DEFAULT 0;",
    // 50: restrictions on a patron (docs/specs/circulation/suspension.md). A NULL `expires`
    // lasts until lifted; a patron has at most one suspension, which a later one extends.
    "CREATE TABLE patron_restrictions (
         id         INTEGER PRIMARY KEY,
         patron_id  INTEGER NOT NULL REFERENCES patrons (id),
         kind       TEXT NOT NULL CHECK (kind IN ('SUSPENSION')),
         expires    TEXT,
         created_at TEXT NOT NULL
     );
     CREATE UNIQUE INDEX patron_restrictions_one_suspension
         ON patron_restrictions (patron_id) WHERE kind = 'SUSPENSION';",
    // 51: a patron's account (docs/specs/circulation/account.md). Debits and credits share the
    // table, as in Koha: a line is one or the other, amounts in cents, credits negative.
    // The types are checked by the code, so a new one needs no table rebuild.
    "CREATE TABLE account_lines (
         id          INTEGER PRIMARY KEY,
         patron_id   INTEGER NOT NULL REFERENCES patrons (id),
         debit_type  TEXT,
         credit_type TEXT,
         status      TEXT,
         amount      INTEGER NOT NULL,
         outstanding INTEGER NOT NULL,
         item_id     INTEGER,
         loan_id     INTEGER,
         branch_id   INTEGER,
         staff_id    INTEGER,
         created_at  TEXT NOT NULL,
         updated_at  TEXT NOT NULL,
         CHECK ((debit_type IS NULL) <> (credit_type IS NULL))
     );
     CREATE INDEX account_lines_by_patron ON account_lines (patron_id);
     CREATE TABLE account_offsets (
         id         INTEGER PRIMARY KEY,
         credit_id  INTEGER REFERENCES account_lines (id),
         debit_id   INTEGER REFERENCES account_lines (id),
         kind       TEXT NOT NULL,
         amount     INTEGER NOT NULL,
         created_at TEXT NOT NULL
     );",
    // 52: holds (docs/specs/circulation/holds.md). `priority` is the place in the
    // Instance's queue; a hold that ends moves to `ended_holds`, without its patron unless
    // the patron keeps a reading history.
    "CREATE TABLE holds (
         id          INTEGER PRIMARY KEY,
         patron_id   INTEGER NOT NULL REFERENCES patrons (id),
         instance_id INTEGER NOT NULL REFERENCES instances (id),
         item_id     INTEGER REFERENCES items (id),
         pickup_id   INTEGER NOT NULL REFERENCES branches (id),
         priority    INTEGER NOT NULL,
         placed_on   TEXT NOT NULL,
         created_at  TEXT NOT NULL
     );
     CREATE INDEX holds_by_instance ON holds (instance_id, priority);
     CREATE INDEX holds_by_patron ON holds (patron_id);
     CREATE TABLE ended_holds (
         id          INTEGER PRIMARY KEY,
         patron_id   INTEGER REFERENCES patrons (id),
         instance_id INTEGER NOT NULL REFERENCES instances (id),
         item_id     INTEGER REFERENCES items (id),
         pickup_id   INTEGER NOT NULL REFERENCES branches (id),
         placed_on   TEXT NOT NULL,
         ended_at    TEXT NOT NULL,
         outcome     TEXT NOT NULL CHECK (outcome IN ('CANCELLED'))
     );",
    // 53: a hold set aside for its patron (docs/specs/circulation/holds.md, part b).
    // `found` is `W` waiting at the pickup branch or `T` in transit to it, with priority 0;
    // `item_level` keeps whether the patron asked for the Item, since a record hold gets its
    // Item when it is set aside. A filled hold ends as `FILLED`, so `ended_holds` is rebuilt
    // with the wider check.
    "ALTER TABLE holds ADD COLUMN item_level INTEGER NOT NULL DEFAULT 0
         CHECK (item_level IN (0, 1));
     UPDATE holds SET item_level = 1 WHERE item_id IS NOT NULL;
     ALTER TABLE holds ADD COLUMN found TEXT CHECK (found IN ('W', 'T'));
     ALTER TABLE holds ADD COLUMN waiting_since TEXT;
     ALTER TABLE holds ADD COLUMN expires_on TEXT;
     CREATE TABLE ended_holds_new (
         id          INTEGER PRIMARY KEY,
         patron_id   INTEGER REFERENCES patrons (id),
         instance_id INTEGER NOT NULL REFERENCES instances (id),
         item_id     INTEGER REFERENCES items (id),
         pickup_id   INTEGER NOT NULL REFERENCES branches (id),
         placed_on   TEXT NOT NULL,
         ended_at    TEXT NOT NULL,
         outcome     TEXT NOT NULL CHECK (outcome IN ('CANCELLED', 'FILLED'))
     );
     INSERT INTO ended_holds_new SELECT * FROM ended_holds;
     DROP TABLE ended_holds;
     ALTER TABLE ended_holds_new RENAME TO ended_holds;",
    // 54: overdue notice rules and the queue of notices (docs/specs/circulation/notices.md).
    // A NULL branch is any branch. A notice goes out once per patron, kind, level, branch,
    // transport and day, which the unique index enforces for the hourly run.
    "CREATE TABLE overdue_notice_rules (
         id          INTEGER PRIMARY KEY,
         branch_id   INTEGER REFERENCES branches (id),
         category_id INTEGER NOT NULL REFERENCES patron_categories (id),
         level       INTEGER NOT NULL CHECK (level BETWEEN 1 AND 3),
         delay       INTEGER NOT NULL CHECK (delay > 0),
         email       INTEGER NOT NULL CHECK (email IN (0, 1)),
         print       INTEGER NOT NULL CHECK (print IN (0, 1))
     );
     CREATE UNIQUE INDEX overdue_notice_rules_scope
         ON overdue_notice_rules (coalesce(branch_id, 0), category_id, level);
     CREATE TABLE notices (
         id         INTEGER PRIMARY KEY,
         patron_id  INTEGER NOT NULL REFERENCES patrons (id),
         kind       TEXT NOT NULL CHECK (kind IN ('OVERDUE')),
         level      INTEGER CHECK (level BETWEEN 1 AND 3),
         branch_id  INTEGER NOT NULL REFERENCES branches (id),
         transport  TEXT NOT NULL CHECK (transport IN ('email', 'print')),
         to_address TEXT,
         status     TEXT NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'sent', 'failed')),
         day        TEXT NOT NULL,
         created_at TEXT NOT NULL
     );
     CREATE UNIQUE INDEX notices_once
         ON notices (patron_id, kind, coalesce(level, 0), branch_id, transport, day);
     CREATE TABLE notice_items (
         notice_id INTEGER NOT NULL REFERENCES notices (id),
         item_id   INTEGER NOT NULL REFERENCES items (id),
         due       TEXT NOT NULL,
         PRIMARY KEY (notice_id, item_id)
     );",
    // 55: restrictions for overdue notices (docs/specs/circulation/notices.md, part b). A
    // patron has at most one restriction of each kind, so the table is rebuilt with the
    // wider check; `daily_runs` keeps the day a once-a-day run last went through.
    "ALTER TABLE overdue_notice_rules ADD COLUMN restricts INTEGER NOT NULL DEFAULT 0
         CHECK (restricts IN (0, 1));
     CREATE TABLE patron_restrictions_new (
         id         INTEGER PRIMARY KEY,
         patron_id  INTEGER NOT NULL REFERENCES patrons (id),
         kind       TEXT NOT NULL CHECK (kind IN ('SUSPENSION', 'OVERDUES')),
         expires    TEXT,
         created_at TEXT NOT NULL
     );
     INSERT INTO patron_restrictions_new SELECT * FROM patron_restrictions;
     DROP TABLE patron_restrictions;
     ALTER TABLE patron_restrictions_new RENAME TO patron_restrictions;
     CREATE UNIQUE INDEX patron_restrictions_one_per_kind
         ON patron_restrictions (patron_id, kind);
     CREATE TABLE daily_runs (
         name TEXT PRIMARY KEY,
         day  TEXT NOT NULL
     );",
    // 56: when the sender sent a notice, or gave up on it (circulacao/avisos.md, part c).
    "ALTER TABLE notices ADD COLUMN sent_at TEXT;
     CREATE INDEX notices_pending ON notices (id) WHERE status = 'pending';",
    // 57: the notice of a hold waiting to be picked up (docs/specs/circulation/notices.md,
    // part d), by patron category. `notices` takes the new kind and the hold's last day,
    // and only overdue notices are kept to one a day; an Item of a hold notice has no due
    // date, so both tables are rebuilt.
    "CREATE TABLE hold_notice_preferences (
         category_id INTEGER PRIMARY KEY REFERENCES patron_categories (id),
         email       INTEGER NOT NULL CHECK (email IN (0, 1)),
         print       INTEGER NOT NULL CHECK (print IN (0, 1))
     );
     CREATE TABLE notices_new (
         id         INTEGER PRIMARY KEY,
         patron_id  INTEGER NOT NULL REFERENCES patrons (id),
         kind       TEXT NOT NULL CHECK (kind IN ('OVERDUE', 'HOLD')),
         level      INTEGER CHECK (level BETWEEN 1 AND 3),
         branch_id  INTEGER NOT NULL REFERENCES branches (id),
         transport  TEXT NOT NULL CHECK (transport IN ('email', 'print')),
         to_address TEXT,
         status     TEXT NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'sent', 'failed')),
         day        TEXT NOT NULL,
         created_at TEXT NOT NULL,
         sent_at    TEXT,
         hold_until TEXT
     );
     INSERT INTO notices_new (id, patron_id, kind, level, branch_id, transport, to_address,
                              status, day, created_at, sent_at)
         SELECT id, patron_id, kind, level, branch_id, transport, to_address, status, day,
                created_at, sent_at
         FROM notices;
     CREATE TABLE notice_items_new (
         notice_id INTEGER NOT NULL REFERENCES notices (id),
         item_id   INTEGER NOT NULL REFERENCES items (id),
         due       TEXT,
         PRIMARY KEY (notice_id, item_id)
     );
     INSERT INTO notice_items_new SELECT * FROM notice_items;
     DROP TABLE notice_items;
     DROP TABLE notices;
     ALTER TABLE notices_new RENAME TO notices;
     ALTER TABLE notice_items_new RENAME TO notice_items;
     CREATE UNIQUE INDEX notices_once
         ON notices (patron_id, kind, coalesce(level, 0), branch_id, transport, day)
         WHERE kind = 'OVERDUE';
     CREATE INDEX notices_pending ON notices (id) WHERE status = 'pending';",
    // 58: the library's own notice texts (docs/specs/circulation/notices.md, part g).
    "CREATE TABLE notice_texts (
         kind    TEXT PRIMARY KEY
                 CHECK (kind IN ('OVERDUE1', 'OVERDUE2', 'OVERDUE3', 'HOLD')),
         subject TEXT NOT NULL,
         body    TEXT NOT NULL
     );",
    // 59: the notice board of the homes (docs/specs/interface/noticeboard.md).
    "CREATE TABLE board_notes (
         id          INTEGER PRIMARY KEY,
         kind        TEXT NOT NULL
                     CHECK (kind IN ('staff', 'institutional', 'personal', 'urgent')),
         audience    TEXT NOT NULL CHECK (audience IN ('staff', 'public')),
         text        TEXT NOT NULL,
         author_id   INTEGER NOT NULL REFERENCES staff_accounts (id),
         day         TEXT NOT NULL,
         row_version INTEGER NOT NULL DEFAULT 1
     ) STRICT;",
    // 60: OPAC password (Argon2id); 61-65: source identifiers, offline repository, OAI
    "ALTER TABLE patrons ADD COLUMN password_hash TEXT;", // datestamps, Koha keys
    include_str!("import_provenance.sql"),
    include_str!("repository/schema.sql"),
    include_str!("oai_datestamps.sql"),
    include_str!("koha_keys.sql"),
    include_str!("koha_history.sql"),
    "ALTER TABLE patrons ADD COLUMN anonymized_at TEXT;", // 66: anonymization (lgpd.md)
    "ALTER TABLE items ADD COLUMN last_seen TEXT;",       // 67: inventory (catalogo/inventario.md)
    include_str!("returned_categories.sql"),
    include_str!("hold_suspension.sql"),
    include_str!("patron_fields.sql"),
    include_str!("koha_attribute_keys.sql"),
    include_str!("item_status.sql"),
    include_str!("returned_loan_ids.sql"),
    include_str!("loan_ids.sql"),
    include_str!("patron_origins.sql"),
    include_str!("independent_authorities.sql"),
    include_str!("report_library.sql"),
    "CREATE TABLE IF NOT EXISTS report_branch_grants (
        staff_id INTEGER NOT NULL REFERENCES staff_accounts(id) ON DELETE CASCADE,
        branch_id INTEGER NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
        PRIMARY KEY(staff_id, branch_id)
    ) STRICT;",
    "CREATE INDEX IF NOT EXISTS returned_loans_by_local_day
        ON returned_loans(substr(returned_at,1,10));",
    "ALTER TABLE returned_loans ADD COLUMN renewed_at TEXT;
    CREATE TABLE movement_receipts (
        source_key TEXT PRIMARY KEY, selection TEXT NOT NULL
    ) STRICT, WITHOUT ROWID;
    CREATE INDEX returned_loans_by_item ON returned_loans(item_id);",
    include_str!("due_notices.sql"),
    include_str!("auto_renewal.sql"),
    include_str!("renewal_notices.sql"),
    include_str!("account_notes.sql"),
    include_str!("hold_reasons.sql"),
    include_str!("koha_hold_keys.sql"),
    // 87: a patron's ended holds, the latest first (docs/specs/circulation/holds.md, item 25).
    "CREATE INDEX ended_holds_by_patron ON ended_holds(patron_id, ended_at);",
    include_str!("local_uses.sql"),
    include_str!("transfer_limits.sql"),
    include_str!("staff_profiles.sql"),
    include_str!("split_permissions.sql"),
    include_str!("disabled_staff.sql"),
    include_str!("message_preferences.sql"),
    include_str!("circulation_notices.sql"),
    // 95: the patron's SMS number (docs/specs/circulation/message-preferences.md, item 13).
    "ALTER TABLE patrons ADD COLUMN mobile_number TEXT;",
    include_str!("mobile_notices.sql"),
    include_str!("notice_short_texts.sql"),
    include_str!("telegram_links.sql"),
    include_str!("guarantors.sql"),
    include_str!("guarantee_limits.sql"),
    include_str!("guarantor_view.sql"),
    include_str!("capture_confirmations.sql"),
    include_str!("shared_headings.sql"),
    include_str!("password_recovery.sql"),
    include_str!("registration_requests.sql"),
    include_str!("former_cards.sql"),
    include_str!("detail_requests.sql"),
    include_str!("contents.sql"),
    include_str!("content_images.sql"),
    include_str!("koha_content_keys.sql"),
    include_str!("appearance.sql"),
    include_str!("content_blocks.sql"),
    include_str!("covers.sql"),
    include_str!("koha_cover_keys.sql"),
    include_str!("cover_lookups.sql"),
    include_str!("cover_links.sql"),
    include_str!("serial_settings.sql"),
    include_str!("page_slugs.sql"),
    include_str!("page_addresses.sql"),
    include_str!("purchase_suggestions.sql"),
    include_str!("cover_sketches.sql"),
    include_str!("cover_searches.sql"),
    include_str!("cover_archive_source.sql"),
    include_str!("page_states.sql"),
    include_str!("availability.sql"),
    include_str!("local_subjects.sql"),
    include_str!("koha_serial_keys.sql"),
    include_str!("suggestion_notices.sql"),
    include_str!("content_formats.sql"),
    // 130: a serial's first and last issue, numbering notes and former frequency become
    // statements of the Instance (complete-bibframe.md, item 29, part 10.2a); the records
    // already stored get them from their source record after this step.
    "SELECT 1;",
    include_str!("authority_merge.sql"),
    include_str!("suggestion_decision_notices.sql"),
    include_str!("subscriptions.sql"),
    include_str!("suggestion_index.sql"),
    include_str!("authority_distinct.sql"),
    include_str!("koha_suggestion_keys.sql"),
    include_str!("authority_index.sql"),
    include_str!("saved_searches.sql"),
    include_str!("currencies.sql"),
    include_str!("koha_currencies.sql"),
    include_str!("koha_subscription_keys.sql"),
    include_str!("budgets.sql"),
    include_str!("host_links.sql"),
    include_str!("serial_receiving.sql"),
    include_str!("area_blocks.sql"),
    include_str!("part_links.sql"),
    include_str!("koha_budget_keys.sql"),
    include_str!("content_versions.sql"),
    "CREATE TABLE import_catalog_cursors (
        batch TEXT PRIMARY KEY, selection TEXT NOT NULL,
        committed INTEGER NOT NULL CHECK(committed > 0)
    ) STRICT, WITHOUT ROWID;",
    include_str!("suggestion_costs.sql"),
    include_str!("serial_items.sql"),
    include_str!("vendors.sql"),
    include_str!("subscription_vendors.sql"),
    include_str!("koha_vendor_keys.sql"),
    include_str!("record_lists.sql"),
    include_str!("print_settings.sql"),
    // 157: the Item notes of the source records (item-batches.md, item 20); data only.
    "SELECT 1;",
    include_str!("koha_print_keys.sql"),
    include_str!("serial_claims.sql"),
    include_str!("claim_notice_text.sql"),
    include_str!("patron_lists.sql"),
    include_str!("patron_list_invitations.sql"),
    include_str!("label_designs.sql"),
    include_str!("deleted_items.sql"),
    include_str!("koha_issue_keys.sql"),
    include_str!("koha_list_keys.sql"),
    include_str!("label_batches.sql"),
    include_str!("subscription_history.sql"),
    include_str!("cover_reindex.sql"),
    include_str!("appearance_carousel.sql"),
    include_str!("deleted_instances.sql"),
    include_str!("koha_label_batch_keys.sql"),
    include_str!("serial_alerts.sql"),
    include_str!("print_images.sql"),
    include_str!("card_designs.sql"),
    include_str!("serial_notices.sql"),
    include_str!("serial_alert_notices.sql"),
    include_str!("catalog_settings.sql"),
    include_str!("koha_card_keys.sql"),
    include_str!("card_batches.sql"),
    include_str!("branch_barcode_prefixes.sql"),
    include_str!("subscription_renewal.sql"),
    include_str!("koha_card_batch_keys.sql"),
    include_str!("vendor_purchasing.sql"),
    include_str!("payment_methods.sql"),
    include_str!("vendor_contracts.sql"),
    include_str!("ai_settings.sql"),
    include_str!("vendor_index.sql"),
    include_str!("koha_contract_keys.sql"),
    include_str!("baskets.sql"),
    include_str!("order_lines.sql"),
    include_str!("routing_lists.sql"),
    include_str!("order_line_suggestions.sql"),
    include_str!("routing_slip_blocks.sql"),
    include_str!("order_line_items.sql"),
    include_str!("import_lineage.sql"),
    include_str!("basket_order_mail.sql"),
    include_str!("order_cancellations.sql"),
    include_str!("invoices.sql"),
    include_str!("order_claims.sql"),
    include_str!("invoice_adjustments.sql"),
    include_str!("merge_invoices.sql"),
    include_str!("basket_deletion.sql"),
    include_str!("order_claim_notice.sql"),
    include_str!("order_line_transfers.sql"),
    // 206. Keep target lookups and check the kind on the same Work link
    // without visiting every repeated position (ADR 0009).
    "DROP INDEX work_relations_by_related;
     CREATE INDEX work_relations_by_related ON work_relations(related_work_id, work_id, kind);",
    include_str!("order_line_index.sql"),
    // 208. Bound kind-only existence probes even when many links repeat.
    "CREATE INDEX IF NOT EXISTS work_relations_by_kind ON work_relations(work_id, kind);",
    include_str!("order_line_receipts.sql"),
    include_str!("basket_groups.sql"),
    include_str!("invoice_index.sql"),
    include_str!("order_line_subscriptions.sql"),
    include_str!("koha_basket_keys.sql"),
    include_str!("koha_invoice_keys.sql"),
    // 215. An OCLC number has its own identifier kind (8). A system control
    // number (5) written with the `(OCoLC)` prefix becomes one, as the MARC
    // import now reads it; its Instance moves to a new version, so cached
    // record pages and the OAI-PMH datestamp follow the new RDF class.
    "UPDATE instances SET row_version = row_version + 1
       WHERE id IN (SELECT instance_id FROM instance_identifiers
                     WHERE kind = 5 AND substr(ltrim(value), 1, 7) = '(OCoLC)');
     UPDATE instance_identifiers SET kind = 8
       WHERE kind = 5 AND substr(ltrim(value), 1, 7) = '(OCoLC)';",
    // 216: the commands logged before every entity had a history join the history of
    // what their JSON names (docs/specs/catalog/history.md, section 4); data only, filled
    // by `audit_entities::backfill`.
    "SELECT 1;",
    // 217: the desk's pending readings (docs/performance/t-med-02-desk-pending.md). The
    // pull list asks, for each Item of a held Instance, whether a hold waits on it; the
    // staff home counts the open loans due before a bound. `IF NOT EXISTS`, so that tests
    // which set the schema version back can run the later steps again.
    "CREATE INDEX IF NOT EXISTS holds_by_item ON holds (item_id);
     CREATE INDEX IF NOT EXISTS loans_by_due ON loans (due);",
    // 218: named templates share the parent catalog settings revision.
    "CREATE TABLE IF NOT EXISTS call_number_profiles (
         name TEXT PRIMARY KEY CHECK(length(name) BETWEEN 1 AND 64),
         profile TEXT NOT NULL CHECK(json_valid(profile)),
         row_version INTEGER NOT NULL
     ) STRICT;",
    // 219: advisory shelf checks, including comparisons across all branches.
    "CREATE INDEX IF NOT EXISTS items_by_shelf_mark
         ON items(upper(trim(call_number)), home_branch, instance_id)
         WHERE withdrawn = 0 AND call_number IS NOT NULL;",
    // 220. The definition already belongs to exactly one staff account.
    "CREATE TABLE IF NOT EXISTS report_favorites (
         report_id INTEGER PRIMARY KEY REFERENCES report_definitions(id) ON DELETE CASCADE
     ) STRICT;",
    include_str!("circulation_settings.sql"),
    // 222. Private category labels follow the definition across revisions.
    "CREATE TABLE IF NOT EXISTS report_categories (
         report_id INTEGER PRIMARY KEY REFERENCES report_definitions(id) ON DELETE CASCADE,
         name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 60)
     ) STRICT;",
    // 223. A grant names one revision and one local account.
    "CREATE TABLE IF NOT EXISTS report_shares (
         report_id INTEGER NOT NULL,
         revision INTEGER NOT NULL,
         recipient INTEGER NOT NULL REFERENCES staff_accounts(id) ON DELETE CASCADE,
         PRIMARY KEY (report_id,recipient),
         FOREIGN KEY (report_id,revision) REFERENCES report_revisions(report_id,revision) ON DELETE CASCADE
     ) STRICT, WITHOUT ROWID;
     CREATE INDEX IF NOT EXISTS report_shares_received ON report_shares(recipient);",
    // 224: the ceilings of the group "Debt and fines" of the circulation choices
    // (policy-choices.md, item 23), one column each, added by
    // `circulation_columns::add_debt_columns` when missing, so that tests can run the
    // step again.
    "SELECT 1;",
    include_str!("desk_exceptions.sql"),
    // 226: the debt rows of the block matrix of the circulation choices
    // (docs/specs/circulation/desk-exceptions.md, items 8 to 10), one column each, added
    // by `circulation_columns::add_block_columns` when missing, so that tests can run the
    // step again.
    "SELECT 1;",
    // 227. Immutable author table versions and their selection history.
    include_str!("author_tables.sql"),
    // 228. Bound the cost of recent runs independently of unrelated staff activity.
    "CREATE INDEX IF NOT EXISTS audit_report_runs ON audit_log(actor,seq)
         WHERE kind='reports.run';",
    // 229: the overdue-renewal row of the block matrix (desk-exceptions.md, item 16), a
    // column added by `circulation_columns::add_overdue_column` when missing.
    "SELECT 1;",
    // 230: the group "Closed days" of the circulation choices (policy-choices.md, item 25),
    // six columns added by `circulation_columns::add_closed_days_columns` when missing.
    "SELECT 1;",
    // 231: the group "Holds and loan period" of the circulation choices (high-holds.md,
    // part b), five columns added by `circulation_columns::add_high_holds_columns` when
    // missing.
    "SELECT 1;",
    // 232: the split of the circulation and fines permissions (staff-profiles.md, item 43a).
    include_str!("circulation_permissions.sql"),
    // 233: the split of the patrons permission (staff-profiles.md, item 43b).
    include_str!("patron_permissions.sql"),
    // 234: the bin of the catalog (record-bin.md), with the columns `record_bin::add_columns`
    // adds when missing.
    include_str!("catalog_bin.sql"),
    // 235: the OPAC background and the browser icon (appearance.md, item 21), four columns
    // added by `appearance::add_background_columns` when missing.
    "SELECT 1;",
    // 236: the notice that an enrolment is about to end (expiry-notices.md); its columns are
    // added by `circulation_columns::add_enrolment_columns` when missing.
    include_str!("enrolment_notice.sql"),
    // 237: the patrons' requests to cancel a waiting hold (holds.md, items 41 to 46).
    include_str!("hold_cancellation_requests.sql"),
    // 238: the split of the administration permission (staff-profiles.md, item 43d).
    include_str!("administration_permissions.sql"),
    // 239: the default of the home carousel (cover-carousel.md, item 16).
    include_str!("appearance_carousel_default.sql"),
    // 240: the linking entries (`760` to `787`) of the kept source records
    // (docs/specs/catalog/linking-entries.md, item 11); data only, filled by
    // `linking_entries::backfill`.
    "SELECT 1;",
    // 241: what the notice of a cancelled hold says until it goes (holds.md, item 24).
    include_str!("hold_cancellation_notice.sql"),
    // 242: the messages about and to a patron (patron-messages.md).
    include_str!("patron_messages.sql"),
    // 243: how many characters of a title do not count in order (title-order.md), columns
    // added by `title_order::migrate` when missing, and every title put in order again.
    "SELECT 1;",
    // 244: the reach of a staff account (staff-profiles.md, item 42a).
    include_str!("staff_reach.sql"),
    // 245: the index of the numbers that linking entries give (linking-entries.md, item
    // 13), filled by `links::backfill`.
    include_str!("links.sql"),
    // 246: patrons' requests to erase their data (patron-account.md, items 80 to 83).
    include_str!("erasure_requests.sql"),
    // 247: the reminder of a hold waiting for pickup (hold-reminder.md), one column added by
    // `circulation_columns::add_hold_reminder_column` when missing.
    "SELECT 1;",
    // 248: the messages about a patron's account (account-messages.md), with the columns
    // `circulation_columns::add_account_message_columns` adds when missing.
    include_str!("account_messages.sql"),
    // 249: the name of the form a payment came from (account.md, item 37); the column and
    // its index are added by `accounts::add_send_id`.
    "",
    // 250: the AI Center (assistant.md, item 2.10).
    include_str!("ai_center.sql"),
    // 251: the rules that hide copies from the public, and the views that decide
    // (docs/specs/catalog/opac-visibility.md, items 8 to 17).
    include_str!("opac_rules.sql"),
    // 252: the patron form of the library (patron-form.md), two columns added by
    // `circulation_columns::add_patron_form_columns` when missing.
    "SELECT 1;",
    // 253: the last save of each block, to undo it (undo.md).
    include_str!("last_saves.sql"),
    // 254: the privacy policy (policy-choices.md, item 32); its column is added by
    // `circulation_columns::add_service_columns` when missing.
    include_str!("privacy_policy.sql"),
    // 255: the search-only terms of authorities (authorities.md, items 56 to 64).
    include_str!("authority_search_terms.sql"),
    // 256: each staff account's own navigation (personal-navigation.md, item 8).
    include_str!("staff_navigation.sql"),
    // 257: the AI key of each person (assistant.md, item 2.11).
    include_str!("ai_own_keys.sql"),
    // 258: the opening hours of each branch by weekday (calendar.md, item 15).
    include_str!("opening_hours.sql"),
    // 259: the patron's external identifier (patrons.md, item 47); its column and index are
    // added by `patrons::add_external_id` when missing.
    include_str!("external_id.sql"),
    // 260: the notices of a renewal and of a hold placed (renewal-and-hold-placed-notices.md),
    // with the columns `circulation_columns::add_event_notice_columns` adds when missing:
    // theirs, and those of the printed overdue notices (notices.md, items 33a and 33d).
    include_str!("hold_placed_notices.sql"),
    // 261: the words staff find a patron by (patrons.md, item 52).
    include_str!("patron_names.sql"),
    // 262: the choice of searching the catalog from the barcode box (desk-search.md), a
    // column added by `circulation_columns::add_desk_search_column` when missing.
    "SELECT 1;",
    // 263: where the new Items of a branch start (items.md, item 44).
    include_str!("branch_new_item_places.sql"),
    // 264: the permission to choose the due date of a loan (staff-profiles.md, item 41).
    include_str!("choose_due_date.sql"),
    // 265: the identifiers a library gives or takes from an authority (authorities.md,
    // items 65 to 73).
    include_str!("authority_own_identifiers.sql"),
    // 266: restrictions placed by the staff (suspension.md, items 14 to 21).
    include_str!("manual_restrictions.sql"),
    // 267: the list of servers records are copied from (copy-cataloging.md, section 1).
    include_str!("source_servers.sql"),
    // 268: the register of batches and the merges of records (record-merge.md).
    include_str!("record_merges.sql"),
    // 269: how many days before its end an enrolment is marked (expiry-notices.md, item 11)
    // and the length of the card numbers (patrons.md, item 53), three columns added by
    // `circulation_columns::add_departure_columns` when missing.
    "SELECT 1;",
    // 270: the guarantor's fields copied into a dependent's form (guarantors.md, item 17),
    // one column added by `circulation_columns::add_dependent_column` when missing.
    "SELECT 1;",
    // 271: what a change of category gives the patron (patrons.md, item 58), two columns
    // added by `circulation_columns::add_category_move_columns` when missing.
    "SELECT 1;",
    // 272: the restriction of a patron whose notice failed (notices.md, items 17a to 17e) and
    // the notes patrons write about their loans (loan-notes.md), with the columns
    // `circulation_columns::add_patron_choice_columns` adds when missing: theirs, and in which
    // states a patron moves their hold to another pickup branch (patron-account.md, item 25b).
    concat!(
        include_str!("failed_notice_restrictions.sql"),
        include_str!("loan_notes.sql")
    ),
    // 273: questions about patrons to the assistant (assistant.md, item 2.12).
    include_str!("ai_patrons.sql"),
    // 274: what the library expects of a record, and the records that miss it
    // (docs/specs/catalog/quality-rules.md).
    include_str!("quality_rules.sql"),
    // 275: the inventory sessions at the shelf (inventory.md, section 6).
    include_str!("shelf_inventory.sql"),
    // 276: the age limits of a registration (patrons.md, item 63), two columns added by
    // `circulation_columns::add_age_columns` when missing.
    "SELECT 1;",
    // 277: the name a patron uses in place of the first name (patrons.md, item 68), a column
    // added by `patrons::add_preferred_name`, and whether a search shows both, one added by
    // `circulation_columns::add_first_name_column`, each when missing.
    "SELECT 1;",
    // 278: a patron's second e-mail address (patrons.md, item 75), a column added by
    // `patrons::add_second_email`, and which of the two the notices go to, one added by
    // `circulation_columns::add_notice_email_column`, each when missing.
    "SELECT 1;",
    // 279: what patrons answered to the library's privacy policy, and closing the account of
    // who refused it or asked to be erased and did not change their mind
    // (privacy-policy-consent.md), with the columns `account_closing::add_columns` adds when
    // missing.
    include_str!("policy_answers.sql"),
    // 280: the permission to post manual charges and credits (account.md, item 38).
    include_str!("manual_charges.sql"),
    // 281: the permissions to discount and to refund a charge (account.md, items 45 and 46).
    include_str!("charge_reductions.sql"),
    // 282: whose password the staff set, and whether such a patron has to choose another one
    // (patron-account.md, items 84 to 90): the two columns
    // `staff_set_passwords::add_columns` adds when missing.
    "",
    // 283: the fields the desk form folds (patron-form.md, item 11), a column added by
    // `circulation_columns::add_folded_column` when missing.
    "SELECT 1;",
    // 284: the methods payments are received in (account.md, items 50 to 53); the column of
    // the account lines is added by `patron_payment_methods::add_column`.
    include_str!("patron_payment_methods.sql"),
    // 285: the choice to require a payment method (account.md, item 54), a column added by
    // `circulation_columns::add_payment_method_column`.
    "",
    // 286: why a rule restricted a patron (suspension.md, items 25 to 27), a column added by
    // `restrictions::add_origin` when missing.
    "",
    // 287: the loans by the day they were made, for reports of a period (reports.md, "Loans in
    // a report", item 7).
    "CREATE INDEX IF NOT EXISTS loans_by_issue_day ON loans (substr(issued_at, 1, 10));
     CREATE INDEX IF NOT EXISTS returned_loans_by_issue_day ON returned_loans (substr(issued_at, 1, 10));",
    // 288: what each batch changed in the patrons (patron-batches.md).
    include_str!("patron_batches.sql"),
    // 289: the fields that split the loan counts of the patron record (loan-counts.md, item
    // 5), the column `circulation_columns::add_loan_counts_column` adds when missing.
    "",
    // 290: the loan, enrolment and hold choices that `elzevir.toml` could already set
    // (policy-choices.md, items 29 and 31), columns added by
    // `circulation_columns::add_loan_columns`, `circulation_columns::add_hold_columns`.
    "",
    // 291: whether the OPAC says how many copies of a title are on the way (orders.md, item
    // 24a), a column added by `on_the_way::add_choice` when missing.
    "SELECT 1;",
    // 292: the rows of the block matrix (desk-exceptions.md, items 21 to 31), columns added by
    // `circulation_columns::add_checkout_block_columns`,
    // `circulation_columns::add_checkin_block_columns`,
    // `circulation_columns::add_patron_block_columns`,
    // `circulation_columns::add_auto_return_column`.
    "",
    // 293: the hold of who suggested a purchase (suggestions.md, item 24a): the choice's
    // column and what the notice says of it, both added when missing by
    // `circulation_columns::add_suggester_hold_column` and
    // `suggestion_decisions::add_hold_column`.
    "SELECT 1;",
    // 294: what arrived of what a staff member ordered (noticeboard.md, item 10).
    include_str!("order_arrivals.sql"),
    // 295: how the patrons of a category renew their own enrolment (self-renewal.md, item
    // 1), columns added by `self_renewal::add_columns` when missing.
    "SELECT 1;",
    // 296: records with a number in common that are not one (record-merge.md, item 46).
    include_str!("records_apart.sql"),
    // 297: the batches that change one property in many records (record-batches.md).
    include_str!("record_batches.sql"),
    // 298: what patrons say they already returned (return-claims.md), and its two choices,
    // columns added by `circulation_columns::add_return_claim_columns` when missing.
    include_str!("return_claims.sql"),
    // 299: the login of the servers records are copied from (copy-cataloging.md, item 10).
    include_str!("source_server_logins.sql"),
    // 300: what undoes a merge of authorities (authority-merge.md, item 56).
    include_str!("authority_merge_undo.sql"),
    // 301: the donors (gifts.md, items 1 to 14).
    include_str!("donors.sql"),
    // 302: the ages of the patron categories (category-ages.md, item 1), columns and index
    // added by `category_ages::add_columns` when missing.
    "SELECT 1;",
    // 303: the choices about the patron's account in the OPAC (policy-choices.md, item 36).
    include_str!("opac_account_settings.sql"),
    // 304: the choices about the money of a lost Item and about credits (lost-items.md, items 4
    // and 16; account.md, item 40), columns added by
    // `circulation_columns::add_lost_item_columns`,
    // `circulation_columns::add_auto_credits_column`.
    "",
    // 305: the channel each hold was placed through (holds.md, item 7), two columns and an
    // index that `hold_channel::migrate` adds when missing.
    "SELECT 1;",
    // 306: whether who grew past the ages of their category goes to the next one by itself
    // (category-ages.md, item 16), a column added by
    // `circulation_columns::add_age_move_column` when missing.
    "SELECT 1;",
    // 307: what enters without a purchase, and how the library came to have an Item
    // (gifts.md, items 17 to 26).
    include_str!("gifts.sql"),
    // 308: the history of the tasks the server runs by itself (tasks.md, items 5 to 12).
    include_str!("task_runs.sql"),
    // 309: the lost Items, few among many, so the count of overdue loans takes theirs off
    // without looking up the Item of each loan (docs/performance/t-med-05-volume.md).
    "CREATE INDEX IF NOT EXISTS items_lost ON items (id) WHERE lost <> 0;",
    // 310: the second copy of a title, holds filled at check-in and what may be held
    // (desk-exceptions.md, item 33; holds.md, items 6a and 14a), columns added by
    // `circulation_columns::add_several_copies_column`,
    // `circulation_columns::add_fill_holds_column`,
    // `circulation_columns::add_hold_subject_columns`.
    "",
    // 311: the choices about staff accounts (policy-choices.md, item 42).
    include_str!("staff_settings.sql"),
    // 312: the message to who renewed their own enrolment (self-renewal.md, item 13).
    include_str!("enrolment_renewed_notice.sql"),
    // 313: the languages of the OPAC and where it shows the choice (language.md, item 15),
    // columns added by `appearance::add_language_columns` when missing.
    "SELECT 1;",
    // 314: the permission of the tasks (tasks.md, item 20), to who has the installation's.
    include_str!("task_permission.sql"),
    // 315: the term, the warning and the keeping of claims (return-claims.md), columns added
    // by `circulation_columns::add_return_claim_days_columns` when missing.
    "SELECT 1;",
    // 316: the batches that apply call numbers to many Items (call-number.md, section 43).
    include_str!("call_batches.sql"),
    // 317: the choices about closed days, overdue restrictions, renewals and withdrawing
    // (policy-choices.md, items 43 to 46), columns added by
    // `circulation_columns::add_hold_closed_days_columns`,
    // `circulation_columns::add_overdue_ends_columns`,
    // `circulation_columns::add_renew_with_copies_columns`,
    // `circulation_columns::add_block_withdrawing_columns`.
    "",
    // 318: how the servers records are copied from have been answering (copy-cataloging.md,
    // items 17 to 21).
    include_str!("source_server_health.sql"),
    // 319: what the contents say in other languages (language.md, item 16).
    include_str!("content_translations.sql"),
    // 320: templates of changes, and batches whose images can go (record-batches.md, items 42
    // to 50); `record_batches.emptied_at` is added by `change_templates::add_column`.
    include_str!("change_templates.sql"),
    // 321: the call numbers the library keeps as they are (call-number.md, section 44).
    include_str!("kept_numbers.sql"),
    // 322: the enrolment fee (enrolment-fee.md, items 6 and 9): whether a change of category
    // charges it, and the debit a change of many patrons posted, columns added by
    // `circulation_columns::add_enrolment_fee_column` and `patron_batches::add_fee_column`
    // when missing.
    "SELECT 1;",
    // 323: the lost status of an Item whose loss is paid or written off (lost-items.md),
    // columns added by `circulation_columns::add_settled_loss_columns` when missing.
    "SELECT 1;",
    // 324: the subscriptions changed at once, and their domain in the register of batches
    // (subscription-batches.md, item 11).
    include_str!("subscription_batches.sql"),
    // 325: the choices about held Items, sign-ins, long overdues and scanned barcodes
    // (policy-choices.md, items 47 to 49; account.md, item 25a), columns added by
    // `circulation_columns::add_held_items_columns`,
    // `circulation_columns::add_sign_in_columns`,
    // `circulation_columns::add_long_overdue_column`,
    // `circulation_columns::add_barcode_filter_column`.
    "",
    // 326: the changes refused by a full write queue, by day (system-health.md, item 14).
    include_str!("write_refusals.sql"),
    // 327: the language of each patron's notices, a column that
    // `notice_languages::add_patron_column` adds when missing, and the library's texts of the
    // notices in other languages (notice-language.md, item 6).
    include_str!("notice_languages.sql"),
    // 328: the number of each import of records, and what it did to the catalog
    // (undoing-an-import.md, items 1 to 13).
    include_str!("import_register.sql"),
    // 329: an Item not found when its hold is pulled (holds-to-pull.md), columns added by
    // `circulation_columns::add_pull_loss_columns` when missing.
    "SELECT 1;",
    // 330: which of them may be on the library's own network (copy-cataloging.md, item 22).
    include_str!("source_server_own_network.sql"),
    // 331: the spine labels to replace after a batch (call-number.md, section 46).
    include_str!("spine_labels.sql"),
    // 332: what a circulation policy says of its lost Items (lost-items.md, item 4a).
    "CREATE TABLE IF NOT EXISTS policy_loss_charges (
         policy_id           INTEGER PRIMARY KEY
             REFERENCES circulation_policies (id) ON DELETE CASCADE,
         default_price_cents INTEGER CHECK (default_price_cents > 0),
         fee_note            TEXT CHECK (length(fee_note) BETWEEN 1 AND 255),
         CHECK (default_price_cents IS NOT NULL OR fee_note IS NOT NULL)
     ) STRICT;",
    // 333: the "not for loan" status an Item gets at the desk (lost-items.md, item 2a).
    include_str!("desk_status_rules.sql"),
    // 334: the pickup branch a hold starts with (policy-choices.md, item 50), added by
    // `circulation_columns::add_default_pickup_column`.
    "",
    // 335: how dates, times and amounts are written (written-forms.md, item 6), columns that
    // `appearance::add_form_columns` adds when missing.
    "SELECT 1;",
    // 336: how each staff account likes its interface (account-preferences.md, item 3).
    include_str!("staff_preferences.sql"),
    // 337: the statements that a patron owes nothing (discharge.md), and the columns of
    // their choices, added by `circulation_columns::add_discharge_columns` when missing.
    include_str!("discharges.sql"),
    // 338: each renewal of a loan (renewal.md, item 6c), filled in by `loan_renewals::migrate`.
    include_str!("loan_renewals.sql"),
    // 339: the days of a hold (holds.md, items 3b and 9a), columns added by
    // `circulation_columns::add_hold_end_columns`,
    // `circulation_columns::add_later_hold_columns`.
    "",
    // 340: what each version of this installation had (what-changed.md, items 1 to 5).
    include_str!("what_changed.sql"),
    // 341: the declared notation system of an author table version (call-number.md,
    // section 20), a column added by `author_tables::add_system_column` when missing.
    "SELECT 1;",
    // 342: the sets offered for harvest and what is in each (oai-pmh.md, items 11 to 11h).
    include_str!("oai_sets.sql"),
    // 343: what the public searched for and did not find, by day
    // (searches-without-result.md, item 8).
    include_str!("missed_searches.sql"),
    // 344: the choices about an ended enrolment and about renewals (policy-choices.md, items 53
    // to 55), columns added by `circulation_columns::add_expired_patron_columns`,
    // `circulation_columns::add_staff_set_automatic_column`,
    // `circulation_columns::add_renew_when_paid_column`.
    "",
    // 345: what each account saw of it (what-changed.md, items 12 and 13).
    include_str!("changes_seen.sql"),
    // 346: how each staff account sees each list (account-preferences.md, item 20).
    include_str!("staff_list_views.sql"),
    // 347: the desk exceptions and the sign-ins to the OPAC as rows (reports.md, "Desk
    // exceptions and OPAC sign-ins in a report"), the first filled in by
    // `desk_exceptions::migrate`.
    include_str!("desk_counts.sql"),
    // 348: the terms marked as noise (searches-without-result.md, item 17).
    include_str!("missed_search_noise.sql"),
    // 349: the reports of the institution and their groups (reports.md, "Reports of the
    // institution"), whose definitions `reports::library::institution::migrate` rebuilds.
    include_str!("report_groups.sql"),
    // 350: the column models of the baskets' spreadsheets (order-sheets.md, item 8).
    include_str!("order_sheets.sql"),
    // 351: where a hold is picked up and its note (policy-choices.md, items 56 and 57), columns
    // added by `shelf_pickup::add_columns`, `circulation_columns::add_hold_note_columns`.
    "",
    // 352: the statuses whose Items fill no hold (holds.md, item 13).
    include_str!("statuses_without_holds.sql"),
    // 353: what the library says to who found nothing, and for how many days it keeps those
    // searches (searches-without-result.md, items 19 and 23), a column added by
    // `missed_searches::add_days_column` when missing.
    include_str!("no_results_blocks.sql"),
    // 354: the language and the sound of each staff account (account-preferences.md, items 25
    // to 30), columns that `staff_preferences::add_language_and_sound` adds when missing.
    "SELECT 1;",
    // 355: the place of the blocks of the closed OPAC, and whether it is closed
    // (maintenance.md, items 1 and 3), a column added by
    // `circulation_columns::add_maintenance_column`.
    include_str!("maintenance_blocks.sql"),
    // 356: where an Item is kept once it passes the desk (lost-items.md, item 2b).
    include_str!("shelf_rules.sql"),
    // 357: whether a hold filled at a terminal waits for the staff (policy-choices.md, item 59),
    // added by `circulation_columns::add_terminal_holds_column`.
    "",
    // 358: what an Item has when its loan is not renewed (renewal.md, item 9b).
    include_str!("items_without_renewal.sql"),
    // 359: the results of reports that are kept (reports.md, "Kept results"); the choices of
    // their validity are columns `circulation_columns::add_kept_report_columns` adds.
    include_str!("kept_reports.sql"),
    // 360: the reports on the manager's page (reports.md, "Manager's page", item 4).
    "CREATE TABLE IF NOT EXISTS report_pins (
         report_id INTEGER PRIMARY KEY,
         revision INTEGER NOT NULL,
         FOREIGN KEY (report_id,revision) REFERENCES report_revisions(report_id,revision) ON DELETE CASCADE
     ) STRICT;",
    // 361: the permission to see the patrons of other branches (staff-profiles.md, item 42b).
    include_str!("other_branch_patrons.sql"),
    // 362: whether accounts start with the sounds of the desk (policy-choices.md, item 61), a
    // column added by `circulation_columns::add_desk_sounds_column` when missing.
    "SELECT 1;",
    // 363: the choices about holds at the desk (policy-choices.md, items 62 to 64), columns added
    // by `circulation_columns::add_hold_override_column`,
    // `circulation_columns::add_pass_on_columns`, `circulation_columns::add_print_slip_column`.
    "",
    // 364: which modules the library switched (docs/specs/operations/modules.md, item 21),
    // and what the public sees with the repository off.
    include_str!("module_settings.sql"),
    // 365: the Works with no Instance, in an index of their own (moving.md, item 28).
    include_str!("lone_works.sql"),
    // 366: the reports that answer by address (reports.md, "Reports by address").
    include_str!("report_addresses.sql"),
    // 367: the choice of sending the Items to who harvests (oai-pmh.md, items 15a and 15b),
    // a column and a trigger added by `harvest_items::migrate` when missing.
    "",
    // 368: the documents of a purchase (purchase-documents.md).
    include_str!("purchase_files.sql"),
    // 369: what the library tells search engines (found-by-search-engines.md, item 12),
    // columns that `appearance::add_discovery_columns` adds when missing.
    "SELECT 1;",
    // 370: holds on several titles or Items in one step (policy-choices.md, items 65 and 66),
    // columns added by `circulation_columns::add_several_titles_column`,
    // `circulation_columns::add_several_items_column`.
    "",
    // 371: the first day of the week (policy-choices.md, item 67), columns added by
    // `circulation_columns::add_first_weekday_columns` when missing.
    "SELECT 1;",
    // 372: the reports on a schedule and their results (reports.md, "Reports on a schedule").
    include_str!("report_schedules.sql"),
    // 373: what the desks did while the server was out (circulation/offline.md, item 17).
    include_str!("offline_lines.sql"),
    // 374: the mistakes the public reports in the records (record-reports.md); who may
    // report is a column that `record_reports::add_choice` adds when missing.
    include_str!("record_reports.sql"),
    // 375: the library's own fields on baskets and invoices (purchase-fields.md).
    include_str!("purchase_fields.sql"),
    // 376: the fields of an Item a limited account changes (policy-choices.md, item 68), a
    // column added by `circulation_columns::add_limited_item_fields_column`.
    "",
    // 377: what was confirmed to be written at once from a staged set (import-recipe.md,
    // "Confirming everything at once").
    include_str!("recipe_confirmations.sql"),
    // 378: who gets the results of a schedule (reports.md, "Delivery of a report").
    include_str!("report_deliveries.sql"),
    // 379: whether the catalog shows only the Items of the session's branch
    // (policy-choices.md, item 69), columns added by
    // `circulation_columns::add_own_branch_items_columns` when missing.
    "SELECT 1;",
    // 380: the network of each branch and where a staff session starts (staff-profiles.md, items
    // 57 to 60), the choices as columns `circulation_columns::add_session_branch_columns` adds.
    include_str!("branch_work_networks.sql"),
    // 381: the last discovery of servers to copy records from (copy-cataloging.md, item 41).
    include_str!("server_discovery.sql"),
    // 382: whether the OPAC has the page of the most used titles (showcases-of-use.md, item
    // 5), a column that `popular::add_choice` adds when missing.
    "SELECT 1;",
    // 383: the choices about the fees of holds (policy-choices.md, item 71), columns added by
    // `circulation_columns::add_hold_fee_columns`.
    "",
    // 384: which screens of rules open at the branch of the session (staff-profiles.md, item
    // 61), columns added by `circulation_columns::add_opening_branch_columns`.
    "",
    // 385: whether the search of patrons suggests while someone types (policy-choices.md,
    // item 73), a column added by `circulation_columns::add_patron_suggestions_column` when
    // missing.
    "SELECT 1;",
    // 386: the holds for each Item above which a queue is long (policy-choices.md, item 74), a
    // column added by `circulation_columns::add_holds_per_item_column`.
    "",
    // 387: the permission of the offline desks (circulation/offline.md, item 28); their two
    // choices are columns that `circulation_columns::add_offline_columns` adds when missing.
    include_str!("offline_module.sql"),
    // 388: the next shelf and how far it goes (next-shelf.md, item 1), a column that
    // `next_shelf::add_choice` adds when missing.
    "SELECT 1;",
    // 389: the choices about the fees of loans (policy-choices.md, item 79), columns added by
    // `circulation_columns::add_rental_fee_columns`.
    "",
    // 390: what on-site loans count for and become (policy-choices.md, items 77 and 78),
    // columns added by `circulation_columns::add_on_site_loans_columns`.
    "",
    // 391: what an account of some branches does not do for the others (staff-profiles.md, item
    // 42d), columns added by `circulation_columns::add_own_branch_columns`.
    "",
    // 392: the ways to the full text (full-text.md, item 10), columns that
    // `full_text::add_columns_of_full_text` adds when missing.
    "SELECT 1;",
    // 393: the cash registers and their sessions (circulation/cash-register.md, items 1 to 27);
    // which payment methods are cash is a column that `cash::add_columns` adds when missing.
    include_str!("cash_registers.sql"),
    // 394: who uses the library on site and the box kept (policy-choices.md, items 81 and
    // 82), columns added by `circulation_columns::add_on_site_use_columns`.
    "",
    // 395: whether anyone reads the catalog and whether patrons have accounts
    // (docs/specs/opac/closed-catalog.md, items 1 and 9), columns added by
    // `circulation_columns::add_closed_catalog_columns`.
    "",
    // 396: whether the Items of a branch are changed only by who works there (staff-profiles.md,
    // item 42e), a column added by `circulation_columns::add_kept_items_column`.
    "",
    // 397: what the desk does with a Work for older people (policy-choices.md, item
    // 85), a column added by `circulation_columns::add_younger_than_audience_column`.
    "",
    // 398: the permissions of the cash register (circulation/cash-register.md, item 32); its two
    // choices are columns that `circulation_columns::add_cash_columns` adds when missing.
    include_str!("cash_module.sql"),
    // 399: whether patrons renew and place holds from the OPAC
    // (docs/specs/opac/patron-account.md, items 20a and 23d), columns added by
    // `circulation_columns::add_account_services_columns`.
    "",
    // 400: the question of a title the patron had before (policy-choices.md, items 89 and
    // 90), columns added by `circulation_columns::add_previous_loan_columns`.
    "",
    // 401: the other catalogs a record leads to (title-elsewhere.md, item 5), a column that
    // `elsewhere::add_column` adds when missing.
    "SELECT 1;",
    // 402: the self-check terminals and who keeps them (circulation/sip2.md, items 35 to 39).
    include_str!("sip_terminals.sql"),
    // 403: the numbers of the receipts (circulation/receipts.md, section 2); the column of the
    // number and the three choices are added when missing.
    include_str!("receipt_numbers.sql"),
    // 404: who of the staff reported a mistake, and whether the cataloger was told of it
    // (record-reports.md, items 22 and 25), columns that
    // `record_reports::add_staff_columns` adds when missing.
    "SELECT 1;",
    // 405: whose rules decide a loan (policy-choices.md, item 94), columns added by
    // `circulation_columns::add_loan_branch_columns`.
    "",
    // 406: what patrons type to sign in on the OPAC (docs/specs/opac/patron-account.md, item
    // 5a), a column added by `circulation_columns::add_sign_in_with_column`.
    "",
    // 407: the problems the public reports in the pages (page-problems.md); who may report is
    // a column that `page_problems::add_choice` adds when missing.
    include_str!("page_problems.sql"),
    // 408: the courses, their periods and what each changes about an Item
    // (circulation/course-reserves.md, section 1).
    include_str!("course_rules.sql"),
    // 409: whose rules decide a hold (policy-choices.md, item 96), a column added by
    // `circulation_columns::add_hold_branch_column`.
    "",
    // 410: the request of several holds, any of which meets it (any-edition.md, item 3); the
    // request of each hold is a column that `hold_requests::add_column` adds when missing.
    include_str!("hold_requests.sql"),
    // 411: what the library chooses for its terminals (circulation/sip2.md, items 44 to 48),
    // columns added by `circulation_columns::add_terminal_columns`.
    "",
    // 412: the virtual card (docs/specs/opac/virtual-card.md) and what the loans would have
    // cost (patron-account.md, item 72a), columns added by
    // `circulation_columns::add_card_and_savings_columns`.
    "",
    // 413: what a course says of each period, and who works with it (same file, section 2); the
    // columns of the periods are added by `courses::add_columns` when missing.
    include_str!("course_module.sql"),
    // 414: where an Item is returned and where it goes then (policy-choices.md, item 99),
    // columns added by `circulation_columns::add_return_branch_columns`.
    "",
    // 415: whether a patron may hold any edition of a Work and whether each is charged
    // (any-edition.md, items 1 and 5b), columns that
    // `circulation_columns::add_any_edition_column` adds when missing.
    "SELECT 1;",
    // 416: whether patrons say where they pick a hold up (docs/specs/circulation/holds.md, item
    // 5a), a column added by `circulation_columns::add_pickup_choice_column`.
    "",
    // 417: the bins of the sorters (circulation/sip2.md, items 49 to 52).
    include_str!("sort_bins.sql"),
    // 418: the pages only for who signed in (docs/specs/opac/restricted-pages.md, item 1), a
    // column added by `contents::add_restricted_column`.
    "",
    // 419: the reading lists of the courses (docs/specs/circulation/course-reserves.md, item 25);
    // who sees them is two columns that `circulation_columns::add_reading_list_columns` adds
    // when missing.
    include_str!("reading_lists.sql"),
    // 420: whose rules charge a lost Item and give the charge back (policy-choices.md, item
    // 102), columns added by `circulation_columns::add_loss_branch_columns`.
    "",
    // 421: the cancelled and wrong ISBNs and ISSNs of the stored source records, as statements
    // (cancelled-numbers.md, item 4), by `backfill_from_source`.
    "SELECT 1;",
    // 422: the computers of the library that read them without signing in (item 9 of the
    // same), a column added by `circulation_columns::add_library_networks_column`.
    "",
    // 423: the branch a renewal is counted for (policy-choices.md, item 104), columns added by
    // `loan_renewals::add_counted_branch`.
    "",
    // 424: whether the OPAC lists a visitor's searches (own-searches.md, item 1), a column
    // that `catalog_settings::add_own_searches` adds when missing.
    "SELECT 1;",
    // 425: whether patrons choose a new password from an e-mailed link and share their lists
    // (docs/specs/operations/policy-choices.md, item 105), columns added by
    // `circulation_columns::add_password_reset_columns`.
    "",
    // 426: the end of a period (circulation/course-reserves.md, item 26), columns added by
    // `circulation_columns::add_course_end_columns`.
    "",
    // 427: whether holds go between branches kept apart (policy-choices.md, item 107), a column
    // added by `circulation_columns::add_other_branch_holds_column`.
    "",
    // 428: whether people create their own accounts, with the e-mail verified first, and how
    // long they may wait (item 90 of the same), columns added by
    // `circulation_columns::add_self_registration_columns`.
    "",
    // 429: the fields each staff account last searched by (advanced-search.md, item 64).
    include_str!("staff_search_combinations.sql"),
    // 430: the exceptions of a choice by branch or patron category (policy-choices.md, item 109).
    include_str!("policy_exceptions.sql"),
    // 431: the patron category who enrols on the OPAC waits in and the branches they may
    // choose (docs/specs/opac/patron-account.md, item 35), columns added by
    // `self_registration::add_mark_columns`.
    "",
    // 432: the searches patrons keep on their accounts (own-searches.md, section 1a).
    include_str!("kept_searches.sql"),
    // 433: the partner libraries (circulation/interlibrary-loan.md, section 2).
    include_str!("interlibrary.sql"),
    // 434: what of a patron the staff see (docs/specs/operations/policy-choices.md, item 114),
    // columns added by `circulation_columns::add_patron_sight_columns`.
    "",
    // 435: the branch that pulls for each hold (holds-to-pull.md, items 16 to 20); the choice
    // is a column that `circulation_columns::add_pull_by_column` adds when missing.
    include_str!("hold_designations.sql"),
    // 436: the requests between libraries (circulation/interlibrary-loan.md, section 3).
    include_str!("interlibrary_requests.sql"),
    // 437: who returned each Item last (docs/specs/circulation/lgpd.md, items 56 to 60); the
    // choices are columns added by `circulation_columns::add_last_borrowers_columns`.
    include_str!("last_borrowers.sql"),
    // 438: the order in which the branches are asked for the copy of a hold (holds-to-pull.md,
    // items 21 to 23); its two choices are columns that
    // `circulation_columns::add_pull_order_columns` adds when missing.
    "CREATE TABLE IF NOT EXISTS hold_pull_order (
         branch_id INTEGER PRIMARY KEY REFERENCES branches (id) ON DELETE CASCADE,
         place INTEGER NOT NULL
     ) STRICT;",
    // 439: what counts as a patron being active and the day kept
    // (docs/specs/circulation/lgpd.md, items 61 to 65), columns added by
    // `circulation_columns::add_patron_activity_columns`.
    "",
    // 440: the Items a branch did not find on its shelves (holds-to-pull.md, items 24 to 28).
    include_str!("items_not_found.sql"),
    // 441: the order a search starts in (docs/specs/catalog/advanced-search.md, item 10a),
    // columns added by `circulation_columns::add_search_order_columns`.
    "",
    // 442: what leaves a branch for another together (transfers.md, items 18 to 24).
    include_str!("shipments.sql"),
    // 443: the order of a host's parts (docs/specs/catalog/parts-and-host.md, item 20a), a
    // column added by `circulation_columns::add_part_order_column`.
    "",
    // 444: the book of a partner that arrived (circulation/interlibrary-loan.md, section 4).
    include_str!("interlibrary_arrivals.sql"),
    // 445: the days a transfer travels before it is late (policy-choices.md, item 121), a column
    // added by `circulation_columns::add_late_transfer_column`.
    "",
    // 446: the code the library signs its records with
    // (docs/specs/catalog/authority-export.md, item 4a), a column added by
    // `circulation_columns::add_organization_code_column`.
    "",
    // 447: the statuses whose Items are read at the library (search-and-record.md, item 4a).
    include_str!("statuses_read_here.sql"),
    // 448: what others suggested, and suggestions without an account
    // (docs/specs/operations/policy-choices.md, item 123), two columns added by
    // `circulation_columns::add_suggestion_choice_columns`.
    "",
    // 449: our books that go to a partner (circulation/interlibrary-loan.md, section 5), with
    // a column added by `circulation_columns::add_borrow_days_column`.
    include_str!("interlibrary_sendings.sql"),
    // 450: the groups of branches (docs/specs/operations/branch-groups.md).
    include_str!("branch_groups.sql"),
    // 451: telling the library of each new suggestion (suggestions.md, item 24b), with two
    // columns added by `circulation_columns::add_suggestion_mail_columns`.
    include_str!("suggestion_mails.sql"),
    // 452: the rules of the patrons' purchase suggestions (suggestions.md, items 4 to 5),
    // columns added by `circulation_columns::add_suggestion_rule_columns`.
    "",
    // 453: the texts of notices of a branch (docs/specs/circulation/notices.md, item 56).
    include_str!("branch_notice_texts.sql"),
    // 454: the branch an overdue notice is of, and where the texts of the notices open; the
    // columns are added by `circulation_columns::add_notice_branch_columns`.
    "",
    // 455: what patrons ask of other libraries on the OPAC (circulation/interlibrary-loan.md,
    // section 6): columns added by `circulation_columns::add_portal_request_columns`.
    "",
    // 456: the library's choices about the technical services (policy-choices.md, item 129).
    include_str!("technical_settings.sql"),
    // 457: which branch stands for an Item in the OPAC and in the searches; the columns and a
    // trigger are added by `circulation_columns::add_item_place_columns`.
    "",
    // 458: the choices about serials (policy-choices.md, item 130), columns added by
    // `circulation_columns::add_serial_choice_columns`.
    "",
    // 459: the notices of a request between libraries (circulation/interlibrary-loan.md,
    // section 7), with columns added by `circulation_columns::add_request_notice_columns`.
    include_str!("request_notices.sql"),
    // 460: where a search looks; the columns are added by
    // `circulation_columns::add_search_place_columns`.
    "",
    // 461: the choices about the printed order (policy-choices.md, item 132), columns added by
    // `circulation_columns::add_printing_choice_columns`.
    "",
    // 462: the branches in the OPAC; the columns and the table are added by
    // `circulation_columns::add_branch_page_columns`.
    "",
    // 463: how each partner was asked and the number it gave (circulation/interlibrary-loan.md,
    // section 8), columns added by `interlibrary::columns`.
    "",
    // 464: the profiles of a kind of library applied here (library-profiles.md, item 15).
    include_str!("library_profiles.sql"),
    // 465: what the staff of a group of branches see and change together; the columns are
    // added by `circulation_columns::add_group_staff_columns`.
    "",
    // 466: the terms to accept and what a request costs (circulation/interlibrary-loan.md,
    // section 9), with columns added by `interlibrary::columns`.
    include_str!("interlibrary_terms.sql"),
    // 467: the copies of an order line shared out among branches
    // (docs/specs/acquisitions/orders.md, item 18a).
    include_str!("order_line_branches.sql"),
    // 468: the branch the list of results says of the copies available, and whether an Item
    // whose waiting hold is cancelled is sent at once; the columns are added by
    // `circulation_columns::add_results_and_sending_columns`.
    "",
    // 469: what a desk exception renews past; the columns are added by
    // `circulation_columns::add_renewal_exception_columns`.
    "",
    // 470: the library's own names for where a request is, and the address of a branch for
    // the messages about requests (circulation/interlibrary-loan.md, section 12), columns
    // added by `interlibrary::columns`.
    "",
    // 471: the copy of a patron's notices to their guarantors; the columns are added by
    // `circulation_columns::add_guarantor_copy_columns`.
    "",
    // 472: batches of requests between libraries (section 13 of the same); the batch of a
    // request is added by `interlibrary::columns`.
    include_str!("interlibrary_batches.sql"),
    // 473: what a return tells of the patron; the columns are added by
    // `circulation_columns::add_checkin_told_columns`.
    "",
    // 474: who hears of the registrations on the OPAC (patron-account.md, items 37a and 40e),
    // with columns added by `circulation_columns::add_registration_mail_columns`.
    include_str!("registration_mails.sql"),
    // 475: the parts of an Item (check-in.md, item 34), from the source records by
    // `catalog::backfill_item_notes`, and whether the desk checks them, a column added by
    // `circulation_columns::add_confirm_parts_column`.
    "",
    // 476: what the OPAC leaves out of a record and who sees the hidden ones
    // (docs/specs/catalog/opac-visibility.md, items 30 and 31); the columns are added by
    // `circulation_columns::add_hidden_from_public_columns`.
    "",
    // 477: what the library asks of who catalogs (docs/specs/catalog/quality-rules.md, items
    // 34 to 40); the columns are added by `catalog_columns::add_cataloging_choice_columns`.
    "",
    // 478: the fields the copy of a subscription leaves empty (docs/specs/serials/
    // subscriptions.md, item 23.11), a column added by
    // `circulation_columns::add_subscription_copy_column`.
    "",
    // 479: the field of the files with the content warnings and the address of the help for
    // the fields of the forms (docs/specs/catalog/editing.md, items 69 and 70), columns added
    // by `catalog_columns::add_catalog_form_columns`.
    "",
    // 480: the broader and narrower terms of an authority, with whether their tree shows and
    // whether a search follows the links (docs/specs/catalog/authorities.md, items 74 to
    // 80), made by `catalog_columns::add_authority_relation_columns`.
    "",
    // 481: the uses an authority record says its heading is for, what it says of a person or
    // an organization, and the three choices about them. The columns are added in code when
    // missing; the table is made by the same step.
    "",
    // 482: whether an open record of the catalog leads to the next result, and how many of the
    // last patrons opened a session goes back to; columns added in code when missing.
    "",
    // 483: which fields an import that replaces a record keeps, fills, adds to or never
    // empties; columns added in code when missing.
    "",
    // 484: the systems of the partner libraries (section 15 of interlibrary-loan.md), with the
    // number each request went by, `interlibrary::columns`.
    include_str!("partner_systems.sql"),
    // 485: what the partner libraries say by their systems (section 16).
    include_str!("interlibrary_messages.sql"),
    // 486: the number of each active hold from Koha (koha-circulation.md, item 5).
    include_str!("koha_active_hold_keys.sql"),
    // 487: the branches where no hold is picked up (docs/specs/circulation/holds.md, item 5b),
    // none at first.
    include_str!("hold_pickup_mark.sql"),
    // 488: the kinds of debt that do not count to the limit of loans (docs/specs/circulation/
    // account.md, item 8a); columns added in code when missing.
    "",
    // 489: the hosts and parts linked again by the rules of today, `host_links`.
    "",
    // 490: the staff accounts marked as emergency access (staff-profiles.md, items 62 to 67).
    include_str!("emergency_staff.sql"),
    // 491: the electronic resources, and the column of their choice, `online_collection`.
    include_str!("online_collection.sql"),
    // 492: what the last count of a kit missed of its pieces (kits.md, item 6).
    include_str!("missing_pieces.sql"),
    // 493: the desks inside each branch (branch-desks.md, items 1 and 9).
    include_str!("branch_desks.sql"),
    // 494: the repositories harvested by OAI-PMH (oai-harvesting.md, section 3), none at first.
    include_str!("harvest_sources.sql"),
    // 495: the permission of the recalls (recall.md, item 24); the request of a hold and the
    // choice of who goes first are columns added in code when missing.
    include_str!("recalls.sql"),
    // 496: the lists of titles of the packages.
    include_str!("online_titles.sql"),
    // 497: the daily harvest and the repositories of authorities (oai-harvesting.md, sections
    // 4 and 5); columns added in code when missing.
    "",
    // 498: whom a package is for, and what the search was told can be read.
    include_str!("online_access.sql"),
    // 499: everyone starts with the message of a loan asked back (recall.md, item 29).
    include_str!("recall_notices.sql"),
    // 500: the record templates (record-templates.md, section 2), none at first.
    include_str!("form_templates.sql"),
    // 501: how a loan by the hour meets the closing time (due-date.md, items 5 to 7a), added by
    // `circulation_columns::add_opening_hours_column`.
    "",
    // 502: the providers of the institution's sign-in (institutional-login.md, section 1).
    include_str!("sign_in_providers.sql"),
    // 503: the documents of an agreement, beside those of a purchase.
    include_str!("agreement_files.sql"),
    // 504: how much the titles of each platform were used, by month.
    include_str!("online_usage.sql"),
    // 505: what was paid for each package of electronic resources.
    include_str!("online_costs.sql"),
    // 506: what was chosen for the form of a record (record-templates.md, item 1c).
    include_str!("form_choices.sql"),
    // 507: the bookings and what may be booked (bookings.md).
    include_str!("bookings.sql"),
    // 508: the staff by the institution's sign-in (institutional-login.md, section 4).
    include_str!("staff_links.sql"),
    // 509: the packages whose titles without a record show in the public search.
    include_str!("online_shown.sql"),
    // 510: what a field starts with, and which rules only templates ask for
    // (record-templates.md, items 9a and 18), added by `form_templates::add_columns`.
    "",
    // 511: the captions and transcripts of the recordings of a deposit.
    include_str!("repo_file_texts.sql"),
    // 512: the patrons by it (the same, section 5).
    include_str!("patron_links.sql"),
    // 513: the volume of each Item (volume-holds.md, item 1); the volume of a hold and the choice
    // of taking them are columns added in code when missing.
    include_str!("volume_holds.sql"),
    // 514: the library's own style for the public pages.
    include_str!("library_style.sql"),
    // 515: whether it is the only one accepted, for the staff and the patrons apart (the same,
    // item 33), columns added by `circulation_columns::add_institution_only_columns`.
    "",
    // 516: what the messages about a booking say (bookings.md, item 27), and the numbers of
    // those that came from Koha.
    include_str!("booking_notices.sql"),
    // 517: what a provider does with who has no record, and what it brings of who has one (the
    // same, section 7), columns added by `patron_links::add_newcomer_columns`.
    "",
    // 518: the lists of values of the record templates, and where the value of a field comes
    // from, added by `form_templates::add_source_columns`.
    include_str!("value_lists.sql"),
    // 519: the Items kept in a kit (kits.md, items 14 to 22).
    include_str!("kit_items.sql"),
    // 520: the second factor of the staff (second-factor.md), and two columns added by
    // `circulation_columns::add_second_factor_columns`.
    include_str!("second_factor.sql"),
    // 521: the categories of an additional patron field, several in place of one, and the
    // template of the desk form; the column of the one goes in `patron_template::migrate`.
    include_str!("patron_template.sql"),
    // 522: the accounts of other systems, their keys and their calls (staff-api.md), and a
    // column added by `system_accounts::add_columns`.
    include_str!("system_accounts.sql"),
    // 523: what other systems asked to write, for a day (the same, item 15).
    include_str!("system_requests.sql"),
    // 524: the stations where patrons serve themselves, and the choice of who borrows on a
    // device of their own (self-service.md, items 2 to 5 and 19).
    include_str!("self_service.sql"),
    // 525: the format of the values of an additional patron field, columns added by
    // `patron_fields::add_format_columns`.
    "",
    // 526: until when a deposit does not reach the public, and its licence
    // (academic-output.md, sections 2 and 3), a column added by `repository::add_licence`.
    include_str!("repository/embargo.sql"),
    // 527: what an additional patron field of sensitive data is needed for, a column added by
    // `patron_fields::add_purpose_column`.
    "",
    // 528: what the library sells, and account lines with no patron (sales.md, items 2 to 21).
    include_str!("sales.sql"),
    // 529: the works authors send (the same, section 5), and columns of `submissions::add`.
    include_str!("submissions/schema.sql"),
    // 530: what the library decided about them (the same, section 6).
    include_str!("submissions/decisions.sql"),
    // 531: what a message to who sent a work says of it (the same, item 21).
    include_str!("submissions/notices.sql"),
    // 532: the contributors of one edition (authorities.md, items 90 to 97).
    include_str!("instance_contributions.sql"),
    // 533: the rotations and the limits of Items by branch (rotation.md, items 2 to 5 and 20).
    include_str!("rotations.sql"),
    // 534: the copies of articles from our own shelves (article-copies.md); that a request is
    // one of them, and the choices, are columns added by `interlibrary::columns`.
    include_str!("article_copies.sql"),
    // 535: the places of publication of one edition (authorities.md, items 98 to 104).
    include_str!("instance_places.sql"),
    // 536: the notes and facts of authorities (authorities.md, items 105 to 117).
    include_str!("authority_notes.sql"),
    // 537: the relations between authorities the library writes (authorities.md, items 118
    // to 124).
    include_str!("authority_own_relations.sql"),
    // 538: the connections with vendors, the codes of the library and the messages received
    // (edifact.md, items 25 to 34).
    include_str!("edi.sql"),
    // 539: who gets books at home, who helps, and the visits (home-delivery.md, items 3 to 12).
    include_str!("home_delivery.sql"),
    // 540: the orders by EDIFACT (edifact.md, items 37 to 48), with `edi::orders::add_columns`.
    include_str!("edi_orders.sql"),
    // 541: what was made of quotes and invoices by EDIFACT (edifact.md, items 58 to 77), with
    // `edi::orders::add_quote_columns`.
    include_str!("edi_quotes.sql"),
    // 542: the files that come and go by themselves, and the messages applied so (edifact.md,
    // items 78 to 90), with `edi::exchange::add_columns`.
    include_str!("edi_files.sql"),
    // 543: the servers where the files of vendors come and go (edifact.md, items 91 to 98).
    include_str!("edi_servers.sql"),
    // 544: the authority records that a merge set aside (authority-merge.md, items 70 to 76).
    include_str!("authority_records_aside.sql"),
    // 545: the rules for the MARC files of orders (order-files.md, items 7 to 9).
    include_str!("edi_order_rules.sql"),
    // 546: where the staff took Items for some days (temporary-places.md).
    include_str!("temporary_places.sql"),
    // 547: names for the numbers of "restricted" (lost-items.md, item 2).
    include_str!("item_status_restricted.sql"),
    // 548: where an Item came from (items.md, items 49 to 55), added in code.
    "",
    // 549: which classification numbers an Item without a call number (items.md, item 56), a
    // column added by `item_origin::add_call_number_choice`.
    "",
];

/// The migration that creates `match_keys`.
const MATCH_KEYS_VERSION: i64 = 5;

/// The migration that adds what a record template demands and starts with.
const FORM_DEMANDS_VERSION: i64 = 510;
/// The migration that adds where the value of a template's field comes from.
const FORM_SOURCES_VERSION: i64 = 518;
/// The migration of the template of the patron form.
const PATRON_TEMPLATE_VERSION: i64 = 521;
/// The migration of the format of an additional patron field.
const FIELD_FORMATS_VERSION: i64 = 525;
/// The migration of the mark of sensitive data.
const SENSITIVE_FIELDS_VERSION: i64 = 527;

/// The migration that creates `instance_notes`.
const NOTES_VERSION: i64 = 6;

/// The migration that adds `works.audience`.
const AUDIENCE_VERSION: i64 = 7;

/// The migration that adds the listing `sort_key` of Works and Hubs.
const SORT_KEY_VERSION: i64 = 8;
/// Migration that adds the registries of places and the edge table.
const PLACES_VERSION: i64 = 14;
/// Migration that drops the codes of the core; it needs foreign keys off.
const NO_CODES_VERSION: i64 = 15;
/// Migration that turns item types into circulation policies; it needs foreign keys off.
const POLICIES_VERSION: i64 = 16;
/// Migration that fills the titles other than the preferred one.
const TITLES_VERSION: i64 = 18;
/// Migration that fills the typed notes, custodial history and frequency.
const TYPED_NOTES_VERSION: i64 = 19;
/// Migration that fills the other provision activities and every place and publisher.
const PROVISION_VERSION: i64 = 20;
/// Migration that fills the series and related works.
const RELATIONS_VERSION: i64 = 21;
/// Migration that fills coverage, languages of the parts, scripts and electronic locations.
const CONTENT_VERSION: i64 = 22;
/// Migration that splits the physical description out of the extent.
const PHYSICAL_VERSION: i64 = 23;
/// Migration that fills the administrative metadata.
const ADMIN_VERSION: i64 = 24;
/// Migration that fills the coded publication of `008`.
const FIXED_VERSION: i64 = 25;
/// Migration that fills the statement of responsibility.
const RESPONSIBILITY_VERSION: i64 = 26;
/// Migration that keeps what each subdivision of a subject names.
const SUBDIVISIONS_VERSION: i64 = 27;
/// Migration that keeps the parts of an agent's heading.
const NAME_PARTS_VERSION: i64 = 28;
/// Migration that keeps the identifiers and the relator term of a contribution.
const AGENT_IDENTIFIERS_VERSION: i64 = 29;
/// Migration that tells the agents named as subjects apart and keeps their parts and links.
const SUBJECT_AGENTS_VERSION: i64 = 30;
/// Migration that reads the description conventions of Leader/18.
const LEADER_CONVENTIONS_VERSION: i64 = 31;
/// Migration that reads the classifications.
const CLASSIFICATIONS_VERSION: i64 = 32;
/// Migration that reads the positions of a book in `008/18-34`.
const BOOKS_VERSION: i64 = 33;
/// Migration that reads the time periods (`045`) and the national numbers (`016`).
const PERIODS_VERSION: i64 = 34;
/// Migration that reads the forms of the Work (`380`).
const FORMS_VERSION: i64 = 35;
/// Migration that drops the category of material (bibframe-completo.md, item 14b).
#[cfg(test)]
const NO_CATEGORY_VERSION: i64 = 36;

/// The migration that keeps when each command ran and which entities it touched; only the
/// tests that rewind the schema need its number.
#[cfg(test)]
const HISTORY_VERSION: i64 = 37;
/// Migration that gives agents a version; only the tests that rewind the schema need it.
#[cfg(test)]
const AGENT_VERSION: i64 = 39;
/// Migration that gives subjects a version; only the tests that rewind the schema need it.
#[cfg(test)]
const SUBJECT_VERSION: i64 = 40;
/// Migration that indexes the `audit_log` for the work lists; only the tests that rewind
/// the schema need it.
#[cfg(test)]
const WORK_LISTS_VERSION: i64 = 41;
/// Migration that lets an Instance be hidden from the OPAC.
const OPAC_HIDDEN_VERSION: i64 = 38;
/// Migration that adds the address name of a page, filled from the titles
/// (docs/specs/interface/page-builder.md, item 6).
const PAGE_SLUGS_VERSION: i64 = 118;
/// Local subjects and uncontrolled terms, taken from the stored source records.
const LOCAL_SUBJECTS_VERSION: i64 = 126;
/// Migration that fills a serial's first and last issue, numbering notes and former
/// frequency from the stored source records.
const NUMBERING_VERSION: i64 = 130;
/// Migration that indexes the host entries and control numbers, after reading the host
/// item entries (`773`) from the stored source records (parts-and-host.md, item 13).
pub(crate) const HOSTS_VERSION: i64 = 143;
/// The migration that indexes named parts (`774`) and rebuilds the whole index of parts
/// and hosts.
pub(crate) const PARTS_VERSION: i64 = 146;
/// The migration that gives stored Items the notes of their source records
/// (item-batches.md, item 20).
const ITEM_NOTES_VERSION: i64 = 157;
/// Every entity's history: the backfill of the logged commands (W1-15).
const ENTITY_HISTORY_VERSION: i64 = 216;
/// The ceilings of the group "Debt and fines" of the circulation choices (W1-8b).
const DEBT_CHOICES_VERSION: i64 = 224;
/// The debt rows of the block matrix of the circulation choices (W1-8c).
const BLOCK_CHOICES_VERSION: i64 = 226;
/// The overdue-renewal row of the block matrix of the circulation choices (W1-8c).
const OVERDUE_CHOICE_VERSION: i64 = 229;

/// The migration that gives the register of batches the domain of the subscriptions.
const SUBSCRIPTION_BATCHES_VERSION: i64 = 324;

/// The migration that adds the columns of the group "Closed days" to `circulation_settings`.
const CLOSED_DAYS_VERSION: i64 = 230;
/// The migration that adds the columns of the group "Holds and loan period" (W2-20).
const HIGH_HOLDS_VERSION: i64 = 231;
/// The migration of the bin of the catalog (W3-02).
const CATALOG_BIN_VERSION: i64 = 234;
/// The migration that adds the background and the browser icon to the appearance.
const BACKGROUND_VERSION: i64 = 235;
/// The migration of the notice that an enrolment is about to end (W2-24).
const ENROLMENT_NOTICE_VERSION: i64 = 236;
/// The migration that reads the linking entries of the stored source records (W3-11).
const LINKING_ENTRIES_VERSION: i64 = 240;
/// The migration that orders titles without their initial article (W3-14).
const TITLE_ORDER_VERSION: i64 = 243;
/// The migration that indexes the numbers of the linking entries (W3-11).
pub(crate) const LINK_KEYS_VERSION: i64 = 245;
/// The migration that adds the days of the hold reminder (W2-25).
const HOLD_REMINDER_VERSION: i64 = 247;
/// The migration of the messages about a patron's account (W2-25).
const ACCOUNT_MESSAGES_VERSION: i64 = 248;
/// The migration that adds the name of the form a payment came from (W2-07).
const PAYMENT_SEND_VERSION: i64 = 249;
/// The migration that keeps the channel of a hold (RS4-04).
const HOLD_CHANNEL_VERSION: i64 = 305;
/// The migration that keeps each renewal of a loan (RS4-06).
const LOAN_RENEWALS_VERSION: i64 = 338;
/// The migration that keeps each desk exception (RS5-04).
const DESK_COUNTS_VERSION: i64 = 347;
/// The migration that gives the institution its reports (RS6-01).
const INSTITUTION_REPORTS_VERSION: i64 = 349;
/// The migration of the results of reports that are kept (RS6-03).
const KEPT_REPORTS_VERSION: i64 = 359;
/// The migration of the network of each branch and of where a session starts (R-02).
const SESSION_BRANCH_VERSION: i64 = 380;
/// The migration of the branch the screens of rules open at (R-02).
const OPENING_BRANCH_VERSION: i64 = 384;
/// The migration of what is kept to the branches of an account (R-02).
const OWN_BRANCH_VERSION: i64 = 391;
/// The migration of the Items kept to their branch (R-02).
const KEPT_ITEMS_VERSION: i64 = 396;
/// The migration of whose rules decide a loan (R-03).
const LOAN_BRANCH_VERSION: i64 = 405;
/// The migration of whose rules decide a hold (R-03).
const HOLD_BRANCH_VERSION: i64 = 409;
/// The migration of where an Item is returned and where it goes then (R-03).
const RETURN_BRANCH_VERSION: i64 = 414;
/// The migration of whose rules charge a lost Item and give the charge back (R-03).
const LOSS_BRANCH_VERSION: i64 = 420;
/// The migration of the branch a renewal is counted for (R-03).
const RENEWAL_BRANCH_VERSION: i64 = 423;
/// The migration with the days until a transfer is late.
const LATE_TRANSFER_VERSION: i64 = 445;
/// The migration of the branch an overdue notice is of (R-05).
const NOTICE_BRANCH_VERSION: i64 = 454;
/// The migration of the branch that stands for an Item (R-05).
const ITEM_PLACE_VERSION: i64 = 457;
/// The migration of where a search looks (R-05).
const SEARCH_PLACE_VERSION: i64 = 460;
/// The migration of the branches in the OPAC (R-05).
const BRANCH_PAGE_VERSION: i64 = 462;
/// The migration of what the staff of a group see and change together (R-05).
const GROUP_STAFF_VERSION: i64 = 465;
/// The migration of the last two choices of a network (R-05).
const RESULTS_AND_SENDING_VERSION: i64 = 468;
/// The migration of the order of the branches that pull (R-04).
const PULL_ORDER_VERSION: i64 = 438;
/// The migration of the branch that pulls for each hold (R-04).
const DESIGNATIONS_VERSION: i64 = 435;
/// The migration of holds between branches kept apart (R-03).
const OTHER_BRANCH_HOLDS_VERSION: i64 = 427;
/// The migration of the library's patron form (W2-24).
const PATRON_FORM_VERSION: i64 = 252;
/// The migration of the privacy policy (W2-05).
const PRIVACY_POLICY_VERSION: i64 = 254;
/// The migration that lets a library accept the AI keys of its people.
const OWN_KEYS_VERSION: i64 = 257;
/// The migration that adds the patron's external identifier.
const EXTERNAL_ID_VERSION: i64 = 259;
const ITEM_ORIGIN_VERSION: i64 = 548;
/// The migration that adds the choice of the classification that numbers an Item.
const CALL_NUMBER_FROM_VERSION: i64 = 549;
/// The migration of the notices of a renewal and of a hold placed, and of the choices about
/// printed overdue notices (W2-25).
const EVENT_NOTICES_VERSION: i64 = 260;
/// The migration that adds the column of the group "Search at the desk" (W2-10).
const DESK_SEARCH_VERSION: i64 = 262;
/// Migration that adds the days of the warning that an enrolment is about to end and the
/// length of the card numbers.
const DEPARTURE_VERSION: i64 = 269;
/// Migration that adds the choice of the dependents' form.
const DEPENDENT_VERSION: i64 = 270;
/// Migration that adds the choices of a change of category.
const CATEGORY_MOVE_VERSION: i64 = 271;
/// The migration of the failed notices that restrict, of the patron's change of pickup branch
/// and of the notes about loans (W2-25 and W2-26).
const PATRON_CHOICES_VERSION: i64 = 272;
/// Migration that adds the choice of accepting questions about patrons.
const AI_PATRONS_VERSION: i64 = 273;
/// Migration that adds the age limits of a registration.
const AGE_LIMIT_VERSION: i64 = 276;
/// The migration that adds the preferred name of a patron.
const PREFERRED_NAME_VERSION: i64 = 277;
/// The migration that adds the second e-mail address of a patron.
const SECOND_EMAIL_VERSION: i64 = 278;
/// The migration of the patrons' answers to the privacy policy and of the accounts closed
/// after a refusal (W2-26).
const POLICY_ANSWERS_VERSION: i64 = 279;
/// The migration of the passwords the staff set (W2-26).
const STAFF_PASSWORDS_VERSION: i64 = 282;
/// The migration that adds the fields the desk form folds.
const FOLDED_VERSION: i64 = 283;
/// The migration that adds the method a payment was received in (W2-13).
const PAYMENT_METHOD_VERSION: i64 = 284;
/// The migration that adds the choice to require it (W2-13).
const REQUIRE_PAYMENT_METHOD_VERSION: i64 = 285;
/// The migration that adds why a rule restricted a patron (W2-32).
const RESTRICTION_ORIGIN_VERSION: i64 = 286;
/// The migration of the loan counts of the patron record (W2-26).
const LOAN_COUNTS_VERSION: i64 = 289;
/// The migration that adds the loan, enrolment and hold choices that `elzevir.toml` could already set.
const LIBRARY_CHOICES_VERSION: i64 = 290;
/// The migration that adds the choice of showing the copies on the way.
const ON_THE_WAY_VERSION: i64 = 291;
/// The migration that adds the rows of the block matrix.
const BLOCK_ROWS_VERSION: i64 = 292;
/// The migration of the hold for who suggested a purchase (W3-24).
const SUGGESTER_HOLD_VERSION: i64 = 293;
/// The version that adds how a category's patrons renew their own enrolment.
const SELF_RENEWAL_VERSION: i64 = 295;
/// The migration of the claims of returned Items and of their choices (W3-19).
const RETURN_CLAIMS_VERSION: i64 = 298;
/// The version that adds the ages of the patron categories.
const CATEGORY_AGES_VERSION: i64 = 302;
/// The migration that adds the choices about the money of a lost Item and about credits.
const MONEY_CHOICES_VERSION: i64 = 304;
/// The version that adds the choice of changing the category by age.
const AGE_MOVE_VERSION: i64 = 306;
/// The migration that adds the second copy of a title, holds filled at check-in and what may be held.
const HOLD_SUBJECTS_VERSION: i64 = 310;
/// The version that lets notices tell of an enrolment the patron renewed.
const RENEWED_NOTICE_VERSION: i64 = 312;
/// The migration of the languages of the OPAC (W4-10).
const OPAC_LANGUAGES_VERSION: i64 = 313;

/// The migration that adds whether the OPAC is closed for maintenance.
const OPAC_MAINTENANCE_VERSION: i64 = 355;
/// The migration of the term, the warning and the keeping of those claims (W3-19).
const RETURN_CLAIM_DAYS_VERSION: i64 = 315;
/// The migration that adds the choices about closed days, overdue restrictions, renewals and withdrawing.
const LOAN_ENDS_VERSION: i64 = 317;
/// Migration that adds when a batch of records was emptied, a column added when missing.
const CHANGE_TEMPLATES_VERSION: i64 = 320;
/// The migration of the enrolment fee.
const ENROLMENT_FEE_VERSION: i64 = 322;
/// The migration of the lost status of a loss paid or written off (W3-19).
const SETTLED_LOSS_VERSION: i64 = 323;
/// The migration that adds the choices about held Items, sign-ins, long overdues and scanned barcodes.
const DESK_CHOICES_VERSION: i64 = 325;
/// The migration of the language of the notices (W4-10).
const NOTICE_LANGUAGES_VERSION: i64 = 327;
/// The migration of an Item not found when its hold is pulled (W3-19).
const PULL_LOSS_VERSION: i64 = 329;
/// The migration that adds the pickup branch a hold starts with.
const DEFAULT_PICKUP_VERSION: i64 = 334;
/// The migration of how dates, times and amounts are written (W4-10).
const WRITTEN_FORMS_VERSION: i64 = 335;
/// The migration of the statements that a patron owes nothing (Q-01).
const DISCHARGE_VERSION: i64 = 337;
/// The migration that adds the days of a hold.
const HOLD_DAYS_VERSION: i64 = 339;
/// The migration that adds the declared system of author table versions (CN-05).
pub(crate) const TABLE_SYSTEM_VERSION: i64 = 341;

/// The migration that adds the choices about an ended enrolment and about renewals.
const RENEWAL_CHOICES_VERSION: i64 = 344;
/// The migration that adds where a hold is picked up and its note.
const HOLD_PLACES_VERSION: i64 = 351;
/// The migration of the period of the searches without a result (W4-09).
const MISSED_DAYS_VERSION: i64 = 353;
/// The migration of the language and the sound of each staff account (W4-08).
const STAFF_LANGUAGE_VERSION: i64 = 354;
/// The migration that adds whether a hold filled at a terminal waits for the staff.
const TERMINAL_HOLDS_VERSION: i64 = 357;
/// The migration of the choice about the sounds of the desk (W4-08).
const DESK_SOUNDS_VERSION: i64 = 362;
/// The migration that adds the choices about holds at the desk.
const HOLD_DESK_CHOICES_VERSION: i64 = 363;
/// The migration of the choice of sending the Items to who harvests (W4-17).
const HARVEST_ITEMS_VERSION: i64 = 367;
/// The migration of what the library tells search engines (W4-11).
const DISCOVERY_VERSION: i64 = 369;
/// The migration that adds holds on several titles or Items in one step.
const SEVERAL_HOLDS_VERSION: i64 = 370;
/// The migration of the first day of the week (W4-08).
const FIRST_WEEKDAY_VERSION: i64 = 371;
/// The migration of the mistakes the public reports (W4-11).
const RECORD_REPORTS_VERSION: i64 = 374;
/// The migration that adds the fields of an Item a limited account changes.
const LIMITED_ITEM_FIELDS_VERSION: i64 = 376;
/// The migration of the Items of one's own branch in the catalog (W4-08).
const OWN_BRANCH_ITEMS_VERSION: i64 = 379;
/// The migration of the page of the most used titles (W4-11).
const POPULAR_VERSION: i64 = 382;
/// The migration that adds the choices about the fees of holds.
const HOLD_FEES_VERSION: i64 = 383;
/// The migration of the suggestions in the search of patrons (W4-20).
const PATRON_SUGGESTIONS_VERSION: i64 = 385;
/// The migration that adds the holds for each Item above which a queue is long (W4-01).
const HOLDS_PER_ITEM_VERSION: i64 = 386;
/// The migration of the choices about offline desks.
const OFFLINE_CHOICES_VERSION: i64 = 387;
/// The migration of the next shelf (W4-11).
const NEXT_SHELF_VERSION: i64 = 388;
/// The migration that adds the choices about the fees of loans.
const RENTAL_FEES_VERSION: i64 = 389;
/// The migration of what on-site loans count for and become (W2-29).
const ON_SITE_LOANS_VERSION: i64 = 390;
/// The migration of the ways to the full text (W4-11).
const FULL_TEXT_VERSION: i64 = 392;
/// The migration of the cash registers (W7-02).
const CASH_REGISTERS_VERSION: i64 = 393;
/// The migration of who uses the library on site and the box kept (W2-29).
const ON_SITE_USE_VERSION: i64 = 394;
/// The migration that adds whether anyone reads the catalog and whether patrons have accounts.
const CLOSED_CATALOG_VERSION: i64 = 395;
/// The migration of the age the audience of a Work starts at (W2-29).
const YOUNGER_THAN_AUDIENCE_VERSION: i64 = 397;
/// The migration of the choices about the cash register.
const CASH_CHOICES_VERSION: i64 = 398;
/// The migration of the choices about the self-service terminals (W4-16).
const TERMINAL_CHOICES_VERSION: i64 = 411;
/// The migration of what a desk exception renews past.
const RENEWAL_EXCEPTIONS_VERSION: i64 = 469;
/// The migration of the copy of a patron's notices to their guarantors.
const GUARANTOR_COPY_VERSION: i64 = 471;
/// The migration of what a return tells of the patron.
const CHECKIN_TOLD_VERSION: i64 = 473;
/// The migration of who hears of the registrations on the OPAC.
const REGISTRATION_MAILS_VERSION: i64 = 474;
/// The migration of the parts of an Item.
const ITEM_PARTS_VERSION: i64 = 475;
/// The migration of the kinds of debt that do not count to the limit of loans.
const DEBTS_NOT_COUNTED_VERSION: i64 = 488;
/// Migration that adds the desks of a branch, and the one where a hold waits.
const BRANCH_DESKS_VERSION: i64 = 493;
/// Migration that adds the recall of a hold, and the choice of who goes first.
const RECALLS_VERSION: i64 = 495;
/// The migration of the daily harvest and of the repositories of authorities.
const HARVEST_COLUMNS_VERSION: i64 = 497;
/// Migration that adds the choice of how a loan by the hour meets the closing time.
const OPENING_HOURS_VERSION: i64 = 501;
/// The migration of the holds that ask for one volume.
const VOLUME_HOLDS_VERSION: i64 = 513;
/// The migration of the Items kept in a kit, and of the choice of who holds one.
const KIT_ITEMS_VERSION: i64 = 519;
/// The migration of the self-service stations, and of the choice of who borrows on a device of
/// their own.
const SELF_SERVICE_VERSION: i64 = 524;
/// The migration of the sales, which makes the patron of an account line optional.
const SALES_VERSION: i64 = 528;
/// The migration that links the hosts and parts again by the rules of today.
const HOSTS_AGAIN_VERSION: i64 = 489;
/// The migration of the notes and the records the public does not see.
const HIDDEN_FROM_PUBLIC_VERSION: i64 = 476;
/// The migration of what the library asks of who catalogs.
const CATALOGING_CHOICES_VERSION: i64 = 477;
/// The migration of the fields the copy of a subscription leaves empty.
const SUBSCRIPTION_COPY_VERSION: i64 = 478;
/// The migration of the content warnings' field and of the help for the fields.
const CATALOG_FORM_VERSION: i64 = 479;
/// The migration of the broader and narrower terms.
const AUTHORITY_RELATIONS_VERSION: i64 = 480;
/// The migration of what an authority record says of its heading and of a person.
const AUTHORITY_RECORD_VERSION: i64 = 481;
/// The migration of the next result and of the last patrons opened.
const GOING_BACK_VERSION: i64 = 482;
/// The migration of the fields an import treats apart.
const OVERLAY_VERSION: i64 = 483;
/// The migration of entering by the institution's sign-in alone.
const INSTITUTION_ONLY_VERSION: i64 = 515;
/// The migration of who has no record at the library.
const NEWCOMERS_VERSION: i64 = 517;
/// The migration of the second factor of the staff.
const SECOND_FACTOR_VERSION: i64 = 520;

/// The migration that creates `system_accounts`.
const SYSTEM_ACCOUNTS_VERSION: i64 = 522;

/// The migration of the embargo and the licence of a deposit.
const EMBARGO_VERSION: i64 = 526;

/// The migration that creates `submissions`.
const SUBMISSIONS_VERSION: i64 = 529;

/// The migration that adds whether patrons renew and place holds from the OPAC.
const ACCOUNT_SERVICES_VERSION: i64 = 399;
/// The migration of the question of a title the patron had before (W2-29).
const PREVIOUS_LOAN_VERSION: i64 = 400;
/// The migration of the other catalogs (W4-11).
const ELSEWHERE_VERSION: i64 = 401;
/// The migration of the numbers of the receipts.
const RECEIPT_NUMBERS_VERSION: i64 = 403;
/// The migration of the mistakes the staff reports (W4-11).
const STAFF_REPORTS_VERSION: i64 = 404;

/// The migration that adds what patrons type to sign in on the OPAC.
const SIGN_IN_WITH_VERSION: i64 = 406;
/// The migration of the problems the public reports in the pages (W4-11).
const PAGE_PROBLEMS_VERSION: i64 = 407;
/// The migration of the requests for any edition of a Work (W4-13).
const HOLD_REQUESTS_VERSION: i64 = 410;

/// The migration that adds the virtual card and what the loans would have cost.
const CARD_AND_SAVINGS_VERSION: i64 = 412;
/// The migration of the module of the courses (W6-01).
const COURSES_VERSION: i64 = 413;
/// The migration of the choice to hold any edition of a Work (W4-13).
const ANY_EDITION_VERSION: i64 = 415;

/// The migration that adds whether patrons say where they pick a hold up.
const PICKUP_CHOICE_VERSION: i64 = 416;

/// The migration that adds the pages only for who signed in.
const RESTRICTED_PAGES_VERSION: i64 = 418;

/// The migration of the reading lists (W6-01).
const READING_LISTS_VERSION: i64 = 419;
/// The migration that reads the cancelled and wrong numbers (W4-12).
const CANCELLED_VERSION: i64 = 421;
/// The migration that adds the computers of the library that read those pages.
const LIBRARY_NETWORKS_VERSION: i64 = 422;

/// The migration of the choice to list a visitor's searches (W4-12).
const OWN_SEARCHES_VERSION: i64 = 424;
/// The migration that adds the choices of new passwords by e-mail and of shared lists.
const PASSWORD_RESET_VERSION: i64 = 425;
/// The migration of the end of a period (W6-01).
const COURSE_END_VERSION: i64 = 426;
/// The migration of the partner libraries (W6-03).
#[cfg(test)]
const PARTNERS_VERSION: i64 = 433;
/// The migration of the requests between libraries (W6-03).
#[cfg(test)]
const REQUESTS_VERSION: i64 = 436;

/// The migration that adds the choices of accounts people create themselves.
const SELF_REGISTRATION_VERSION: i64 = 428;

/// The migration that adds where they wait and the branches they may choose.
const REGISTRATION_MARKS_VERSION: i64 = 431;

/// The migration that adds what of a patron the staff see.
const PATRON_SIGHT_VERSION: i64 = 434;

/// The migration that adds who returned each Item last.
const LAST_BORROWERS_VERSION: i64 = 437;

/// The migration that adds what counts as a patron being active and the day kept.
const PATRON_ACTIVITY_VERSION: i64 = 439;

/// The migration that adds the order a search starts in.
const SEARCH_ORDER_VERSION: i64 = 441;

/// The migration that adds the order of a host's parts.
const PART_ORDER_VERSION: i64 = 443;

/// The migration that adds the code the library signs its records with.
const ORGANIZATION_CODE_VERSION: i64 = 446;

/// The migration that adds what others suggested and suggestions without an account.
const SUGGESTION_CHOICES_VERSION: i64 = 448;
/// The migration that adds who the server tells of each new suggestion.
const SUGGESTION_MAILS_VERSION: i64 = 451;

/// The migration that adds for how many days the library lends to a partner.
const BORROW_DAYS_VERSION: i64 = 449;

/// The migration that adds the rules of the patrons' purchase suggestions.
const SUGGESTION_RULES_VERSION: i64 = 452;
/// The migration that adds what patrons ask of other libraries on the OPAC.
const PORTAL_REQUESTS_VERSION: i64 = 455;
/// The migration that adds the choices about serials.
const SERIAL_CHOICES_VERSION: i64 = 458;

/// The migration of the notices of a request between libraries (W6-03).
const REQUEST_NOTICES_VERSION: i64 = 459;

/// The migration that adds the choices about the printed order.
const PRINTING_CHOICES_VERSION: i64 = 461;

/// Migration that drops `extra`.
const DROP_EXTRA_VERSION: i64 = 13;
/// Migration that creates the register of batches and of merges.
pub(crate) const MERGES_VERSION: i64 = 268;
/// Migration that adds the classes, and fills them with content, media, carrier and issuance.
const CLASSES_VERSION: i64 = 12;

/// Newest schema version this build knows.
pub(crate) fn latest_version() -> i64 {
    i64::try_from(MIGRATIONS.len()).unwrap_or(i64::MAX)
}

fn migrate(connection: &mut Connection) -> Result<(), StoreError> {
    let current: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let supported = latest_version();
    if current > supported {
        return Err(StoreError::SchemaTooNew {
            found: current,
            supported,
        });
    }
    // Foreign keys can only be switched outside a transaction.
    if current < 60 {
        migrate_range(connection, current, 60, current < POLICIES_VERSION)?;
    }
    // The migrations of `NOTICE_REBUILDS` rebuild `notices`, which the notices' Items point at, so from
    // the first of them still to run, the rest run with foreign keys off, as SQLite's steps
    // for changing a table ask.
    let Some(rebuild) = NOTICE_REBUILDS
        .into_iter()
        .find(|version| current < *version)
    else {
        return migrate_range(connection, current.max(60), supported, false);
    };
    if current.max(60) < rebuild - 1 {
        let before = (rebuild - 1).min(supported);
        migrate_range(connection, current.max(60), before, current < 61)?;
    }
    migrate_range(
        connection,
        current.max(60).max(rebuild - 1),
        supported,
        true,
    )
}

/// The migrations that rebuild `notices`: for the decisions on purchase suggestions, for
/// the alerts of new serial issues, for the end of an enrolment and for its renewal by the
/// patron. The last two rebuild the register of batches, which the merges of records and the
/// batches of patrons and of records point at, and the definitions of the reports.
const NOTICE_REBUILDS: [i64; 10] = [
    132,
    177,
    ENROLMENT_NOTICE_VERSION,
    EVENT_NOTICES_VERSION,
    PATRON_CHOICES_VERSION,
    RENEWED_NOTICE_VERSION,
    SUBSCRIPTION_BATCHES_VERSION,
    INSTITUTION_REPORTS_VERSION,
    REQUEST_NOTICES_VERSION,
    SALES_VERSION,
];

fn migrate_range(
    connection: &mut Connection,
    current: i64,
    target: i64,
    rebuilds: bool,
) -> Result<(), StoreError> {
    if rebuilds {
        connection.execute_batch("PRAGMA foreign_keys = OFF;")?;
    }
    let migrated = apply_migrations(connection, current, target);
    if rebuilds {
        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
    }
    migrated
}

/// The migrations that read statements from the stored source records, and what each reads;
/// these run before any other step of the same migration.
const FROM_SOURCE: [(i64, FromSource); 16] = [
    (TITLES_VERSION, source_titles),
    (TYPED_NOTES_VERSION, source_typed_notes),
    (PROVISION_VERSION, source_provision),
    (RELATIONS_VERSION, source_relations),
    (CONTENT_VERSION, source_content),
    (ADMIN_VERSION, source_admin),
    (FIXED_VERSION, source_fixed),
    (RESPONSIBILITY_VERSION, source_responsibility),
    (CLASSIFICATIONS_VERSION, source_classification),
    (BOOKS_VERSION, source_books),
    (PERIODS_VERSION, source_periods_and_numbers),
    (FORMS_VERSION, source_forms),
    (NUMBERING_VERSION, source_numbering),
    (HOSTS_VERSION, source_hosts),
    (PARTS_VERSION, source_parts),
    (CANCELLED_VERSION, source_cancelled),
];

fn apply_migrations(
    connection: &mut Connection,
    current: i64,
    target: i64,
) -> Result<(), StoreError> {
    let tx = connection.transaction()?;
    for (version, sql) in (1_i64..).zip(MIGRATIONS) {
        if version > current && version <= target {
            if version == DROP_EXTRA_VERSION {
                check_extra_is_empty(&tx)?;
            }
            tx.execute_batch(sql)?;
            if let Some((_, read)) = FROM_SOURCE.iter().find(|(from, _)| *from == version) {
                backfill_from_source(&tx, *read)?;
            }
            if version == MATCH_KEYS_VERSION {
                backfill_match_keys(&tx)?;
            }
            if version == NOTES_VERSION {
                backfill_notes(&tx)?;
            }
            if version == AUDIENCE_VERSION {
                backfill_audience(&tx)?;
            }
            if version == SORT_KEY_VERSION {
                backfill_sort_keys(&tx)?;
            }
            if version == CLASSES_VERSION {
                backfill_descriptions(&tx)?;
            }
            if version == PLACES_VERSION {
                crate::places::backfill(&tx)?;
            }
            if version == PROVISION_VERSION {
                backfill_publication(&tx)?;
            }
            if version == PHYSICAL_VERSION {
                backfill_physical(&tx)?;
            }
            if version == SUBDIVISIONS_VERSION {
                backfill_subdivisions(&tx)?;
            }
            if version == NAME_PARTS_VERSION {
                backfill_name_parts(&tx)?;
            }
            if version == AGENT_IDENTIFIERS_VERSION {
                backfill_agent_identifiers(&tx)?;
            }
            if version == SUBJECT_AGENTS_VERSION {
                backfill_subject_agents(&tx)?;
            }
            if version == LEADER_CONVENTIONS_VERSION {
                backfill_leader_conventions(&tx)?;
            }
            if version == OPAC_HIDDEN_VERSION {
                backfill_opac_hidden(&tx)?;
            }
            if version == 61 {
                crate::catalog::backfill_item_issues(&tx)?;
            }
            if version == PAGE_SLUGS_VERSION {
                crate::contents::backfill_slugs(&tx)?;
            }
            if version == LOCAL_SUBJECTS_VERSION {
                crate::local_subjects::backfill(&tx)?;
            }
            if version == PARTS_VERSION {
                crate::host_links::backfill(&tx)?;
            }
            if version == ITEM_NOTES_VERSION || version == ITEM_PARTS_VERSION {
                crate::catalog::backfill_item_notes(&tx, version == ITEM_PARTS_VERSION)?;
            }
            if version == ENTITY_HISTORY_VERSION {
                crate::audit_entities::backfill(&tx)?;
            }
            add_columns(&tx, version)?;
            if version == NO_CODES_VERSION || version == POLICIES_VERSION || version == 61 {
                check_foreign_keys(&tx, version)?;
            }
            tx.pragma_update(None, "user_version", version)?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// What a migration does in code: the columns it adds, each when missing, since a rebuilt
/// schema may already have them, and the stored records it reads again.
fn add_columns(connection: &Connection, version: i64) -> Result<(), StoreError> {
    match version {
        DEBT_CHOICES_VERSION => crate::circulation_columns::add_debt_columns(connection)?,
        BLOCK_CHOICES_VERSION => crate::circulation_columns::add_block_columns(connection)?,
        OVERDUE_CHOICE_VERSION => crate::circulation_columns::add_overdue_column(connection)?,
        CLOSED_DAYS_VERSION => crate::circulation_columns::add_closed_days_columns(connection)?,
        HIGH_HOLDS_VERSION => crate::circulation_columns::add_high_holds_columns(connection)?,
        CATALOG_BIN_VERSION => crate::record_bin::add_columns(connection)?,
        BACKGROUND_VERSION => crate::appearance::add_background_columns(connection)?,
        ENROLMENT_NOTICE_VERSION => crate::circulation_columns::add_enrolment_columns(connection)?,
        LINKING_ENTRIES_VERSION => crate::linking_entries::backfill(connection)?,
        TITLE_ORDER_VERSION => crate::title_order::migrate(connection)?,
        LINK_KEYS_VERSION => crate::links::backfill(connection)?,
        HOLD_REMINDER_VERSION => {
            crate::circulation_columns::add_hold_reminder_column(connection)?;
        }
        ACCOUNT_MESSAGES_VERSION => {
            crate::circulation_columns::add_account_message_columns(connection)?;
        }
        PAYMENT_SEND_VERSION => crate::accounts::add_send_id(connection)?,
        HOLD_CHANNEL_VERSION => crate::hold_channel::migrate(connection)?,
        LOAN_RENEWALS_VERSION => crate::loan_renewals::migrate(connection)?,
        DESK_COUNTS_VERSION => crate::desk_exceptions::migrate(connection)?,
        INSTITUTION_REPORTS_VERSION => crate::reports::library::institution::migrate(connection)?,
        KEPT_REPORTS_VERSION => crate::circulation_columns::add_kept_report_columns(connection)?,
        PATRON_FORM_VERSION => crate::circulation_columns::add_patron_form_columns(connection)?,
        PRIVACY_POLICY_VERSION => crate::circulation_columns::add_service_columns(connection)?,
        OWN_KEYS_VERSION => crate::ai_center::add_choice(connection, "own_keys")?,
        ITEM_ORIGIN_VERSION => crate::item_origin::migrate(connection)?,
        CALL_NUMBER_FROM_VERSION => crate::item_origin::add_call_number_choice(connection)?,
        EXTERNAL_ID_VERSION => crate::patrons::add_external_id(connection)?,
        EVENT_NOTICES_VERSION => {
            crate::circulation_columns::add_event_notice_columns(connection)?;
        }
        RETURN_CLAIMS_VERSION => {
            crate::circulation_columns::add_return_claim_columns(connection)?;
        }
        RETURN_CLAIM_DAYS_VERSION => {
            crate::circulation_columns::add_return_claim_days_columns(connection)?;
        }
        SETTLED_LOSS_VERSION => {
            crate::circulation_columns::add_settled_loss_columns(connection)?;
        }
        PULL_LOSS_VERSION => {
            crate::circulation_columns::add_pull_loss_columns(connection)?;
        }
        DISCHARGE_VERSION => crate::circulation_columns::add_discharge_columns(connection)?,
        DESK_SEARCH_VERSION => crate::circulation_columns::add_desk_search_column(connection)?,
        DEPARTURE_VERSION => crate::circulation_columns::add_departure_columns(connection)?,
        DEPENDENT_VERSION => crate::circulation_columns::add_dependent_column(connection)?,
        CATEGORY_MOVE_VERSION => {
            crate::circulation_columns::add_category_move_columns(connection)?;
        }
        PATRON_CHOICES_VERSION => {
            crate::circulation_columns::add_patron_choice_columns(connection)?;
        }
        AI_PATRONS_VERSION => crate::ai_center::add_choice(connection, "patrons")?,
        AGE_LIMIT_VERSION => crate::circulation_columns::add_age_columns(connection)?,
        PREFERRED_NAME_VERSION => {
            crate::patrons::add_preferred_name(connection)?;
            crate::circulation_columns::add_first_name_column(connection)?;
        }
        FOLDED_VERSION => crate::circulation_columns::add_folded_column(connection)?,
        SECOND_EMAIL_VERSION => {
            crate::patrons::add_second_email(connection)?;
            crate::circulation_columns::add_notice_email_column(connection)?;
        }
        POLICY_ANSWERS_VERSION => crate::account_closing::add_columns(connection)?,
        STAFF_PASSWORDS_VERSION => crate::staff_set_passwords::add_columns(connection)?,
        PAYMENT_METHOD_VERSION => crate::patron_payment_methods::add_column(connection)?,
        REQUIRE_PAYMENT_METHOD_VERSION => {
            crate::circulation_columns::add_payment_method_column(connection)?;
        }
        RESTRICTION_ORIGIN_VERSION => crate::restrictions::add_origin(connection)?,
        LOAN_COUNTS_VERSION => crate::circulation_columns::add_loan_counts_column(connection)?,
        _ => add_choice_columns(connection, version)?,
    }
    Ok(())
}

/// The columns of the library's choices of circulation (policy-choices.md), one arm for each
/// migration, in order.
fn add_choice_columns(connection: &Connection, version: i64) -> Result<(), StoreError> {
    match version {
        LIBRARY_CHOICES_VERSION => {
            crate::circulation_columns::add_loan_columns(connection)?;
            crate::circulation_columns::add_hold_columns(connection)?;
        }
        ON_THE_WAY_VERSION => crate::on_the_way::add_choice(connection)?,
        HARVEST_ITEMS_VERSION => crate::harvest_items::migrate(connection)?,
        BLOCK_ROWS_VERSION => {
            crate::circulation_columns::add_checkout_block_columns(connection)?;
            crate::circulation_columns::add_checkin_block_columns(connection)?;
            crate::circulation_columns::add_patron_block_columns(connection)?;
            crate::circulation_columns::add_auto_return_column(connection)?;
        }
        SUGGESTER_HOLD_VERSION => {
            crate::circulation_columns::add_suggester_hold_column(connection)?;
            crate::suggestion_decisions::add_hold_column(connection)?;
        }
        SELF_RENEWAL_VERSION => crate::self_renewal::add_columns(connection)?,
        CATEGORY_AGES_VERSION => crate::category_ages::add_columns(connection)?,
        MONEY_CHOICES_VERSION => {
            crate::circulation_columns::add_lost_item_columns(connection)?;
            crate::circulation_columns::add_auto_credits_column(connection)?;
        }
        AGE_MOVE_VERSION => crate::circulation_columns::add_age_move_column(connection)?,
        HOLD_SUBJECTS_VERSION => {
            crate::circulation_columns::add_several_copies_column(connection)?;
            crate::circulation_columns::add_fill_holds_column(connection)?;
            crate::circulation_columns::add_hold_subject_columns(connection)?;
        }
        ENROLMENT_FEE_VERSION => {
            crate::circulation_columns::add_enrolment_fee_column(connection)?;
            crate::patron_batches::add_fee_column(connection)?;
        }
        OPAC_LANGUAGES_VERSION => crate::appearance::add_language_columns(connection)?,
        OPAC_MAINTENANCE_VERSION => {
            crate::circulation_columns::add_maintenance_column(connection)?;
        }
        LOAN_ENDS_VERSION => {
            crate::circulation_columns::add_hold_closed_days_columns(connection)?;
            crate::circulation_columns::add_overdue_ends_columns(connection)?;
            crate::circulation_columns::add_renew_with_copies_columns(connection)?;
            crate::circulation_columns::add_block_withdrawing_columns(connection)?;
        }
        CHANGE_TEMPLATES_VERSION => crate::change_templates::add_column(connection)?,
        DESK_CHOICES_VERSION => {
            crate::circulation_columns::add_held_items_columns(connection)?;
            crate::circulation_columns::add_sign_in_columns(connection)?;
            crate::circulation_columns::add_long_overdue_column(connection)?;
            crate::circulation_columns::add_barcode_filter_column(connection)?;
        }
        NOTICE_LANGUAGES_VERSION => crate::notice_languages::add_patron_column(connection)?,
        DEFAULT_PICKUP_VERSION => {
            crate::circulation_columns::add_default_pickup_column(connection)?;
        }
        WRITTEN_FORMS_VERSION => crate::appearance::add_form_columns(connection)?,
        HOLD_DAYS_VERSION => {
            crate::circulation_columns::add_hold_end_columns(connection)?;
            crate::circulation_columns::add_later_hold_columns(connection)?;
        }
        TABLE_SYSTEM_VERSION => crate::author_tables::add_system_column(connection)?,
        RENEWAL_CHOICES_VERSION => {
            crate::circulation_columns::add_expired_patron_columns(connection)?;
            crate::circulation_columns::add_staff_set_automatic_column(connection)?;
            crate::circulation_columns::add_renew_when_paid_column(connection)?;
        }
        HOLD_PLACES_VERSION => {
            crate::shelf_pickup::add_columns(connection)?;
            crate::circulation_columns::add_hold_note_columns(connection)?;
        }
        MISSED_DAYS_VERSION => crate::missed_searches::add_days_column(connection)?,
        STAFF_LANGUAGE_VERSION => {
            crate::staff_preferences::add_language_and_sound(connection)?;
        }
        TERMINAL_HOLDS_VERSION => {
            crate::circulation_columns::add_terminal_holds_column(connection)?;
        }
        DESK_SOUNDS_VERSION => crate::circulation_columns::add_desk_sounds_column(connection)?,
        HOLD_DESK_CHOICES_VERSION => {
            crate::circulation_columns::add_hold_override_column(connection)?;
            crate::circulation_columns::add_pass_on_columns(connection)?;
            crate::circulation_columns::add_print_slip_column(connection)?;
        }
        DISCOVERY_VERSION => crate::appearance::add_discovery_columns(connection)?,
        SEVERAL_HOLDS_VERSION => {
            crate::circulation_columns::add_several_titles_column(connection)?;
            crate::circulation_columns::add_several_items_column(connection)?;
        }
        FIRST_WEEKDAY_VERSION => {
            crate::circulation_columns::add_first_weekday_columns(connection)?;
        }
        RECORD_REPORTS_VERSION => crate::record_reports::add_choice(connection)?,
        LIMITED_ITEM_FIELDS_VERSION => {
            crate::circulation_columns::add_limited_item_fields_column(connection)?;
        }
        OWN_BRANCH_ITEMS_VERSION => {
            crate::circulation_columns::add_own_branch_items_columns(connection)?;
        }
        _ => network::add_choice_columns(connection, version)?,
    }
    Ok(())
}

/// The columns of what the public sees and does (docs/specs/opac/), one arm for each
/// migration, in order.
fn add_portal_columns(connection: &Connection, version: i64) -> Result<(), StoreError> {
    match version {
        POPULAR_VERSION => crate::popular::add_choice(connection)?,
        NEXT_SHELF_VERSION => crate::next_shelf::add_choice(connection)?,
        FULL_TEXT_VERSION => crate::full_text::add_columns_of_full_text(connection)?,
        ELSEWHERE_VERSION => crate::elsewhere::add_column(connection)?,
        STAFF_REPORTS_VERSION => crate::record_reports::add_staff_columns(connection)?,
        PAGE_PROBLEMS_VERSION => crate::page_problems::add_choice(connection)?,
        HOLD_REQUESTS_VERSION => crate::hold_requests::add_column(connection)?,
        ANY_EDITION_VERSION => {
            crate::circulation_columns::add_any_edition_column(connection)?;
        }
        OWN_SEARCHES_VERSION => crate::catalog_settings::add_own_searches(connection)?,
        _ => {}
    }
    if version == CLOSED_CATALOG_VERSION {
        crate::circulation_columns::add_closed_catalog_columns(connection)?;
    }
    if version == ACCOUNT_SERVICES_VERSION {
        crate::circulation_columns::add_account_services_columns(connection)?;
    }
    if version == SIGN_IN_WITH_VERSION {
        crate::circulation_columns::add_sign_in_with_column(connection)?;
    }
    if version == CARD_AND_SAVINGS_VERSION {
        crate::circulation_columns::add_card_and_savings_columns(connection)?;
    }
    if version == PICKUP_CHOICE_VERSION {
        crate::circulation_columns::add_pickup_choice_column(connection)?;
    }
    if version == RESTRICTED_PAGES_VERSION {
        crate::contents::add_restricted_column(connection)?;
    }
    if version == LIBRARY_NETWORKS_VERSION {
        crate::circulation_columns::add_library_networks_column(connection)?;
    }
    if version == PASSWORD_RESET_VERSION {
        crate::circulation_columns::add_password_reset_columns(connection)?;
    }
    if version == SELF_REGISTRATION_VERSION {
        crate::circulation_columns::add_self_registration_columns(connection)?;
    }
    if version == REGISTRATION_MARKS_VERSION {
        crate::self_registration::add_mark_columns(connection)?;
    }
    if version == PATRON_SIGHT_VERSION {
        crate::circulation_columns::add_patron_sight_columns(connection)?;
    }
    if version == LAST_BORROWERS_VERSION {
        crate::circulation_columns::add_last_borrowers_columns(connection)?;
    }
    if version == PATRON_ACTIVITY_VERSION {
        crate::circulation_columns::add_patron_activity_columns(connection)?;
    }
    if version == SEARCH_ORDER_VERSION {
        crate::circulation_columns::add_search_order_columns(connection)?;
    }
    if version == PART_ORDER_VERSION {
        crate::circulation_columns::add_part_order_column(connection)?;
    }
    if version == ORGANIZATION_CODE_VERSION {
        crate::circulation_columns::add_organization_code_column(connection)?;
    }
    if version == SUGGESTION_CHOICES_VERSION {
        crate::circulation_columns::add_suggestion_choice_columns(connection)?;
    }
    if version == BORROW_DAYS_VERSION {
        crate::circulation_columns::add_borrow_days_column(connection)?;
    }
    if version == SUGGESTION_MAILS_VERSION {
        crate::circulation_columns::add_suggestion_mail_columns(connection)?;
    }
    if version == SUGGESTION_RULES_VERSION {
        crate::circulation_columns::add_suggestion_rule_columns(connection)?;
    }
    if version == PORTAL_REQUESTS_VERSION {
        crate::circulation_columns::add_portal_request_columns(connection)?;
    }
    if version == SERIAL_CHOICES_VERSION {
        crate::circulation_columns::add_serial_choice_columns(connection)?;
    }
    if version == REQUEST_NOTICES_VERSION {
        crate::circulation_columns::add_request_notice_columns(connection)?;
    }
    if version == PRINTING_CHOICES_VERSION {
        crate::circulation_columns::add_printing_choice_columns(connection)?;
    }
    crate::interlibrary::columns::add(connection, version)?;
    crate::online_collection::add_columns(connection, version)?;
    if version == HARVEST_COLUMNS_VERSION {
        crate::harvest_sources::add_columns(connection)?;
    }
    crate::repository::add_columns(connection, version)?;
    loan_columns::add(connection, version)
}

#[path = "schema_backfills.rs"]
mod backfills;

#[path = "schema_loan_columns.rs"]
mod loan_columns;

#[path = "schema_network.rs"]
mod network;

#[path = "schema_opening.rs"]
mod opening;

#[cfg(test)]
#[path = "schema_import_tests.rs"]
mod import_tests;

#[cfg(test)]
#[path = "schema_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "schema_catalog_tests.rs"]
mod catalog_tests;
