// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_app::description::concept;
use elzevir_domain::catalog::SubjectKind;
use elzevir_domain::statement::{Description, EntityKind, EntityRef, Statement, Value};
use rusqlite::{Connection, params};

use super::*;
use crate::statements::{read_description, store_description};

#[test]
fn migrations_6_and_7_read_notes_and_audience_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let field = |tag: &[u8; 3], text: &str| Field::Data {
        tag: Tag::new(*tag),
        indicators: *b"  ",
        subfields: vec![Subfield {
            code: b'a',
            value: text.as_bytes().to_vec(),
        }],
    };
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![
            field(b"245", "Dom Casmurro"),
            field(b"500", "Inclui índice."),
            field(b"521", "Ensino médio."),
        ],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute_batch(include_str!("../tests/data/rewind_repository.sql"))
        .unwrap();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    connection
        .execute_batch(
            "DROP TABLE import_identities; DROP TABLE board_notes; DROP TABLE notice_texts; DROP TABLE hold_notice_preferences; DROP TABLE daily_runs; DROP TABLE notice_items; DROP TABLE notices; DROP TABLE overdue_notice_rules; DROP TABLE ended_holds; DROP TABLE holds; DROP TABLE account_offsets; DROP TABLE account_lines; DROP TABLE patron_restrictions; DROP TABLE transfers; DROP TABLE returned_loans; DROP TABLE loans; DROP TABLE calendar_dates; DROP TABLE calendar_annual; DROP TABLE calendar_weekly; DROP TABLE circulation_rules; DROP TABLE patrons; DROP TABLE patron_categories; DROP INDEX audit_imports; DROP TABLE saved_list_families; DROP TABLE saved_lists; DROP INDEX audit_by_actor; DROP INDEX audit_by_kind; DROP INDEX audit_entities_by_seq; DROP TABLE instance_notes; ALTER TABLE works DROP COLUMN audience;
             DROP INDEX works_in_listing; DROP INDEX hubs_in_listing; ALTER TABLE works DROP COLUMN sort_key; ALTER TABLE hubs DROP COLUMN sort_key; ALTER TABLE audit_log DROP COLUMN actor; DROP INDEX agents_by_heading; DROP INDEX subjects_by_heading; DROP TABLE koha_type_statements; ALTER TABLE circulation_policies ADD COLUMN code TEXT; UPDATE circulation_policies SET code = COALESCE((SELECT code FROM koha_codes WHERE kind = 4 AND local_id = circulation_policies.id), 'P' || id); ALTER TABLE circulation_policies RENAME COLUMN name TO description; ALTER TABLE circulation_policies RENAME TO item_types; ALTER TABLE items RENAME COLUMN policy_id TO item_type; DELETE FROM koha_codes WHERE kind = 4; ALTER TABLE branches ADD COLUMN code TEXT; UPDATE branches SET code = COALESCE((SELECT code FROM koha_codes WHERE kind = 1 AND local_id = branches.id), 'B' || id); ALTER TABLE items ADD COLUMN location INTEGER REFERENCES terms (id); ALTER TABLE items ADD COLUMN collection INTEGER REFERENCES terms (id); INSERT OR IGNORE INTO terms (vocabulary, code, label) SELECT 3, k.code, p.name FROM sublocations p JOIN koha_codes k ON k.kind = 2 AND k.local_id = p.id; INSERT OR IGNORE INTO terms (vocabulary, code, label) SELECT 4, k.code, p.name FROM collections p JOIN koha_codes k ON k.kind = 3 AND k.local_id = p.id; UPDATE items SET location = (SELECT t.id FROM terms t JOIN koha_codes k ON k.kind = 2 AND k.code = t.code WHERE t.vocabulary = 3 AND k.local_id = items.sublocation_id), collection = (SELECT t.id FROM terms t JOIN koha_codes k ON k.kind = 3 AND k.code = t.code WHERE t.vocabulary = 4 AND k.local_id = items.collection_id); ALTER TABLE items DROP COLUMN sublocation_id; ALTER TABLE items DROP COLUMN collection_id; DROP TABLE sublocations; DROP TABLE collections; DROP TABLE koha_codes; ALTER TABLE branches DROP COLUMN address; ALTER TABLE branches DROP COLUMN phone; ALTER TABLE branches DROP COLUMN email; ALTER TABLE branches DROP COLUMN url; ALTER TABLE hubs ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; ALTER TABLE works ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; ALTER TABLE instances ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; ALTER TABLE items ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; DROP TABLE entity_classes; DROP TABLE statements; DROP TABLE lc_concepts; DROP TABLE ontology_names; DROP TABLE subject_identifiers; ALTER TABLE subjects DROP COLUMN name_parts; DROP TABLE contribution_identifiers; ALTER TABLE contributions DROP COLUMN role_term; ALTER TABLE agents DROP COLUMN name_parts; DROP INDEX subjects_identity; ALTER TABLE subjects DROP COLUMN subdivisions; CREATE UNIQUE INDEX subjects_identity ON subjects (kind, heading, coalesce(thesaurus, 0)); ALTER TABLE works ADD COLUMN material_type INTEGER; ALTER TABLE instances ADD COLUMN material_type INTEGER; ALTER TABLE subjects DROP COLUMN row_version; ALTER TABLE agents DROP COLUMN row_version; ALTER TABLE instances DROP COLUMN opac_hidden; DROP TABLE audit_entities; ALTER TABLE audit_log DROP COLUMN at; PRAGMA user_version = 5;",
        )
        .unwrap();
    migrate(&mut connection).unwrap();
    let read = |sql: &str| -> String { connection.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(read("SELECT text FROM instance_notes"), "Inclui índice.");
    assert_eq!(read("SELECT audience FROM works"), "Ensino médio");
    let description = |entity, id| read_description(&connection, EntityRef { entity, id }).unwrap();
    let work = description(EntityKind::Work, 1);
    assert_eq!(work.classes, ["Text", "Monograph"]);
    assert_eq!(work.statements, [concept("content", "contentTypes", "txt")]);
    assert_eq!(
        description(EntityKind::Instance, 1).statements,
        [concept("issuance", "issuance", "mono")]
    );
}

