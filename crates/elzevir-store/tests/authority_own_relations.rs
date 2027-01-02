// SPDX-License-Identifier: GPL-3.0-or-later
//! The relations between authorities the library writes, on the real store
//! (docs/specs/catalog/authorities.md, items 118 to 124). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_own_relations::{AuthorityRelating, HeadedAuthority};
use elzevir_app::authority_page::{AuthorityPage, AuthorityText, NewAuthority};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unmerge::UndoAuthorityMerge;
use elzevir_app::authority_unused::{AuthorityDeletion, DeletedAuthority};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogRefusal};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::SubjectKind;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        Self { _dir: dir, store }
    }

    fn submit(&self, command: CatalogCommand) -> Result<CatalogOutput, CatalogRefusal> {
        let sent = self.store.submit(WriteCommand::Catalog(command)).unwrap();
        match sent.wait() {
            Ok(WriteOutput::Catalog(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn make(&self, new: NewAuthority) -> Result<LinkedAuthority, CatalogRefusal> {
        match self.submit(CatalogCommand::MakeAuthority(Box::new(new)))? {
            CatalogOutput::AuthorityWritten { authority, .. } => Ok(authority),
            other => panic!("{other:?}"),
        }
    }

    fn page(&self, authority: LinkedAuthority) -> Option<AuthorityPage> {
        self.store.authority_page(authority).unwrap()
    }

    fn count(&self, sql: &str) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }

    fn topic(&self, heading: &str) -> LinkedAuthority {
        self.made(SubjectKind::Topic, heading)
    }

    fn made(&self, kind: SubjectKind, heading: &str) -> LinkedAuthority {
        self.make(NewAuthority {
            kind,
            heading: heading.to_owned(),
            thesaurus: None,
            text: AuthorityText::default(),
        })
        .unwrap()
    }

    fn relating(
        &self,
        one: LinkedAuthority,
        relation: AuthorityRelation,
        other: LinkedAuthority,
        remove: bool,
    ) -> Result<(), CatalogRefusal> {
        let headed = |authority| HeadedAuthority {
            authority,
            heading: self.page(authority).unwrap().heading,
        };
        let relating = AuthorityRelating {
            one: headed(one),
            version: self.page(one).unwrap().version,
            relation,
            other: headed(other),
            remove,
        };
        self.submit(CatalogCommand::RelateAuthorities(Box::new(relating)))
            .map(|_| ())
    }

    fn relate(
        &self,
        one: LinkedAuthority,
        relation: AuthorityRelation,
        other: LinkedAuthority,
    ) -> Result<(), CatalogRefusal> {
        self.relating(one, relation, other, false)
    }

    /// What `authority` leads to, as its page shows it.
    fn led(&self, authority: LinkedAuthority) -> Vec<(AuthorityRelation, String)> {
        let relations = self.store.authority_relations(authority).unwrap();
        assert!(relations.iter().all(|relation| relation.own));
        relations
            .into_iter()
            .map(|relation| (relation.relation, relation.other.heading))
            .collect()
    }

    fn merge(&self, from: LinkedAuthority, into: LinkedAuthority) -> Result<i64, CatalogRefusal> {
        let (LinkedAuthority::Subject(from_id), LinkedAuthority::Subject(into_id)) = (from, into)
        else {
            panic!("two subjects")
        };
        self.submit(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair: MergedPair::Subjects {
                from: from_id,
                into: into_id,
            },
            from_version: self.page(from).unwrap().version,
            into_version: self.page(into).unwrap().version,
        })))?;
        Ok(self.count("SELECT max(seq) FROM audit_log"))
    }
}

fn is(relation: AuthorityRelation, heading: &str) -> (AuthorityRelation, String) {
    (relation, heading.to_owned())
}

use AuthorityRelation::{Broader, Narrower, Related};

#[test]
fn both_sides_say_a_relation_and_either_removes_it() {
    let library = Library::new();
    let (birds, animals) = (library.topic("Aves"), library.topic("Animais"));
    let person = library.made(SubjectKind::Person, "Ramos, Ana");
    let before = library.page(animals).unwrap().version;
    library.relate(birds, Broader, animals).unwrap();
    library.relate(birds, Related, person).unwrap();
    assert_eq!(
        library.led(birds),
        [is(Broader, "Animais"), is(Related, "Ramos, Ana")]
    );
    assert_eq!(library.led(animals), [is(Narrower, "Aves")]);
    assert_eq!(library.led(person), [is(Related, "Aves")]);
    // The other one changed too: somebody with its page open is told.
    assert!(library.page(animals).unwrap().version > before);

    // From the other side.
    library.relating(animals, Narrower, birds, true).unwrap();
    library.relating(person, Related, birds, true).unwrap();
    assert!(library.led(birds).is_empty());
    assert!(library.led(animals).is_empty());
    assert_eq!(
        library.relating(birds, Broader, animals, true),
        Err(CatalogRefusal::NotRelated)
    );
    // The line is in the History of both.
    for authority in [birds, animals] {
        let LinkedAuthority::Subject(id) = authority else {
            panic!("{authority:?}")
        };
        let lines = library.count(&format!(
            "SELECT count(*) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
             WHERE e.entity_id = {} AND l.kind LIKE 'catalog.%relate_authorities'",
            id.0
        ));
        assert!(lines >= 2, "{lines}");
    }
}

