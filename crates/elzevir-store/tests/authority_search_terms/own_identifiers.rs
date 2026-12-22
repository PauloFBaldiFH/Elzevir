// SPDX-License-Identifier: GPL-3.0-or-later
//! The identifiers a library gives to an authority or takes from it (docs/specs/catalog/
//! authorities.md, items 65 to 73).

use std::num::NonZeroUsize;

use elzevir_app::authority_export::{
    AuthorityExportOptions, AuthorityFormat, AuthoritySelection, export_authorities,
};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::rdf::{IriBase, RdfFormat};

use super::*;

const VIAF: &str = "http://viaf.org/viaf/49225309";
const WIKIDATA: &str = "http://www.wikidata.org/entity/Q311145";
const ORCID: &str = "https://orcid.org/0000-0002-1825-0097";

fn identifiers(values: &[&str]) -> Vec<AgentChange> {
    vec![AgentChange::Identifiers(
        values.iter().map(|&value| value.to_owned()).collect(),
    )]
}

impl Library {
    fn own_of(&self, agent: AgentId) -> Vec<String> {
        self.store.agent(agent).unwrap().unwrap().own_identifiers
    }

    fn all_of(&self, agent: AgentId) -> Vec<String> {
        let view = self.store.agent(agent).unwrap().unwrap();
        view.identifiers
            .into_iter()
            .map(|link| link.value)
            .collect()
    }

    /// The authorities the "same identifier" list has, with the value they share.
    fn shared(&self) -> Vec<(String, LinkedAuthority)> {
        self.store.shared_identifiers().unwrap().identifiers
    }

    /// The authority file in `format`, as text.
    fn exported(&self, format: AuthorityFormat) -> String {
        let mut out = Vec::new();
        let options = AuthorityExportOptions {
            selection: AuthoritySelection {
                kinds: Vec::new(),
                agency: "HERE".into(),
            },
            only: None,
            format,
            today: jiff::civil::date(2026, 12, 21),
            batch: NonZeroUsize::new(16).unwrap(),
        };
        let report = export_authorities(&self.store, &mut out, &options).unwrap();
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        String::from_utf8(out).unwrap()
    }

    /// Brings a Koha authority record of a person with these other fields.
    fn koha_person(&self, authid: u64, heading: &str, fields: &str) -> AgentId {
        let row = KohaAuthorityRow {
            authid,
            xml: Some(
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                     <record xmlns=\"http://www.loc.gov/MARC21/slim\">\
                     <leader>00000nz  a2200000n  4500</leader>\
                     <controlfield tag=\"001\">{authid}</controlfield>{fields}</record>"
                )
                .into_bytes(),
            ),
        };
        let plan = koha_authorities(&[row], Some("XX-Lib"));
        self.submit(WriteCommand::MigrateKohaAuthorities(Box::new(
            KohaAuthorityBatch::Records {
                origin: "koha".into(),
                units: plan.units,
            },
        )))
        .unwrap();
        self.agent(heading)
    }

    fn merge(&self, from: AgentId, into: AgentId) {
        let version = |agent| self.store.agent(agent).unwrap().unwrap().version;
        self.submit(WriteCommand::Catalog(CatalogCommand::MergeAuthorities(
            Box::new(AuthorityMerge {
                pair: MergedPair::Agents { from, into },
                from_version: version(from),
                into_version: version(into),
            }),
        )))
        .unwrap();
    }
}

/// A person with an identifier in its own field, one in its heading and a note.
const RECORD: &str = "<datafield tag=\"024\" ind1=\"7\" ind2=\" \">\
    <subfield code=\"a\">49225309</subfield><subfield code=\"2\">viaf</subfield></datafield>\
    <datafield tag=\"100\" ind1=\"1\" ind2=\" \"><subfield code=\"a\">Nogueira, Iara</subfield>\
    <subfield code=\"1\">http://www.wikidata.org/entity/Q311145</subfield></datafield>\
    <datafield tag=\"678\" ind1=\"0\" ind2=\" \"><subfield code=\"a\">Poeta</subfield></datafield>";