#[test]
fn migration_18_reads_the_other_titles_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let field = |tag: &[u8; 3], indicators: &[u8; 2], text: &str| Field::Data {
        tag: Tag::new(*tag),
        indicators: *indicators,
        subfields: vec![Subfield {
            code: b'a',
            value: text.as_bytes().to_vec(),
        }],
    };
    let mut source = Vec::new();
    let record = Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![
            field(b"245", b"10", "Dom Casmurro"),
            field(b"246", b"3 ", "Capitu"),
            field(b"246", b"18", "D. Casmurro"),
        ],
    };
    record.write_iso2709(&mut source).unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, TITLES_VERSION - 1);
    migrate(&mut connection).unwrap();
    let titles = |entity| {
        read_description(&connection, EntityRef { entity, id: 1 })
            .unwrap()
            .statements
            .into_iter()
            .filter(elzevir_domain::statement::is_other_title)
            .count()
    };
    assert_eq!(
        (titles(EntityKind::Work), titles(EntityKind::Instance)),
        (1, 1)
    );
    // Titles a record already has are not added again.
    backfill_from_source(&connection, source_titles).unwrap();
    assert_eq!(
        (titles(EntityKind::Work), titles(EntityKind::Instance)),
        (1, 1)
    );
}

#[test]
fn migration_19_reads_the_typed_notes_from_the_source_record() {
    use elzevir_app::description::typed_notes;
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let field = |tag: &[u8; 3], text: &str| Field::Data {
        tag: Tag::new(*tag),
        indicators: *b"  ",
        subfields: vec![Subfield {
            code: b'a',
            value: text.as_bytes().to_vec(),
        }],
    };
    let mut source = Vec::new();
    let record = Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![
            field(b"245", "Dom Casmurro"),
            field(b"504", "Inclui bibliografia."),
            field(b"546", "Em português."),
            field(b"561", "Doação."),
        ],
    };
    record.write_iso2709(&mut source).unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, TYPED_NOTES_VERSION - 1);
    migrate(&mut connection).unwrap();
    let description = |entity| read_description(&connection, EntityRef { entity, id: 1 }).unwrap();
    let (work, instance) = (
        description(EntityKind::Work),
        description(EntityKind::Instance),
    );
    let texts = |descriptions: &[&_]| -> Vec<String> {
        let notes = typed_notes(descriptions).into_iter();
        notes.map(|note| note.text).collect()
    };
    assert_eq!(texts(&[&work]), ["Em português."]);
    assert_eq!(texts(&[&instance]), ["Inclui bibliografia."]);
    assert!(
        instance
            .statements
            .iter()
            .any(|statement| statement.property == "custodialHistory")
    );
}

#[test]
fn migration_130_reads_a_serials_numbering_and_former_frequency_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let field = |tag: &[u8; 3], indicators: &[u8; 2], text: &str| Field::Data {
        tag: Tag::new(*tag),
        indicators: *indicators,
        subfields: vec![Subfield {
            code: b'a',
            value: text.as_bytes().to_vec(),
        }],
    };
    let mut source = Vec::new();
    let record = Record {
        leader: *b"00000nas a2200000   4500",
        fields: vec![
            field(b"245", b"00", "Revista fictícia"),
            field(b"321", b"  ", "Trimestral"),
            field(b"362", b"0 ", "v. 1, n. 1 (2001)-"),
            field(b"362", b"1 ", "Suspensa em 2005."),
        ],
    };
    record.write_iso2709(&mut source).unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, NUMBERING_VERSION - 1);
    // Up to this step only: the rewind leaves the circulation tables of an older schema,
    // which a later migration that rebuilds the notices does not find.
    migrate_range(
        &mut connection,
        NUMBERING_VERSION - 1,
        NUMBERING_VERSION,
        false,
    )
    .unwrap();
    let instance = read_description(
        &connection,
        EntityRef {
            entity: EntityKind::Instance,
            id: 1,
        },
    )
    .unwrap();
    let properties: Vec<&str> = instance
        .statements
        .iter()
        .map(|statement| statement.property.as_str())
        .filter(|property| ["firstIssue", "lastIssue", "note", "frequency"].contains(property))
        .collect();
    assert_eq!(properties, ["firstIssue", "note", "frequency"]);
    // Statements a record already has are not added again.
    backfill_from_source(&connection, source_numbering).unwrap();
    let again = read_description(
        &connection,
        EntityRef {
            entity: EntityKind::Instance,
            id: 1,
        },
    )
    .unwrap();
    assert_eq!(again, instance);
}

#[test]
fn migration_20_keeps_every_place_and_the_manufacture_but_not_over_an_edit() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let subfield = |code: u8, value: &str| Subfield {
        code,
        value: value.as_bytes().to_vec(),
    };
    let mut source = Vec::new();
    let record = Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![
            Field::Data {
                tag: Tag::new(*b"245"),
                indicators: *b"10",
                subfields: vec![subfield(b'a', "Dom Casmurro")],
            },
            Field::Data {
                tag: Tag::new(*b"260"),
                indicators: *b"  ",
                subfields: vec![
                    subfield(b'a', "São Paulo :"),
                    subfield(b'a', "Curitiba :"),
                    subfield(b'b', "EdUSP :"),
                    subfield(b'b', "FAPESP,"),
                    subfield(b'c', "2000"),
                    subfield(b'f', "(Gráfica)"),
                ],
            },
        ],
    };
    record.write_iso2709(&mut source).unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    // As part 5c found it: the first place, and a publisher edited since the import.
    connection
        .execute(
            "UPDATE instances SET place = 'São Paulo', publisher = 'Editada' WHERE id = 1",
            [],
        )
        .unwrap();
    rewind(&connection, PROVISION_VERSION - 1);
    migrate(&mut connection).unwrap();
    let (place, publisher): (String, String) = connection
        .query_row(
            "SELECT place, publisher FROM instances WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (place.as_str(), publisher.as_str()),
        ("São Paulo ; Curitiba", "Editada")
    );
    let instance = read_description(
        &connection,
        EntityRef {
            entity: EntityKind::Instance,
            id: 1,
        },
    )
    .unwrap();
    assert!(
        instance
            .statements
            .iter()
            .any(elzevir_domain::statement::is_other_provision)
    );
}

