// SPDX-License-Identifier: GPL-3.0-or-later
//! What no longer fits when an entity comes back is not guessed, and is listed
//! (record-bin.md, items 12 to 15).

use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unused::{AuthorityDeletion, DeletedAuthority};
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::hub_series::{HubToSeries, SeriesVolume};
use elzevir_app::record_bin::{MissingLink, MissingPlace, RestoreRefusal, RestoredItems, Unfit};
use elzevir_app::registries::{RegistryChange, RegistryEntry, RegistryList};
use elzevir_domain::catalog::{
    AgentId, BranchId, CollectionId, HubId, ItemId, SubjectId, SublocationId, WorkId,
};
use elzevir_domain::statement::EntityKind;

use crate::library::{Library, at, plain_record};

fn change(library: &Library, change: RegistryChange) {
    library.run(CatalogCommand::ChangeRegistry(change)).unwrap();
}

impl Library {
    fn text(&self, sql: &str) -> Option<String> {
        self.connection()
            .query_row(&self.numbered(sql), [], |row| row.get(0))
            .unwrap()
    }

    /// The agent or subject of the full record with this heading.
    fn heading(&self, table: &str, heading: &str) -> i64 {
        self.number_of(&format!(
            "SELECT id FROM {table} WHERE heading = '{heading}'"
        ))
    }
}

#[test]
fn a_barcode_given_to_another_item_stays_there() {
    let library = Library::new();
    let full = library.full;
    library.delete_full();
    library.import(&plain_record("9660003", "Registro novo", "FICT-W1"));
    let holder = library.number_of("SELECT id FROM items WHERE barcode = 'FICT-W1'");
    let restored = library.restore(at(EntityKind::Instance, full.instance));
    assert_eq!(restored.items, [ItemId(full.item), ItemId(full.plain)]);
    assert_eq!(
        restored.unfit,
        [Unfit::BarcodeTaken {
            item: ItemId(full.item),
            barcode: "FICT-W1".to_owned(),
            holder: ItemId(holder),
        }]
    );
    assert_eq!(
        library.text("SELECT barcode FROM items WHERE id = {item}"),
        None
    );
}

#[test]
fn an_authority_merged_since_is_the_one_that_stayed() {
    let library = Library::new();
    let full = library.full;
    let from = library.heading("agents", "Fictício, Autor");
    let subject = library.heading("subjects", "Assunto dois");
    library.delete_full();
    library.write(
        "INSERT INTO agents (id, kind, heading) VALUES (500, 1, 'Fictício, Autor, 1950-');
         INSERT INTO subjects (id, kind, heading, identity)
             SELECT 500, kind, 'Assunto único', 'x' FROM subjects WHERE heading = 'Assunto dois';",
    );
    for pair in [
        MergedPair::Agents {
            from: AgentId(from),
            into: AgentId(500),
        },
        MergedPair::Subjects {
            from: SubjectId(subject),
            into: SubjectId(500),
        },
    ] {
        library
            .run(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
                pair,
                from_version: 1,
                into_version: 1,
            })))
            .unwrap();
    }
    // Another has the number since: the merge, not the number, says who it is.
    library.write(&format!(
        "INSERT INTO agents (id, kind, heading) VALUES ({from}, 1, 'Outra, Pessoa');"
    ));
    let restored = library.restore(at(EntityKind::Instance, full.instance));
    let merged = |was: &str, now: &str| Unfit::AuthorityMerged {
        was: was.to_owned(),
        now: now.to_owned(),
    };
    assert_eq!(
        restored.unfit,
        [
            merged("Fictício, Autor", "Fictício, Autor, 1950-"),
            merged("Assunto dois", "Assunto único"),
        ]
    );
    for sql in [
        "SELECT count(*) FROM contributions WHERE work_id = {work} AND agent_id = 500",
        "SELECT count(*) FROM work_subjects WHERE work_id = {work} AND subject_id = 500",
    ] {
        assert_eq!(library.number_of(&library.numbered(sql)), 1, "{sql}");
    }
}

