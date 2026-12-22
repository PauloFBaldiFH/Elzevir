// SPDX-License-Identifier: GPL-3.0-or-later
//! The export beside Koha's own of the same authorities, recorded on the oracle by
//! `tools/authority-merge-recorder/record_export.pl` (docs/specs/catalog/authority-export.md,
//! §4). Koha is the oracle: every difference is one of DEV-0011 to DEV-0013.

use elzevir_app::authority_export::AuthorityFormat;
use elzevir_app::catalog::{AgentChange, CatalogCommand, SubjectUpdate};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::koha_sql::read_database_catalog;
use elzevir_domain::catalog::{SubjectId, SubjectKind};

use super::Library;

/// The rows of `auth_header` as Koha stored them.
const STORED: &[u8] = include_bytes!("../data/koha-authority-export.sql");
/// Koha's export of them, in both formats.
const KOHA_ISO2709: &[u8] = include_bytes!("../data/koha-authority-export.mrc");
const KOHA_MARCXML: &str = include_str!("../data/koha-authority-export.xml");
/// Koha's export after "Agricultura urbana" was renamed.
const KOHA_RENAMED: &[u8] = include_bytes!("../data/koha-authority-export-renamed.mrc");

/// The library after the switch read Koha's rows, with `XX-Lib` for a record without agency.
fn switched() -> Library {
    let library = Library::new();
    let catalog = read_database_catalog(STORED).unwrap();
    assert_eq!(catalog.authorities.len(), 12);
    library.koha(&catalog.authorities);
    library
}

/// The records of an ISO 2709 file, whole.
fn records(file: &[u8]) -> Vec<&[u8]> {
    file.split_inclusive(|byte| *byte == 0x1d).collect()
}

/// The records of an ISO 2709 file, by position, whose bytes are not the same in the other.
fn different(koha: &[u8], ours: &[u8]) -> Vec<usize> {
    let (koha, ours) = (records(koha), records(ours));
    assert_eq!(koha.len(), ours.len());
    (0..koha.len())
        .filter(|at| koha[*at] != ours[*at])
        .collect()
}

/// Koha's MARCXML with the declared differences applied to it.
fn with_differences(koha: &str) -> String {
    let link = |heading: &str, number: &str| {
        format!(
            "    <subfield code=\"a\">{heading}</subfield>\n    \
             <subfield code=\"9\">{number}</subfield>\n"
        )
    };
    let mut expected = koha.to_owned();
    let mut change = |from: &str, to: &str| {
        assert_eq!(expected.matches(from).count(), 1, "{from}");
        expected = expected.replace(from, to);
    };
    // DEV-0011: the `authid` of one Koha becomes the number with its agency, and a number no
    // authority has goes away.
    change(
        &link("Agricultura urbana", "12"),
        "    <subfield code=\"a\">Agricultura urbana</subfield>\n    \
         <subfield code=\"0\">(XX-Ficticia)12</subfield>\n",
    );
    change(
        &link("Jardinagem", "999999"),
        "    <subfield code=\"a\">Jardinagem</subfield>\n",
    );
    change(
        "    <subfield code=\"d\">1961-</subfield>\n    <subfield code=\"9\">7</subfield>\n",
        "    <subfield code=\"d\">1961-</subfield>\n    \
         <subfield code=\"0\">(XX-Ficticia)7</subfield>\n",
    );
    // DEV-0012: an empty `003` gets the agency the library gave the switch.
    change(
        "  <controlfield tag=\"003\"></controlfield>\n",
        "  <controlfield tag=\"003\">XX-Lib</controlfield>\n",
    );
    expected
}

#[test]
fn koha_and_this_library_export_the_same_authorities_but_for_the_declared_differences() {
    let library = switched();
    let (ours, report) = library.export(AuthorityFormat::MarcXml);
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    let (ours, expected) = (
        String::from_utf8(ours).unwrap(),
        with_differences(KOHA_MARCXML),
    );
    for (number, (ours, koha)) in ours.lines().zip(expected.lines()).enumerate() {
        assert_eq!(ours, koha, "line {}", number + 1);
    }
    assert_eq!(ours, expected);

    // In ISO 2709, the same: only the records those differences touch are not byte for byte
    // Koha's. They are the cooperative, the community gardens and the quick record.
    let (ours, report) = library.export(AuthorityFormat::Iso2709);
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(different(KOHA_ISO2709, &ours), [1, 6, 11]);
}