#[test]
fn migration_21_reads_series_and_related_works_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let data = |tag: [u8; 3], indicators: [u8; 2], value: &str| Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: vec![Subfield {
            code: b'a',
            value: value.as_bytes().to_vec(),
        }],
    };
    let mut source = Vec::new();
    let record = Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![
            data(*b"245", *b"10", "Dom Casmurro"),
            data(*b"740", *b"02", "O Alienista"),
            data(*b"830", *b" 0", "Grandes vultos"),
        ],
    };
    record.write_iso2709(&mut source).unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, RELATIONS_VERSION - 1);
    migrate(&mut connection).unwrap();
    let work = read_description(
        &connection,
        EntityRef {
            entity: EntityKind::Work,
            id: 1,
        },
    )
    .unwrap();
    let relations = work
        .statements
        .iter()
        .filter(|statement| statement.property == "relation")
        .count();
    assert_eq!(relations, 2);
}

#[test]
fn migration_22_reads_coverage_parts_and_locations_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let data = |tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]| Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    };
    let mut source = Vec::new();
    let record = Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![
            data(*b"041", *b"1 ", &[(b'a', "por"), (b'h', "fre")]),
            data(*b"043", *b"  ", &[(b'a', "s-bl---")]),
            data(*b"245", *b"10", &[(b'a', "Dom Casmurro")]),
            data(*b"856", *b"4 ", &[(b'u', "https://x.org/capa.png")]),
        ],
    };
    record.write_iso2709(&mut source).unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, CONTENT_VERSION - 1);
    migrate(&mut connection).unwrap();
    let properties = |entity| {
        read_description(&connection, EntityRef { entity, id: 1 })
            .unwrap()
            .statements
            .into_iter()
            .map(|statement| statement.property)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        properties(EntityKind::Work),
        ["geographicCoverage", "language"]
    );
    assert_eq!(properties(EntityKind::Instance), ["electronicLocator"]);
}

#[test]
fn migration_23_splits_the_extent_but_not_an_edited_one() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let source_of = |extent: &str| {
        let mut source = Vec::new();
        Record {
            leader: *b"00000nam a2200000   4500",
            fields: vec![
                Field::Data {
                    tag: Tag::new(*b"245"),
                    indicators: *b"10",
                    subfields: vec![Subfield {
                        code: b'a',
                        value: b"Dom Casmurro".to_vec(),
                    }],
                },
                Field::Data {
                    tag: Tag::new(*b"300"),
                    indicators: *b"  ",
                    subfields: [(b'a', extent), (b'b', "il. ;"), (b'c', "19 cm.")]
                        .iter()
                        .map(|(code, value)| Subfield {
                            code: *code,
                            value: value.as_bytes().to_vec(),
                        })
                        .collect(),
                },
            ],
        }
        .write_iso2709(&mut source)
        .unwrap();
        source
    };
    let (_dir, mut connection) = catalog();
    connection
        .execute_batch(
            "INSERT INTO instances (id, work_id, title) VALUES (2, 1, 'Dom Casmurro');
             INSERT INTO source_records (instance_id, format, record) VALUES (2, 1, x'00');
             UPDATE instances SET extent = '195 p. : il. ; 19 cm.' WHERE id = 1;
             UPDATE instances SET extent = 'Editada' WHERE id = 2;",
        )
        .unwrap();
    for id in [1, 2] {
        connection
            .execute(
                "UPDATE source_records SET record = ?2 WHERE instance_id = ?1",
                params![id, source_of("195 p. :")],
            )
            .unwrap();
    }
    rewind(&connection, PHYSICAL_VERSION - 1);
    migrate(&mut connection).unwrap();
    let read = |id: i64| {
        let extent: Option<String> = connection
            .query_row("SELECT extent FROM instances WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .unwrap();
        let statements = read_description(
            &connection,
            EntityRef {
                entity: EntityKind::Instance,
                id,
            },
        )
        .unwrap()
        .statements
        .len();
        (extent, statements)
    };
    assert_eq!(read(1), (Some("195 p.".to_owned()), 2));
    assert_eq!(read(2), (Some("Editada".to_owned()), 0));
}

#[test]
fn migration_24_reads_the_admin_metadata_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![
            Field::Control {
                tag: Tag::new(*b"001"),
                value: b"42".to_vec(),
            },
            Field::Data {
                tag: Tag::new(*b"245"),
                indicators: *b"10",
                subfields: vec![Subfield {
                    code: b'a',
                    value: b"Dom Casmurro".to_vec(),
                }],
            },
        ],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, ADMIN_VERSION - 1);
    migrate(&mut connection).unwrap();
    let instance = read_description(
        &connection,
        EntityRef {
            entity: EntityKind::Instance,
            id: 1,
        },
    )
    .unwrap();
    assert!(
        instance
            .statements
            .iter()
            .any(|statement| statement.property == "adminMetadata")
    );
}