#[test]
fn an_authority_without_a_record_gets_identifiers_that_join_the_lists_and_the_exports() {
    let library = Library::new();
    library.add("Quintal", "Ribeiro, Lia", "Hortas");
    library.add("Pomar", "Ribeyro, Lia", "Pomares");
    let (one, other) = (library.agent("Ribeiro, Lia"), library.agent("Ribeyro, Lia"));
    let version = library.store.agent(one).unwrap().unwrap().version;
    library
        .edit_agent(
            one,
            identifiers(&["https://www.viaf.org/viaf/49225309/", "Q311145", VIAF]),
        )
        .unwrap();
    // Each is kept in the one spelling of its dataset, once.
    assert_eq!(library.own_of(one), [VIAF, WIKIDATA]);
    assert_eq!(library.all_of(one).len(), 2);
    assert_eq!(
        library.store.agent(one).unwrap().unwrap().version,
        version + 1
    );
    assert!(library.shared().is_empty());
    library.edit_agent(other, identifiers(&[VIAF])).unwrap();
    assert_eq!(
        library.shared(),
        [
            (VIAF.to_owned(), LinkedAuthority::Agent(one)),
            (VIAF.to_owned(), LinkedAuthority::Agent(other)),
        ]
    );
    let marc = library.exported(AuthorityFormat::MarcXml);
    assert_eq!(marc.matches("tag=\"024\"").count(), 3, "{marc}");
    assert_eq!(marc.matches(WIKIDATA).count(), 2, "{marc}");
    // A merge keeps those of both, each once.
    library.merge(other, one);
    assert_eq!(library.own_of(one), [VIAF, WIKIDATA]);
    assert!(library.shared().is_empty());
    library.edit_agent(one, identifiers(&[])).unwrap();
    assert!(library.all_of(one).is_empty());
}

#[test]
fn what_is_not_an_identifier_is_refused_and_nothing_is_stored() {
    let library = Library::new();
    library.add("Quintal", "Ribeiro, Lia", "Hortas");
    let author = library.agent("Ribeiro, Lia");
    library.edit_agent(author, identifiers(&[VIAF])).unwrap();
    for wrong in ["49225309", "0000-0002-1825-0098", "Lia Ribeiro"] {
        assert_eq!(
            refusal(library.edit_agent(author, identifiers(&[ORCID, wrong]))),
            CatalogRefusal::NotAnIdentifier(wrong.to_owned())
        );
    }
    assert_eq!(library.own_of(author), [VIAF]);
}

#[test]
fn an_identifier_taken_from_a_record_leaves_its_export_and_comes_back_when_typed_again() {
    let library = Library::new();
    let author = library.koha_person(4, "Nogueira, Iara", RECORD);
    let subject = library.subject("Nogueira, Iara");
    assert_eq!(library.own_of(author), [WIKIDATA, VIAF]);
    // Both classes of one record have the same ones.
    library
        .edit_subject(subject, identifiers(&[ORCID, "(XX-Lib)4"]))
        .unwrap();
    assert_eq!(library.own_of(author), [ORCID]);
    assert_eq!(library.all_of(author), [ORCID]);
    let rdf = AuthorityFormat::Rdf {
        syntax: RdfFormat::Turtle,
        base: IriBase::new("https://library.example"),
    };
    for format in [AuthorityFormat::MarcXml, rdf] {
        let file = library.exported(format);
        assert!(file.contains(ORCID), "{file}");
        assert!(!file.contains("49225309"), "{file}");
        assert!(!file.contains("Q311145"), "{file}");
    }
    let marc = library.exported(AuthorityFormat::MarcXml);
    assert!(marc.contains("Poeta"), "{marc}");
    assert_eq!(marc.matches("tag=\"024\"").count(), 1, "{marc}");
    // Typed again, the record's own fields say them again.
    library
        .edit_agent(author, identifiers(&["Q311145", VIAF]))
        .unwrap();
    let marc = library.exported(AuthorityFormat::MarcXml);
    assert!(
        marc.contains("<subfield code=\"2\">viaf</subfield>"),
        "{marc}"
    );
    assert_eq!(marc.matches("Q311145").count(), 1, "{marc}");
    assert!(!marc.contains(ORCID), "{marc}");
}

#[test]
fn a_merge_puts_the_identifiers_of_both_in_the_one_record() {
    let library = Library::new();
    let recorded = library.koha_person(4, "Nogueira, Iara", RECORD);
    library.add("Quintal", "Nogueyra, Iara", "Hortas");
    let made_here = library.agent("Nogueyra, Iara");
    library
        .edit_agent(made_here, identifiers(&[ORCID, VIAF]))
        .unwrap();
    // The record moves to the authority kept, and the identifiers with it.
    library.merge(recorded, made_here);
    assert_eq!(library.own_of(made_here), [ORCID, VIAF, WIKIDATA]);
    let marc = library.exported(AuthorityFormat::MarcXml);
    assert_eq!(marc.matches(ORCID).count(), 2, "{marc}");
    assert_eq!(marc.matches("49225309").count(), 1, "{marc}");
}