#[test]
fn an_authority_deleted_since_comes_back_by_its_heading_and_not_by_its_number() {
    let library = Library::new();
    let full = library.full;
    let agent = library.heading("agents", "Fictício, Autor");
    let subject = library.heading("subjects", "Assunto um -- Cidade Fictícia");
    library.delete_full();
    library
        .run(CatalogCommand::DeleteAuthorities(Box::new(
            AuthorityDeletion::new(vec![
                DeletedAuthority {
                    authority: LinkedAuthority::Agent(AgentId(agent)),
                    version: 1,
                    heading: "Fictício, Autor".to_owned(),
                },
                DeletedAuthority {
                    authority: LinkedAuthority::Subject(SubjectId(subject)),
                    version: 1,
                    heading: "Assunto um -- Cidade Fictícia".to_owned(),
                },
            ])
            .unwrap(),
        )))
        .unwrap();
    library.write(&format!(
        "INSERT INTO agents (id, kind, heading) VALUES ({agent}, 1, 'Outra, Pessoa');
         INSERT INTO subjects (id, kind, heading) VALUES ({subject}, 1, 'Outra coisa');"
    ));
    let restored = library.restore(at(EntityKind::Instance, full.instance));
    assert_eq!(
        restored.unfit,
        [
            Unfit::AuthorityDeleted("Fictício, Autor".to_owned()),
            Unfit::AuthorityDeleted("Assunto um -- Cidade Fictícia".to_owned()),
        ]
    );
    assert_eq!(
        library.text(
            "SELECT group_concat(heading, '; ') FROM (
                 SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
                 WHERE c.work_id = {work} ORDER BY c.position)"
        ),
        Some("Fictício, Autor; Inventada, Tradutora".to_owned())
    );
    assert_eq!(
        library.text(
            "SELECT s.heading || ' ' || length(s.subdivisions) FROM work_subjects w
             JOIN subjects s ON s.id = w.subject_id
             WHERE w.work_id = {work} ORDER BY w.position LIMIT 1"
        ),
        Some("Assunto um -- Cidade Fictícia 1".to_owned())
    );
}

#[test]
fn a_hub_that_became_a_series_does_not_come_back() {
    let library = Library::new();
    let full = library.full;
    library.delete_full();
    library.write("UPDATE works SET hub_id = {hub} WHERE id = {other_work};");
    let version = |table: &str, id: i64| {
        library.number_of(&format!("SELECT row_version FROM {table} WHERE id = {id}"))
    };
    library
        .run(CatalogCommand::HubToSeries(Box::new(HubToSeries {
            hub: HubId(full.hub),
            version: version("hubs", full.hub),
            title: "Série inteira".to_owned(),
            volumes: vec![SeriesVolume {
                work: WorkId(full.other_work),
                version: version("works", full.other_work),
                enumeration: None,
            }],
        })))
        .unwrap();
    assert_eq!(
        library.refusal(at(EntityKind::Hub, full.hub)),
        RestoreRefusal::NotInBin(at(EntityKind::Hub, full.hub))
    );
    let restored = library.restore(at(EntityKind::Instance, full.instance));
    assert_eq!(restored.hubs, []);
    // The Work also had a statement naming the Hub.
    assert_eq!(
        restored.unfit,
        [
            Unfit::HubMissing(HubId(full.hub)),
            Unfit::StatementDropped("relatedTo".to_owned()),
        ]
    );
    assert_eq!(
        library.number_of(&library.numbered("SELECT hub_id IS NULL FROM works WHERE id = {work}")),
        1
    );
}

#[test]
fn a_related_work_gone_since_is_left_out() {
    let library = Library::new();
    let full = library.full;
    library.delete_full();
    library.write("DELETE FROM subscriptions;");
    library.delete(&[library.number_of("SELECT id FROM items WHERE barcode = 'FICT-V1'")]);
    let restored = library.restore(at(EntityKind::Instance, full.instance));
    assert_eq!(
        restored.unfit,
        [
            Unfit::LinkMissing(MissingLink::Issue),
            Unfit::RelatedWorkMissing(WorkId(full.other_work)),
            Unfit::StatementDropped("relatedTo".to_owned()),
        ]
    );
}

#[test]
fn a_place_deleted_since_is_left_out_or_found_by_its_name() {
    let library = Library::new();
    let full = library.full;
    let branch = library.number_of("SELECT id FROM branches WHERE name = 'FICB'");
    library.delete_full();
    change(
        &library,
        RegistryChange::Delete(RegistryEntry::Sublocation(SublocationId(3))),
    );
    change(
        &library,
        RegistryChange::Delete(RegistryEntry::Collection(CollectionId(4))),
    );
    // One with the number of the shelving place that is gone, and one with the name of the
    // collection that is gone.
    change(
        &library,
        RegistryChange::Create {
            list: RegistryList::Sublocations(BranchId(branch)),
            name: "Outra estante".to_owned(),
        },
    );
    library.write("UPDATE sublocations SET id = 3 WHERE name = 'Outra estante';");
    change(
        &library,
        RegistryChange::Create {
            list: RegistryList::Collections(BranchId(branch)),
            name: "Coleção fictícia".to_owned(),
        },
    );
    let restored = library.restore(at(EntityKind::Instance, full.instance));
    assert_eq!(
        restored.unfit,
        [Unfit::SublocationMissing {
            item: ItemId(full.item),
            name: "Estante fictícia".to_owned(),
        }]
    );
    assert_eq!(
        library.text(
            "SELECT c.name || coalesce(i.sublocation_id, '') FROM items i
             JOIN collections c ON c.id = i.collection_id WHERE i.id = {item}"
        ),
        // It was only passing through the shelving place that is gone, so it is at its own.
        Some("Coleção fictícia5".to_owned())
    );
    assert_eq!(
        library.number_of("SELECT count(*) FROM items_in_passing"),
        0
    );
}