#[test]
fn migration_31_adds_the_conventions_of_the_leader_to_the_admin_metadata() {
    use elzevir_marc::{Field, Record};
    let source = |leader: &[u8; 24]| {
        let mut bytes = Vec::new();
        Record {
            leader: *leader,
            fields: vec![Field::Control {
                tag: elzevir_marc::Tag::new(*b"001"),
                value: b"42".to_vec(),
            }],
        }
        .write_iso2709(&mut bytes)
        .unwrap();
        bytes
    };
    let (_dir, mut connection) = catalog();
    let instance = EntityRef {
        entity: EntityKind::Instance,
        id: 1,
    };
    // The administrative metadata as stored before: Leader/18 was not read.
    let (_, before) = source_admin(&source(b"00000nam a2200000   4500")).unwrap();
    store_description(
        &connection,
        instance,
        &Description {
            classes: Vec::new(),
            statements: before,
        },
    )
    .unwrap();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source(b"00000nam a2200000 a 4500")],
        )
        .unwrap();
    rewind(&connection, LEADER_CONVENTIONS_VERSION - 1);
    migrate(&mut connection).unwrap();
    let (_, wanted) = source_admin(&source(b"00000nam a2200000 a 4500")).unwrap();
    let admin: Vec<Statement> = read_description(&connection, instance)
        .unwrap()
        .statements
        .into_iter()
        .filter(|s| s.property == "adminMetadata")
        .collect();
    assert_eq!(admin, wanted);
}

#[test]
fn migration_35_reads_the_forms_of_the_work_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![Field::Data {
            tag: Tag::new(*b"380"),
            indicators: *b"  ",
            subfields: vec![Subfield {
                code: b'a',
                value: "Ficção".as_bytes().to_vec(),
            }],
        }],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, FORMS_VERSION - 1);
    migrate(&mut connection).unwrap();
    let work = read_description(
        &connection,
        EntityRef {
            entity: EntityKind::Work,
            id: 1,
        },
    )
    .unwrap();
    let (wanted, _) = source_forms(&source).unwrap();
    assert_eq!(wanted.len(), 1);
    assert!(wanted.iter().all(|s| work.statements.contains(s)));
}

#[test]
fn migration_34_reads_the_time_periods_and_national_numbers_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let subfield = |code: u8, value: &str| Subfield {
        code,
        value: value.as_bytes().to_vec(),
    };
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![
            Field::Data {
                tag: Tag::new(*b"016"),
                indicators: *b"7 ",
                subfields: vec![subfield(b'a', "0000391964"), subfield(b'2', "BR-RjBN")],
            },
            Field::Data {
                tag: Tag::new(*b"045"),
                indicators: *b"  ",
                subfields: vec![subfield(b'a', "x9x9")],
            },
        ],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, PERIODS_VERSION - 1);
    migrate(&mut connection).unwrap();
    let read = |entity| {
        read_description(&connection, EntityRef { entity, id: 1 })
            .unwrap()
            .statements
    };
    let (work, instance) = source_periods_and_numbers(&source).unwrap();
    assert_eq!((work.len(), instance.len()), (1, 1));
    let (stored_work, stored_instance) = (read(EntityKind::Work), read(EntityKind::Instance));
    assert!(work.iter().all(|s| stored_work.contains(s)));
    assert!(instance.iter().all(|s| stored_instance.contains(s)));
}

#[test]
fn the_cancelled_numbers_are_read_from_the_source_record_once() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![Field::Data {
            tag: Tag::new(*b"020"),
            indicators: *b"  ",
            subfields: vec![Subfield {
                code: b'z',
                value: b"0804429570".to_vec(),
            }],
        }],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    let (_, wanted) = source_cancelled(&source).unwrap();
    assert_eq!(wanted.len(), 1);
    for _ in 0..2 {
        // It changes no table: only the version goes back.
        connection
            .pragma_update(None, "user_version", CANCELLED_VERSION - 1)
            .unwrap();
        migrate(&mut connection).unwrap();
        let instance = EntityRef {
            entity: EntityKind::Instance,
            id: 1,
        };
        let stored = read_description(&connection, instance).unwrap().statements;
        assert_eq!(stored.iter().filter(|s| **s == wanted[0]).count(), 1);
    }
}

#[test]
fn migration_33_reads_the_positions_of_a_book_from_the_source_record() {
    use elzevir_marc::{Field, Record, Tag};
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![Field::Control {
            tag: Tag::new(*b"008"),
            value: b"250321s1995    bl ac  j bd   111 1bpor d".to_vec(),
        }],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, BOOKS_VERSION - 1);
    migrate(&mut connection).unwrap();
    let work = read_description(
        &connection,
        EntityRef {
            entity: EntityKind::Work,
            id: 1,
        },
    )
    .unwrap();
    let (wanted, _) = source_books(&source).unwrap();
    assert_eq!(wanted.len(), 10);
    assert!(
        wanted
            .iter()
            .all(|statement| work.statements.contains(statement))
    );
}

#[test]
fn migration_32_reads_the_classifications_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let subfield = |code: u8, value: &str| Subfield {
        code,
        value: value.as_bytes().to_vec(),
    };
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![
            Field::Data {
                tag: Tag::new(*b"080"),
                indicators: *b"  ",
                subfields: vec![subfield(b'a', "316.7")],
            },
            Field::Data {
                tag: Tag::new(*b"082"),
                indicators: *b"04",
                subfields: vec![subfield(b'a', "320.5"), subfield(b'2', "23")],
            },
        ],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, CLASSIFICATIONS_VERSION - 1);
    migrate(&mut connection).unwrap();
    let work = read_description(
        &connection,
        EntityRef {
            entity: EntityKind::Work,
            id: 1,
        },
    )
    .unwrap();
    // The UDC whole; of the DDC, the rest of the field (the number is the Work's own).
    let (wanted, _) = source_classification(&source).unwrap();
    let classifications: Vec<Statement> = work
        .statements
        .into_iter()
        .filter(|s| s.property == "classification")
        .collect();
    assert_eq!(classifications, wanted);
    assert_eq!(classifications.len(), 2);
}