#[test]
fn a_circle_is_refused_with_the_way_that_closes_it() {
    let library = Library::new();
    let living = library.topic("Seres vivos");
    let animals = library.topic("Animais");
    let birds = library.topic("Aves");
    library.relate(animals, Broader, living).unwrap();
    library.relate(animals, Narrower, birds).unwrap();
    let way = |names: &[&str]| {
        Err(CatalogRefusal::RelationCircle(
            names.iter().map(|name| (*name).to_owned()).collect(),
        ))
    };
    let up = ["Aves", "Animais", "Seres vivos"];
    // Said from either side.
    assert_eq!(library.relate(living, Broader, birds), way(&up));
    assert_eq!(library.relate(birds, Narrower, living), way(&up));
    assert_eq!(
        library.relate(birds, Broader, birds),
        Err(CatalogRefusal::RelatedToItself)
    );
    // Two authorities have one relation, whatever it is.
    for relation in [Broader, Narrower, Related] {
        assert_eq!(
            library.relate(birds, relation, animals),
            Err(CatalogRefusal::AlreadyRelated(Broader))
        );
    }
    assert_eq!(library.led(birds), [is(Broader, "Animais")]);
    assert_eq!(library.led(living), [is(Narrower, "Animais")]);
    // A second broader term is no circle.
    library.relate(birds, Broader, living).unwrap();
}

#[test]
fn a_merge_joins_the_relations_and_undoing_it_gives_each_its_own() {
    let library = Library::new();
    let animals = library.topic("Animais");
    let birds = library.topic("Aves");
    let feathered = library.topic("Passaros");
    let parrots = library.topic("Papagaios");
    library.relate(birds, Broader, animals).unwrap();
    library.relate(feathered, Broader, animals).unwrap();
    library.relate(feathered, Narrower, parrots).unwrap();
    library.relate(feathered, Related, birds).unwrap();
    let (theirs, mine) = (library.led(feathered), library.led(birds));

    let merge = library.merge(feathered, birds).unwrap();
    assert_eq!(
        library.led(birds),
        [is(Broader, "Animais"), is(Narrower, "Papagaios")]
    );
    library
        .submit(CatalogCommand::UndoAuthorityMerge(UndoAuthorityMerge {
            merge,
            removed: feathered,
        }))
        .unwrap();
    assert_eq!(library.led(birds), mine);
    assert_eq!(library.led(feathered), theirs);
    assert_eq!(library.led(parrots), [is(Broader, "Passaros")]);

    // "Animais" above "Passaros" above "Papagaios": the first and the last are not one.
    assert_eq!(
        library.merge(parrots, animals),
        Err(CatalogRefusal::RelationCircle(
            ["Animais", "Passaros", "Animais"].map(str::to_owned).into()
        ))
    );
    // And with one more between them.
    let macaws = library.topic("Araras");
    library.relate(parrots, Narrower, macaws).unwrap();
    assert!(matches!(
        library.merge(macaws, animals),
        Err(CatalogRefusal::RelationCircle(_))
    ));
    assert_eq!(
        library.led(parrots),
        [is(Broader, "Passaros"), is(Narrower, "Araras")]
    );
}

#[test]
fn an_authority_that_orders_others_is_not_an_unused_one() {
    let library = Library::new();
    let (birds, animals) = (library.topic("Aves"), library.topic("Animais"));
    let unused = || library.store.unused().unwrap().rows.len();
    assert_eq!(unused(), 2);
    library.relate(birds, Broader, animals).unwrap();
    assert_eq!(unused(), 0);
    let deletion = AuthorityDeletion::new(vec![DeletedAuthority {
        authority: animals,
        version: library.page(animals).unwrap().version,
        heading: "Animais".to_owned(),
    }])
    .unwrap();
    assert_eq!(
        library.submit(CatalogCommand::DeleteAuthorities(Box::new(deletion))),
        Err(CatalogRefusal::AuthorityHasRelations("Animais".into()))
    );
}

#[test]
fn a_name_is_found_whole_with_its_case_and_accents_ignored() {
    let library = Library::new();
    library.topic("Ação");
    library.topic("Ação social");
    library.made(SubjectKind::Organization, "Acao");
    let named = library.store.authorities_named(" ACAO ").unwrap();
    let found: Vec<&str> = named.iter().map(|one| one.named.heading.as_str()).collect();
    assert_eq!(found, ["Acao", "Ação"]);
    assert!(library.store.authorities_named("").unwrap().is_empty());
}