/// Corrects "Agricultura urbana", as the Koha recording did, and keeps or drops the old form.
fn renamed(drop_old_form: bool) -> Vec<u8> {
    let library = switched();
    let subject = library.id("subjects", "Agricultura urbana");
    library
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateSubject(
            Box::new(SubjectUpdate {
                subject: SubjectId(subject),
                row_version: library.number(&format!(
                    "SELECT row_version FROM subjects WHERE id={subject}"
                )),
                changes: vec![
                    AgentChange::Heading("Agricultura nas cidades".into()),
                    AgentChange::DropOldForm(drop_old_form),
                ],
                works: None,
            }),
        )))
        .unwrap();
    library.export(AuthorityFormat::Iso2709).0
}

#[test]
fn a_renamed_authority_is_written_as_koha_writes_it_and_the_links_to_it_follow() {
    // Koha keeps no old form, so the same act here is the correction that drops it.
    let ours = renamed(true);
    assert_eq!(different(KOHA_RENAMED, &ours), [1, 6, 11]);
    // Koha leaves the old heading in the record that links to it (DEV-0013).
    let gardens = |file: &[u8]| super::lines(file)[6].clone();
    assert!(gardens(KOHA_RENAMED).contains("550 $a Agricultura urbana $9 12"));
    assert_eq!(
        gardens(&ours),
        gardens(KOHA_RENAMED)
            .replace(
                "Agricultura urbana $9 12",
                "Agricultura nas cidades $0 (XX-Ficticia)12"
            )
            .replace(" $9 999999", "")
    );
}

#[test]
fn a_correction_adds_the_old_form_to_the_record_koha_writes_and_nothing_else() {
    // DEV-0014: the old form is kept unless the cataloger drops it.
    let (kept, dropped) = (renamed(false), renamed(true));
    let changed = different(&dropped, &kept);
    assert_eq!(changed.len(), 1, "{changed:?}");
    let record = |file: &[u8]| super::lines(file)[changed[0]].clone();
    assert!(record(&dropped).contains("150 $a Agricultura nas cidades"));
    let added: Vec<String> = record(&kept)
        .lines()
        .filter(|line| !record(&dropped).lines().any(|other| other == *line))
        .map(str::to_owned)
        .collect();
    assert_eq!(added, ["450 $a Agricultura urbana"]);
    assert_eq!(
        record(&kept).lines().count(),
        record(&dropped).lines().count() + 1
    );
}

#[test]
fn a_class_is_what_koha_keeps_by_authority_type() {
    let library = switched();
    // `authtypecode` of each row, in the order of the file.
    let types: Vec<&str> = std::str::from_utf8(STORED)
        .unwrap()
        .lines()
        .filter(|line| line.starts_with("INSERT"))
        .map(|row| row.split('\'').nth(1).unwrap())
        .collect();
    for (class, koha) in [
        (SubjectKind::Topic, "TOPIC_TERM"),
        (SubjectKind::Place, "GEOGR_NAME"),
        (SubjectKind::Organization, "CORPO_NAME"),
        (SubjectKind::Meeting, "MEETI_NAME"),
        (SubjectKind::Title, "UNIF_TITLE"),
        (SubjectKind::GenreForm, "GENRE/FORM"),
        (SubjectKind::Temporal, "CHRON_TERM"),
        (SubjectKind::Person, "PERSO_NAME"),
    ] {
        let (ours, _) = library.export_with(AuthorityFormat::Iso2709, &[class], 1024);
        let ours: Vec<String> = super::lines(&ours)
            .iter()
            .map(|record| record.lines().next().unwrap().to_owned())
            .collect();
        let expected: Vec<String> = super::lines(KOHA_ISO2709)
            .iter()
            .zip(&types)
            .filter(|(_, found)| **found == koha)
            .map(|(record, _)| record.lines().next().unwrap().to_owned())
            .collect();
        assert!(!expected.is_empty(), "{koha}");
        assert_eq!(ours, expected, "{koha}");
    }
}