#[test]
fn migration_25_reads_the_coded_publication_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![
            Field::Control {
                tag: Tag::new(*b"008"),
                value: b"870910r19849999bl            000 0 por d".to_vec(),
            },
            Field::Data {
                tag: Tag::new(*b"245"),
                indicators: *b"10",
                subfields: vec![Subfield {
                    code: b'a',
                    value: b"Dom Casmurro".to_vec(),
                }],
            },
        ],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, FIXED_VERSION - 1);
    migrate(&mut connection).unwrap();
    let properties = |entity| {
        read_description(&connection, EntityRef { entity, id: 1 })
            .unwrap()
            .statements
            .into_iter()
            .map(|statement| statement.property)
            .collect::<Vec<_>>()
    };
    assert_eq!(properties(EntityKind::Work), ["originDate"]);
    assert_eq!(properties(EntityKind::Instance), ["provisionActivity"]);
}

#[test]
fn migration_26_reads_the_statement_of_responsibility_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![Field::Data {
            tag: Tag::new(*b"245"),
            indicators: *b"10",
            subfields: vec![
                Subfield {
                    code: b'a',
                    value: b"Dom Casmurro /".to_vec(),
                },
                Subfield {
                    code: b'c',
                    value: b"Machado de Assis.".to_vec(),
                },
            ],
        }],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, RESPONSIBILITY_VERSION - 1);
    migrate(&mut connection).unwrap();
    let instance = read_description(
        &connection,
        EntityRef {
            entity: EntityKind::Instance,
            id: 1,
        },
    )
    .unwrap();
    assert_eq!(
        instance.statements,
        [Statement {
            property: "responsibilityStatement".to_owned(),
            value: Value::Literal {
                text: "Machado de Assis".to_owned(),
                language: None,
            },
        }]
    );
}

#[test]
fn migration_27_reads_what_the_subdivisions_name_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let subfield = |code: u8, value: &str| Subfield {
        code,
        value: value.as_bytes().to_vec(),
    };
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![Field::Data {
            tag: Tag::new(*b"650"),
            indicators: *b" 4",
            subfields: vec![subfield(b'a', "Racismo"), subfield(b'z', "Estados Unidos.")],
        }],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute_batch(
            "INSERT INTO subjects (id, kind, heading) VALUES (1, 1, 'Racismo -- Estados Unidos');
             INSERT INTO work_subjects (work_id, position, subject_id) VALUES (1, 0, 1);",
        )
        .unwrap();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, SUBDIVISIONS_VERSION - 1);
    migrate(&mut connection).unwrap();
    let subdivisions: String = connection
        .query_row(
            "SELECT s.subdivisions FROM work_subjects ws JOIN subjects s ON s.id = ws.subject_id
             WHERE ws.work_id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(subdivisions, SubjectKind::Place.code().to_string());
}

#[test]
fn migration_28_reads_the_name_parts_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let subfield = |code: u8, value: &str| Subfield {
        code,
        value: value.as_bytes().to_vec(),
    };
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![Field::Data {
            tag: Tag::new(*b"100"),
            indicators: *b"1 ",
            subfields: vec![
                subfield(b'a', "Assis, Machado de,"),
                subfield(b'd', "1839-1908."),
            ],
        }],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute_batch(
            "INSERT INTO agents (id, kind, heading) VALUES (1, 1, 'Assis, Machado de, 1839-1908');
             INSERT INTO contributions (work_id, position, agent_id, is_primary)
                 VALUES (1, 0, 1, 1);",
        )
        .unwrap();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, NAME_PARTS_VERSION - 1);
    migrate(&mut connection).unwrap();
    let parts: String = connection
        .query_row("SELECT name_parts FROM agents WHERE id = 1", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(parts, "3@19");
}

#[test]
fn migration_29_reads_the_authority_links_and_relator_terms_from_the_source_record() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let subfield = |code: u8, value: &str| Subfield {
        code,
        value: value.as_bytes().to_vec(),
    };
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![Field::Data {
            tag: Tag::new(*b"100"),
            indicators: *b"1 ",
            subfields: vec![
                subfield(b'a', "Assis, Machado de,"),
                subfield(b'e', "autor"),
                subfield(b'0', "http://id.loc.gov/authorities/names/n80022867"),
                subfield(b'1', "http://viaf.org/viaf/49225025"),
                subfield(b'4', "aut"),
            ],
        }],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    connection
        .execute_batch(
            "INSERT INTO agents (id, kind, heading) VALUES (1, 1, 'Assis, Machado de');
             INSERT INTO contributions (work_id, position, agent_id, is_primary)
                 VALUES (1, 0, 1, 1);",
        )
        .unwrap();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, AGENT_IDENTIFIERS_VERSION - 1);
    migrate(&mut connection).unwrap();
    let term: Option<String> = connection
        .query_row(
            "SELECT role_term FROM contributions WHERE work_id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(term.as_deref(), Some("autor"));
    let links: Vec<(u8, String)> = connection
        .prepare(
            "SELECT kind, value FROM contribution_identifiers
             WHERE work_id = 1 AND contribution = 0 ORDER BY position",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        links,
        [
            (
                1,
                "http://id.loc.gov/authorities/names/n80022867".to_owned()
            ),
            (2, "http://viaf.org/viaf/49225025".to_owned()),
        ]
    );
}