#[test]
fn an_item_back_from_the_bin_takes_no_course_rule_that_disagrees_with_another() {
    let library = Library::new();
    let full = library.full;
    library.write(
        "INSERT INTO circulation_policies (id, name) VALUES (50, 'Duas horas');
         INSERT INTO course_offerings (id, course_id, first_day) VALUES (2, 1, '2027-01-01');
         INSERT INTO course_item_rules (item_id, offering_id, policy_id) VALUES ({item}, 2, 50);",
    );
    library.delete_full();
    assert_eq!(
        library.number_of("SELECT count(*) FROM course_item_rules"),
        0
    );
    // The second offering begins with the first one now, and asks for another policy.
    library.write("UPDATE course_offerings SET first_day = '2026-03-01' WHERE id = 2;");
    let restored = library.restore(at(EntityKind::Instance, full.instance));
    assert_eq!(restored.unfit, [Unfit::LinkMissing(MissingLink::Course)]);
    assert_eq!(
        library.number_of("SELECT offering_id FROM course_item_rules"),
        1
    );
}

#[test]
fn an_item_of_a_branch_deleted_since_stays_in_the_bin_until_there_is_one() {
    let library = Library::new();
    let full = library.full;
    let create = || RegistryChange::Create {
        list: RegistryList::Branches,
        name: "Sucursal fictícia".to_owned(),
    };
    change(&library, create());
    let branch = library.number_of("SELECT id FROM branches WHERE name = 'Sucursal fictícia'");
    library.write(&format!(
        "UPDATE items SET home_branch = {branch}, sublocation_id = NULL, collection_id = NULL
         WHERE id = {{item}};
         UPDATE course_item_rules SET sublocation_id = NULL, collection_id = NULL;
         -- It was taken to a place of the other branch.
         DELETE FROM item_temporary_places;"
    ));
    library.delete_full();
    change(
        &library,
        RegistryChange::Delete(RegistryEntry::Branch(BranchId(branch))),
    );
    let missing = MissingPlace::Branch("Sucursal fictícia".to_owned());
    let restored = library.restore(at(EntityKind::Instance, full.instance));
    assert_eq!(restored.items, [ItemId(full.plain)]);
    assert_eq!(
        restored.unfit,
        [Unfit::ItemKept {
            item: ItemId(full.item),
            label: "FICT-W1".to_owned(),
            missing: missing.clone(),
        }]
    );
    let item = at(EntityKind::Item, full.item);
    assert_eq!(library.refusal(item), RestoreRefusal::PlaceMissing(missing));
    change(&library, create());
    let restored = library.restore(item);
    assert_eq!(restored.items, [ItemId(full.item)]);
    assert_eq!(restored.unfit, []);
}

#[test]
fn a_link_that_is_gone_or_taken_is_left_out() {
    let library = Library::new();
    let full = library.full;
    library.delete_full();
    library.write(
        "DELETE FROM saved_list_families;
         DELETE FROM saved_lists;
         DELETE FROM record_lists;
         -- Another list has the number since.
         INSERT INTO record_lists (id, name, sort, created_at, changed_at)
             VALUES (1, 'Outra lista', 'title', 4102444800, 4102444800);
         DELETE FROM label_batches;
         DELETE FROM course_offerings;
         UPDATE suggestions SET title = 'Outra sugestão';
         UPDATE serial_issues SET number = 'n. 2';
         INSERT INTO item_origins (origin, system, external_id, item_id)
             SELECT 'biblioteca-ficticia', 'koha.itemnumber', '411', id
             FROM items WHERE barcode = 'FICT-V1';
         UPDATE order_lines SET quantity = 1;
         UPDATE gift_titles SET decision = 'waiting', decided_on = NULL;",
    );
    let restored = library.restore(at(EntityKind::Instance, full.instance));
    let missing = [
        MissingLink::List,
        MissingLink::Suggestion,
        MissingLink::ExternalNumber,
        MissingLink::Issue,
        MissingLink::LabelBatch,
        MissingLink::Course,
        MissingLink::OrderLine,
        MissingLink::GiftTitle,
    ];
    assert_eq!(restored.unfit.len(), missing.len(), "{restored:?}");
    for link in missing {
        assert!(
            restored.unfit.contains(&Unfit::LinkMissing(link)),
            "{link:?}"
        );
    }
    assert_eq!(
        library.number_of("SELECT count(*) FROM record_list_entries"),
        0
    );
}

#[test]
fn a_part_that_arrived_since_finds_its_host_when_it_comes_back() {
    let library = Library::new();
    let full = library.full;
    library.delete_full();
    library.import(&crate::library::part_record(
        "9660004",
        "Conto do registro",
        "(XX-Ficticia)9660001",
    ));
    assert_eq!(library.number_of("SELECT count(*) FROM instance_hosts"), 0);
    library.restore_with(at(EntityKind::Instance, full.instance), RestoredItems::None);
    assert_eq!(
        library.number_of("SELECT host_id FROM instance_hosts"),
        full.instance
    );
}