#[test]
fn migration_30_tells_an_organization_subject_from_a_person_and_reads_its_parts_and_links() {
    use elzevir_marc::{Field, Record, Subfield, Tag};
    let subfield = |code: u8, value: &str| Subfield {
        code,
        value: value.as_bytes().to_vec(),
    };
    let mut source = Vec::new();
    Record {
        leader: *b"00000nam a2200000   4500",
        fields: vec![Field::Data {
            tag: Tag::new(*b"610"),
            indicators: *b"14",
            subfields: vec![
                subfield(b'a', "Brasil."),
                subfield(b'b', "Senado Federal"),
                subfield(b'0', "http://id.loc.gov/authorities/names/n79059917"),
            ],
        }],
    }
    .write_iso2709(&mut source)
    .unwrap();
    let (_dir, mut connection) = catalog();
    // Before migration 30, any name as subject had kind 3.
    connection
        .execute_batch(
            "INSERT INTO subjects (id, kind, heading) VALUES (1, 3, 'Brasil. Senado Federal');
             INSERT INTO work_subjects (work_id, position, subject_id) VALUES (1, 0, 1);",
        )
        .unwrap();
    connection
        .execute(
            "UPDATE source_records SET record = ?1 WHERE instance_id = 1",
            params![source],
        )
        .unwrap();
    rewind(&connection, SUBJECT_AGENTS_VERSION - 1);
    migrate(&mut connection).unwrap();
    let (kind, parts): (u8, String) = connection
        .query_row(
            "SELECT s.kind, s.name_parts FROM work_subjects ws
             JOIN subjects s ON s.id = ws.subject_id WHERE ws.work_id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(kind, SubjectKind::Organization.code());
    assert_eq!(parts, "5@8");
    let link: (u8, String) = connection
        .query_row(
            "SELECT kind, value FROM subject_identifiers WHERE work_id = 1 AND subject = 0",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        link,
        (
            1,
            "http://id.loc.gov/authorities/names/n79059917".to_owned()
        )
    );
}

/// Takes a catalog back to schema `version`, undoing the migrations after it that change
/// tables, so they can run again as on a database stored before them.
#[test]
fn migration_36_keeps_a_digital_edition_as_electronic_and_drops_the_category() {
    let (_dir, mut connection) = catalog();
    rewind(&connection, NO_CATEGORY_VERSION - 1);
    connection
        .execute_batch(
            "UPDATE works SET material_type = 1; UPDATE instances SET material_type = 7;",
        )
        .unwrap();
    migrate(&mut connection).unwrap();
    let instance = EntityRef {
        entity: EntityKind::Instance,
        id: 1,
    };
    let classes = read_description(&connection, instance).unwrap().classes;
    assert!(classes.contains(&"Electronic".to_owned()), "{classes:?}");
    for table in ["works", "instances"] {
        let category: i64 = connection
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM pragma_table_info('{table}')
                     WHERE name = 'material_type'"
                ),
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(category, 0, "{table}");
    }
}

fn rewind(connection: &Connection, version: i64) {
    connection
        .execute_batch(include_str!("../tests/data/rewind_repository.sql"))
        .unwrap();
    connection
        .execute_batch("DROP TABLE IF EXISTS import_identities")
        .unwrap();
    if version < WORK_LISTS_VERSION {
        connection
            .execute_batch(
                "DROP TABLE board_notes; DROP TABLE notice_texts; DROP TABLE hold_notice_preferences; DROP TABLE daily_runs; DROP TABLE notice_items; DROP TABLE notices; DROP TABLE overdue_notice_rules; DROP TABLE ended_holds; DROP TABLE holds; DROP TABLE account_offsets; DROP TABLE account_lines; DROP TABLE patron_restrictions; DROP TABLE transfers; DROP TABLE returned_loans; DROP TABLE loans; DROP TABLE calendar_dates; DROP TABLE calendar_annual; DROP TABLE calendar_weekly; DROP TABLE circulation_rules; DROP TABLE patrons; DROP TABLE patron_categories; DROP INDEX audit_imports; DROP TABLE saved_list_families; DROP TABLE saved_lists; DROP INDEX audit_by_actor; DROP INDEX audit_by_kind;
                 DROP INDEX audit_entities_by_seq;",
            )
            .unwrap();
    }
    if version < SUBJECT_VERSION {
        connection
            .execute_batch("ALTER TABLE subjects DROP COLUMN row_version;")
            .unwrap();
    }
    if version < AGENT_VERSION {
        connection
            .execute_batch("ALTER TABLE agents DROP COLUMN row_version;")
            .unwrap();
    }
    if version < OPAC_HIDDEN_VERSION {
        connection
            .execute_batch("ALTER TABLE instances DROP COLUMN opac_hidden;")
            .unwrap();
    }
    if version < HISTORY_VERSION {
        connection
            .execute_batch(
                "DROP TABLE audit_entities;
                 ALTER TABLE audit_log DROP COLUMN at;",
            )
            .unwrap();
    }
    if version < NO_CATEGORY_VERSION {
        connection
            .execute_batch(
                "ALTER TABLE works ADD COLUMN material_type INTEGER;
                 ALTER TABLE instances ADD COLUMN material_type INTEGER;",
            )
            .unwrap();
    }
    if version < SUBJECT_AGENTS_VERSION {
        connection
            .execute_batch(
                "DROP TABLE subject_identifiers;
                 ALTER TABLE subjects DROP COLUMN name_parts;",
            )
            .unwrap();
    }
    if version < AGENT_IDENTIFIERS_VERSION {
        connection
            .execute_batch(
                "DROP TABLE contribution_identifiers;
                 ALTER TABLE contributions DROP COLUMN role_term;",
            )
            .unwrap();
    }
    if version < NAME_PARTS_VERSION {
        connection
            .execute_batch("ALTER TABLE agents DROP COLUMN name_parts;")
            .unwrap();
    }
    if version < SUBDIVISIONS_VERSION {
        connection
            .execute_batch(
                "DROP INDEX subjects_identity;
                 ALTER TABLE subjects DROP COLUMN subdivisions;
                 CREATE UNIQUE INDEX subjects_identity
                     ON subjects (kind, heading, coalesce(thesaurus, 0));",
            )
            .unwrap();
    }
    connection
        .pragma_update(None, "user_version", version)
        .unwrap();
}

fn catalog() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let connection = open_writer(&dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Unit');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Policy');
             INSERT INTO works (id, title) VALUES (1, 'Dom Casmurro');
             INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Dom Casmurro');
             INSERT INTO instance_identifiers (instance_id, position, kind, value)
                 VALUES (1, 0, 1, '9788535910667');
             INSERT INTO source_records (instance_id, format, record) VALUES (1, 1, x'00');",
        )
        .unwrap();
    (dir, connection)
}

fn item(connection: &Connection, instance: i64, barcode: Option<&str>) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id)
         VALUES (?1, ?2, 1, 1, 1)",
        params![instance, barcode],
    )
}

#[test]
fn deleting_what_is_in_use_is_refused() {
    let (_dir, connection) = catalog();
    item(&connection, 1, Some("1511")).unwrap();
    assert!(
        connection
            .execute("DELETE FROM works WHERE id = 1", [])
            .is_err()
    );
    assert!(
        connection
            .execute("DELETE FROM instances WHERE id = 1", [])
            .is_err()
    );
    assert!(
        connection
            .execute("DELETE FROM branches WHERE id = 1", [])
            .is_err()
    );
    assert!(
        connection
            .execute("DELETE FROM circulation_policies WHERE id = 1", [])
            .is_err()
    );
}

#[test]
fn deleting_an_instance_without_items_takes_its_identifiers_and_source() {
    let (_dir, connection) = catalog();
    connection
        .execute("DELETE FROM instances WHERE id = 1", [])
        .unwrap();
    for table in ["instance_identifiers", "source_records"] {
        let count: i64 = connection
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0, "{table}");
    }
}

#[test]
fn barcodes_are_unique_but_optional() {
    let (_dir, connection) = catalog();
    item(&connection, 1, Some("1511")).unwrap();
    assert!(item(&connection, 1, Some("1511")).is_err());
    item(&connection, 1, None).unwrap();
    item(&connection, 1, None).unwrap();
}

#[test]
fn identities_of_terms_and_subjects() {
    let (_dir, connection) = catalog();
    // The same code in two vocabularies is two terms.
    connection
        .execute_batch(
            "INSERT INTO terms (vocabulary, code, label) VALUES (3, 'REF', 'Reference');
             INSERT INTO terms (id, vocabulary, code, label) VALUES (9, 4, 'REF', 'Reference');",
        )
        .unwrap();
    assert!(
        connection
            .execute(
                "INSERT INTO terms (vocabulary, code, label) VALUES (3, 'REF', 'x')",
                []
            )
            .is_err()
    );
    let subject = |thesaurus: Option<i64>| {
        connection.execute(
            "INSERT INTO subjects (kind, heading, thesaurus) VALUES (1, 'Literatura', ?1)",
            params![thesaurus],
        )
    };
    subject(None).unwrap();
    subject(Some(9)).unwrap();
    assert!(
        subject(None).is_err(),
        "two subjects without thesaurus are the same"
    );
    assert!(subject(Some(9)).is_err());
}

#[test]
fn work_relations_and_hubs_keep_the_graph_consistent() {
    let (_dir, connection) = catalog();
    connection
        .execute_batch(
            "INSERT INTO hubs (id, title) VALUES (1, 'Dom Casmurro');
             UPDATE works SET hub_id = 1 WHERE id = 1;
             INSERT INTO works (id, title, hub_id) VALUES (2, 'Dom Casmurro (inglês)', 1);
             INSERT INTO work_relations (work_id, position, kind, related_work_id)
                 VALUES (2, 0, 1, 1);",
        )
        .unwrap();
    let relate = |from: i64, to: i64| {
        connection.execute(
            "INSERT INTO work_relations (work_id, position, kind, related_work_id)
             VALUES (?1, 1, 1, ?2)",
            params![from, to],
        )
    };
    assert!(relate(1, 1).is_err(), "a Work never relates to itself");
    assert!(relate(1, 99).is_err(), "the related Work must exist");
    assert!(
        connection
            .execute("DELETE FROM works WHERE id = 1", [])
            .is_err(),
        "a Work that others relate to cannot be deleted"
    );
    assert!(
        connection
            .execute("DELETE FROM hubs WHERE id = 1", [])
            .is_err(),
        "a Hub with Works cannot be deleted"
    );
    connection
        .execute("DELETE FROM works WHERE id = 2", [])
        .unwrap();
    let relations: i64 = connection
        .query_row("SELECT count(*) FROM work_relations", [], |row| row.get(0))
        .unwrap();
    assert_eq!(relations, 0, "deleting a Work takes its own relations");
}

#[test]
fn inventory_numbers_may_repeat() {
    let (_dir, connection) = catalog();
    for barcode in ["1", "2"] {
        connection
            .execute(
                "INSERT INTO items (instance_id, barcode, inventory_number, home_branch,
                                    holding_branch, policy_id)
                 VALUES (1, ?1, '2024/0001', 1, 1, 1)",
                params![barcode],
            )
            .unwrap();
    }
}

#[test]
fn extra_is_dropped_only_when_empty() {
    let (_dir, mut connection) = catalog();
    let columns = |connection: &Connection| -> i64 {
        connection
            .query_row(
                "SELECT count(*) FROM pragma_table_info('works') WHERE name = 'extra'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(columns(&connection), 0);
    connection
        .execute_batch(
            "DROP TABLE record_defaults; DROP TABLE instances_to_catalog; DROP TABLE quality_misses; DROP TABLE quality_rules; DROP TABLE quality_settings; DROP TRIGGER opac_rules_item_changed; DROP TRIGGER opac_rules_item_added; DROP TRIGGER opac_rules_item_moved; DROP TRIGGER opac_rules_item_removed; DROP TRIGGER opac_rules_item_removing; DROP TRIGGER opac_rules_deposit_changed; DROP TRIGGER opac_rules_branch_removed; DROP TRIGGER opac_rules_sublocation_removed; DROP TRIGGER opac_rules_collection_removed; DROP TRIGGER opac_rules_policy_removed; DROP VIEW opac_hidden_instances; DROP TABLE module_settings; DROP VIEW opac_hidden_items; DROP TABLE opac_copy_changes; DROP TABLE opac_record_changes; DROP TABLE opac_settings; DROP TABLE opac_exempt_categories; DROP TABLE opac_item_rules;
             DROP TABLE koha_type_statements; ALTER TABLE circulation_policies ADD COLUMN code TEXT; UPDATE circulation_policies SET code = COALESCE((SELECT code FROM koha_codes WHERE kind = 4 AND local_id = circulation_policies.id), 'P' || id); ALTER TABLE circulation_policies RENAME COLUMN name TO description; ALTER TABLE circulation_policies RENAME TO item_types; ALTER TABLE items RENAME COLUMN policy_id TO item_type; DELETE FROM koha_codes WHERE kind = 4; ALTER TABLE branches ADD COLUMN code TEXT; UPDATE branches SET code = COALESCE((SELECT code FROM koha_codes WHERE kind = 1 AND local_id = branches.id), 'B' || id); ALTER TABLE items ADD COLUMN location INTEGER REFERENCES terms (id); ALTER TABLE items ADD COLUMN collection INTEGER REFERENCES terms (id); INSERT OR IGNORE INTO terms (vocabulary, code, label) SELECT 3, k.code, p.name FROM sublocations p JOIN koha_codes k ON k.kind = 2 AND k.local_id = p.id; INSERT OR IGNORE INTO terms (vocabulary, code, label) SELECT 4, k.code, p.name FROM collections p JOIN koha_codes k ON k.kind = 3 AND k.local_id = p.id; UPDATE items SET location = (SELECT t.id FROM terms t JOIN koha_codes k ON k.kind = 2 AND k.code = t.code WHERE t.vocabulary = 3 AND k.local_id = items.sublocation_id), collection = (SELECT t.id FROM terms t JOIN koha_codes k ON k.kind = 3 AND k.code = t.code WHERE t.vocabulary = 4 AND k.local_id = items.collection_id); ALTER TABLE items DROP COLUMN sublocation_id;
             ALTER TABLE items DROP COLUMN collection_id;
             DROP TABLE sublocations; DROP TABLE collections; DROP TABLE koha_codes;
             ALTER TABLE branches DROP COLUMN address; ALTER TABLE branches DROP COLUMN phone;
             ALTER TABLE branches DROP COLUMN email; ALTER TABLE branches DROP COLUMN url;
             ALTER TABLE hubs ADD COLUMN extra TEXT NOT NULL DEFAULT '{}';
             ALTER TABLE works ADD COLUMN extra TEXT NOT NULL DEFAULT '{}';
             ALTER TABLE instances ADD COLUMN extra TEXT NOT NULL DEFAULT '{}';
             ALTER TABLE items ADD COLUMN extra TEXT NOT NULL DEFAULT '{}';
             UPDATE works SET extra = '{\"x\":1}';",
        )
        .unwrap();
    rewind(&connection, 12);
    assert!(migrate(&mut connection).is_err());
    connection
        .execute_batch("UPDATE works SET extra = '{}'")
        .unwrap();
    migrate(&mut connection).unwrap();
    assert_eq!(columns(&connection), 0);
}

#[test]
fn work_link_index_upgrade_is_atomic_and_preserves_repeated_links() {
    use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

    let mut db = Connection::open_in_memory().unwrap();
    migrate_range(&mut db, 0, 60, true).unwrap();
    migrate_range(&mut db, 60, 205, false).unwrap();
    db.execute_batch(
        "INSERT INTO works(id,title) VALUES (1,'Source'),(2,'Target');
         INSERT INTO work_relations(work_id,position,kind,related_work_id)
         VALUES (1,0,1,2),(1,1,1,2),(1,2,257,2),(2,0,3,1);",
    )
    .unwrap();
    let original = crate::digest::database(&db).unwrap();
    let columns = |db: &Connection, index: &str| {
        db.prepare("SELECT name FROM pragma_index_info(?1) ORDER BY seqno")
            .unwrap()
            .query_map([index], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    };
    assert_eq!(
        columns(&db, "work_relations_by_related"),
        ["related_work_id"]
    );

    // Refuse the rebuild after DROP INDEX. Opening the catalog must be retryable.
    db.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
        AuthAction::CreateIndex {
            table_name: "work_relations",
            ..
        } => Authorization::Deny,
        _ => Authorization::Allow,
    }))
    .unwrap();
    assert!(migrate_range(&mut db, 205, 206, false).is_err());
    db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
        .unwrap();
    assert_eq!(
        columns(&db, "work_relations_by_related"),
        ["related_work_id"]
    );
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        205
    );

    migrate_range(&mut db, 205, 206, false).unwrap();
    assert_eq!(
        columns(&db, "work_relations_by_related"),
        ["related_work_id", "work_id", "kind"]
    );
    assert_eq!(crate::digest::database(&db).unwrap(), original);
    check_foreign_keys(&db, 206).unwrap();

    migrate_range(&mut db, 206, 207, false).unwrap();
    // A kind-only lookup has no target to use as the leading index column.
    migrate_range(&mut db, 207, 208, false).unwrap();
    assert_eq!(columns(&db, "work_relations_by_kind"), ["work_id", "kind"]);
    assert_eq!(
        columns(&db, "work_relations_by_related"),
        ["related_work_id", "work_id", "kind"]
    );
    assert_eq!(crate::digest::database(&db).unwrap(), original);
    check_foreign_keys(&db, 208).unwrap();
}
