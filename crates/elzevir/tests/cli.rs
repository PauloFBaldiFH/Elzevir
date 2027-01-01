// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir import` and `elzevir export` as a user runs them
//! (docs/specs/catalog/command-line.md).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::{Command, Output};

const STAFF_EXPORT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc"
);

fn elzevir(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(args)
        .env_remove("ELZEVIR_SERIAL")
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn path(dir: &Path, name: &str) -> String {
    dir.join(name).to_str().unwrap().to_owned()
}

#[test]
fn a_koha_export_goes_in_and_comes_back_out_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let data = path(dir.path(), "data");

    let first = elzevir(&[
        "import",
        "--data-dir",
        &data,
        "--create-codes",
        STAFF_EXPORT,
    ]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    let stdout = text(&first.stdout);
    assert!(stdout.contains("200 records read, 200 stored"), "{stdout}");
    assert!(stdout.contains("253 items stored"), "{stdout}");
    // The index is built alongside, so the catalog is searchable when the import ends.
    assert!(stdout.contains("200 records indexed"), "{stdout}");

    let output = path(dir.path(), "out.mrc");
    let exported = elzevir(&["export", "--data-dir", &data, "--output", &output]);
    assert!(exported.status.success(), "{}", text(&exported.stderr));
    assert!(text(&exported.stderr).contains("200 records exported, 0 failed"));
    assert_eq!(
        std::fs::read(&output).unwrap(),
        std::fs::read(STAFF_EXPORT).unwrap()
    );

    // Standard output gives the same file.
    let piped = elzevir(&["export", "--data-dir", &data]);
    assert!(piped.status.success());
    assert_eq!(piped.stdout, std::fs::read(STAFF_EXPORT).unwrap());

    // Importing it again with the Koha biblionumber rule stores nothing.
    let again = elzevir(&[
        "import",
        "--data-dir",
        &data,
        "--match",
        "koha-biblionumber",
        STAFF_EXPORT,
    ]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    let stdout = text(&again.stdout);
    assert!(
        stdout.contains("200 records read, 0 stored, 200 matched"),
        "{stdout}"
    );
    assert!(
        stdout.contains("0 items stored, 0 replaced, 253 refused"),
        "{stdout}"
    );
}

#[test]
fn unknown_codes_are_refused_without_create_codes() {
    let dir = tempfile::tempdir().unwrap();
    let data = path(dir.path(), "data");
    let run = elzevir(&["import", "--data-dir", &data, STAFF_EXPORT]);
    assert!(run.status.success());
    // Records without Items go in; the others are refused whole.
    assert!(!text(&run.stdout).contains("200 stored"));
    assert!(text(&run.stderr).contains("unknown branch"));
}

#[test]
fn the_catalog_exports_as_bibframe_turtle_and_rdf_xml() {
    let dir = tempfile::tempdir().unwrap();
    let data = path(dir.path(), "data");
    let imported = elzevir(&[
        "import",
        "--data-dir",
        &data,
        "--create-codes",
        STAFF_EXPORT,
    ]);
    assert!(imported.status.success(), "{}", text(&imported.stderr));

    // The IRIs need a base.
    let refused = elzevir(&["export", "--data-dir", &data, "--format", "turtle"]);
    assert!(!refused.status.success());
    assert!(text(&refused.stderr).contains("--iri-base"));

    let base = "https://biblioteca.example/bibframe";
    let turtle = elzevir(&[
        "export",
        "--data-dir",
        &data,
        "--format",
        "turtle",
        "--iri-base",
        base,
    ]);
    assert!(turtle.status.success(), "{}", text(&turtle.stderr));
    assert!(text(&turtle.stderr).contains("200 records exported"));
    let turtle = text(&turtle.stdout);
    assert_eq!(turtle.matches("@prefix bf:").count(), 1);
    assert_eq!(turtle.matches("\n    a bf:Instance").count(), 200);

    let xml = elzevir(&[
        "export",
        "--data-dir",
        &data,
        "--format",
        "rdfxml",
        "--iri-base",
        base,
    ]);
    assert!(xml.status.success(), "{}", text(&xml.stderr));
    let xml = text(&xml.stdout);
    assert!(xml.starts_with("<?xml"));
    assert_eq!(xml.matches("<rdf:RDF").count(), 1);
    assert!(xml.ends_with("</rdf:RDF>\n"));
    assert_eq!(xml.matches("\n  <bf:Instance rdf:about=").count(), 200);
}

#[test]
fn the_authority_file_is_exported_by_class_and_format() {
    let dir = tempfile::tempdir().unwrap();
    let data = path(dir.path(), "data");
    let imported = elzevir(&[
        "import",
        "--data-dir",
        &data,
        "--create-codes",
        STAFF_EXPORT,
    ]);
    assert!(imported.status.success(), "{}", text(&imported.stderr));

    let output = path(dir.path(), "authorities.mrc");
    let whole = elzevir(&[
        "export-authorities",
        "--data-dir",
        &data,
        "--output",
        &output,
    ]);
    assert!(whole.status.success(), "{}", text(&whole.stderr));
    assert!(whole.stdout.is_empty());
    let count = |run: &Output| -> usize {
        let stderr = text(&run.stderr);
        assert!(
            stderr.contains("authorities exported, 0 failed"),
            "{stderr}"
        );
        let count = stderr.trim().strip_prefix("elzevir: ").unwrap();
        count.split(' ').next().unwrap().parse().unwrap()
    };
    let records = |bytes: &[u8]| bytes.split(|b| *b == 0x1d).count() - 1;
    assert!(count(&whole) > 200);
    assert_eq!(records(&std::fs::read(&output).unwrap()), count(&whole));

    // Two classes to standard output, as MARCXML, numbered by the library's code.
    let some = elzevir(&[
        "export-authorities",
        "--data-dir",
        &data,
        "--format",
        "marcxml",
        "--class",
        "organization",
        "--class",
        "genre-form",
        "--agency",
        "BR-Exemplo",
    ]);
    assert!(some.status.success(), "{}", text(&some.stderr));
    let xml = text(&some.stdout);
    assert!(xml.ends_with("</collection>\n"));
    assert!(count(&some) > 0 && count(&some) < count(&whole));
    assert_eq!(xml.matches("<record>").count(), count(&some));
    let code = "<controlfield tag=\"003\">BR-Exemplo</controlfield>";
    assert_eq!(xml.matches(code).count(), count(&some));
    assert!(!xml.contains("tag=\"100\"") && !xml.contains("tag=\"150\""));

    // The same authorities as MADS/RDF, whose IRIs need a base.
    let rdf = [
        "export-authorities",
        "--data-dir",
        &data,
        "--format",
        "turtle",
    ];
    let refused = elzevir(&rdf);
    assert!(!refused.status.success());
    assert!(text(&refused.stderr).contains("--iri-base"));
    let base = ["--iri-base", "https://biblioteca.example/bibframe"];
    let turtle = elzevir(&[&rdf[..], &base[..]].concat());
    assert!(turtle.status.success(), "{}", text(&turtle.stderr));
    assert_eq!(count(&turtle), count(&whole));
    let named = "\n<https://biblioteca.example/bibframe/authorities/";
    assert_eq!(text(&turtle.stdout).matches(named).count(), count(&whole));

    // A code no `$0` could quote is refused before the file is touched.
    let refused = elzevir(&[
        "export-authorities",
        "--data-dir",
        &data,
        "--output",
        &output,
        "--agency",
        "(BR)",
    ]);
    assert!(!refused.status.success());
    assert!(text(&refused.stderr).contains("--agency"));
    assert_eq!(records(&std::fs::read(&output).unwrap()), count(&whole));
}

#[test]
fn matching_options_need_a_rule() {
    let dir = tempfile::tempdir().unwrap();
    let data = path(dir.path(), "data");
    let run = elzevir(&[
        "import",
        "--data-dir",
        &data,
        "--on-match",
        "replace",
        STAFF_EXPORT,
    ]);
    assert!(!run.status.success());
}

#[test]
fn a_data_directory_in_use_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let lock = std::fs::File::create(data.join("elzevir.lock")).unwrap();
    lock.lock().unwrap();
    let run = elzevir(&["export", "--data-dir", data.to_str().unwrap()]);
    assert!(!run.status.success());
    assert!(text(&run.stderr).contains("another Elzevir process"));
    drop(lock);
    assert!(
        elzevir(&["export", "--data-dir", data.to_str().unwrap()])
            .status
            .success()
    );
}

#[test]
fn a_koha_dump_brings_its_patrons_once() {
    // docs/specs/migration/koha-patrons.md: the dump as `koha-dump` writes it, gzipped.
    let dump = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../elzevir-app/tests/data/koha-patrons.sql"
    ))
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let gz = path(dir.path(), "library-2026-11-26.sql.gz");
    let mut encoder = flate2::write::GzEncoder::new(
        std::fs::File::create(&gz).unwrap(),
        flate2::Compression::fast(),
    );
    std::io::Write::write_all(&mut encoder, &dump).unwrap();
    encoder.finish().unwrap();
    let data = path(dir.path(), "data");
    let first = elzevir(&["migrate-koha", "--data-dir", &data, &gz]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    let report = text(&first.stdout);
    for line in [
        "branches: 2 created, 0 updated",
        "patron categories: 3 created, 0 found by name, 1 with the default period of 12 months",
        "patrons: 3 migrated, 0 already migrated, 3 left out, 1 with staff permissions in Koha",
        "  borrowernumber 3: no card number, or a longer one than 32 characters",
        "  borrowernumber 4: branchcode not in branches",
        "  borrowernumber 5: categorycode not in categories",
        // The school's account is superlibrarian, with no password (staff-profiles.md).
        "staff accounts: 1 migrated (1 without a password, 0 with their own permissions past \
         the profile limit), 0 left out for a login in use, 0 without Koha's staff interface, \
         0 without a login, 0 with a login the Elzevir does not accept",
        "staff profiles: 1 created, 0 existing used",
        "restrictions: 7 migrated, 1 already ended",
        "restriction types: 1 added to the register; 0 comments cut to 500 characters",
        "payment methods: 0 added to the register",
        "OPAC passwords: 1 migrated, 1 in a format older than bcrypt left out",
        "  email: 1",
        "  userid: 2",
        // No catalog in this directory: the loans and holds wait for it.
        "loans: 0 migrated, 6 left out",
        "  issue_id 6: a number, patron, Item or date missing",
        "  issue_id 3: patron not migrated",
        "  issue_id 1: no Item, or two, with its itemnumber or barcode",
        "holds: 0 migrated, 6 left out, 1 suspended, 2 with a cancellation request (1 repeated requests dropped), 1 queued with an end date",
        "  reserve_id 4: no record, or two, with its biblionumber",
        "loans and holds already migrated: 0",
        "patron accounts: 2 migrated with 5 lines and 4 offsets, 0 already migrated, 1 left out",
        "  borrowernumber 3: patron not migrated",
        "account lines left out: 1; offsets left out: 1; amounts rounded to cents: 1",
        "  accountlines_id 6: a number, patron, type, amount or date missing",
        "  REPLACEMENT: 1",
        "  MULTA_LOCAL: 1",
        "returned loans: 0 migrated (0 in a reading history, the others without patron), 0 already migrated, 6 left out",
        "  issue_id 15: a number, patron, Item or date missing",
        "  issue_id 10: no Item, or two, with its itemnumber or barcode",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    // No name, card number or address of a patron reaches the report.
    for private in ["Silva", "A0001", "Acácias", "ana@example.org"] {
        assert!(!report.contains(private), "{private} in the report");
    }
    let again = elzevir(&["migrate-koha", "--data-dir", &data, &gz]);
    let again = text(&again.stdout);
    assert!(again.contains("patrons: 0 migrated, 3 already migrated"));
    assert!(again.contains("staff accounts: 0 migrated (0 without a password"));
    assert!(again.contains("1 left out for a login in use"));
    assert!(
        again
            .contains("patron accounts: 0 migrated with 0 lines and 0 offsets, 2 already migrated")
    );
    let broken = path(dir.path(), "broken.sql");
    std::fs::write(
        &broken,
        "CREATE TABLE `branches` (`branchcode` varchar(10));\n",
    )
    .unwrap();
    let refused = elzevir(&["migrate-koha", "--data-dir", &data, &broken]);
    assert!(!refused.status.success());
    assert!(text(&refused.stderr).contains("no Koha patrons in this dump"));
}

#[test]
fn koha_news_come_once_and_the_report_has_no_text() {
    // docs/specs/interface/news-and-pages.md, items 20 to 24: the news recorded on the
    // oracle.
    let dump = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../elzevir-store/tests/data/koha-contents-oracle.sql"
    );
    let dir = tempfile::tempdir().unwrap();
    let data = path(dir.path(), "data");
    let wrong = elzevir(&["migrate-koha", "--data-dir", &data, "--lang", "fr", dump]);
    assert!(!wrong.status.success());
    assert!(text(&wrong.stderr).contains("--lang must be en or pt-BR"));
    let first = elzevir(&["migrate-koha", "--data-dir", &data, "--lang", "pt-BR", dump]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    let report = text(&first.stdout);
    for line in [
        "news and pages: 11 news, 0 pages and 0 home page blocks migrated, 0 from an \
         earlier switch replaced; 1 images kept, 0 already kept; 0 titled from their text; \
         5 positions moved to keep Koha's order; 0 blocks given a position to keep Koha's \
         order; 0 texts in other languages brought, 0 left out; 0 without their author's staff \
         account",
        "news and pages HTML dropped: 1 scripts",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    for text_of_a_news in ["Horário", "Abrimos", "Clube"] {
        assert!(
            !report.contains(text_of_a_news),
            "{text_of_a_news} in the report"
        );
    }
    let again = elzevir(&["migrate-koha", "--data-dir", &data, "--lang", "pt-BR", dump]);
    assert!(text(&again.stdout).contains(
        "11 news, 0 pages and 0 home page blocks migrated, 11 from an earlier switch \
         replaced; 0 images kept, 1 already kept"
    ));
}

#[test]
fn a_koha_attribute_type_gives_the_external_identifiers() {
    // docs/specs/circulation/patron-attributes.md, item 17a.
    let dir = tempfile::tempdir().unwrap();
    let data = path(dir.path(), "data");
    let sql = path(dir.path(), "koha.sql");
    let dump = [
        include_str!("../../elzevir-app/tests/data/koha-patrons.sql"),
        include_str!("../../elzevir-app/tests/data/koha-attributes.sql"),
    ];
    std::fs::write(&sql, dump.join("\n")).unwrap();
    let migrate = |code: &str| {
        let option = ["--external-id-attribute", code];
        elzevir(&[
            "migrate-koha",
            "--data-dir",
            &data,
            option[0],
            option[1],
            &sql,
        ])
    };
    let refused = migrate("MATRICULA");
    assert!(!refused.status.success());
    let said = text(&refused.stderr);
    assert!(
        said.contains(
            "no patron attribute type with this code (it has: TURNO, ESCOLA, FORM, VAZIO)"
        ),
        "{said}"
    );
    let done = migrate("ESCOLA");
    assert!(done.status.success(), "{}", text(&done.stderr));
    let report = text(&done.stdout);
    for line in [
        // The refused run wrote nothing: every field is new here.
        "patron attributes: 3 fields created (2 options), 0 already migrated, 0 types left out \
         for a taken name",
        "external identifiers: 1 given from attribute type ESCOLA",
        "  ESCOLA: 1 unique value another patron holds",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    assert!(!report.contains("Escola A"), "a value in the report");
}

#[test]
fn koha_preferences_become_an_elzevir_toml() {
    // docs/specs/migration/koha-preferences.md: a whole-database dump, with a table the
    // importer skips.
    let dump = "CREATE DATABASE /*!32312 IF NOT EXISTS*/ `koha_library`;\nUSE `koha_library`;\n\
        CREATE TABLE `borrowers` (`borrowernumber` int(11) NOT NULL, `surname` mediumtext);\n\
        INSERT INTO `borrowers` VALUES (1,'Fictícia');\n\
        CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL DEFAULT '', \
        `value` mediumtext DEFAULT NULL, `options` mediumtext DEFAULT NULL, \
        `explanation` mediumtext DEFAULT NULL, `type` varchar(20) DEFAULT NULL, \
        PRIMARY KEY (`variable`)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;\n\
        INSERT INTO `systempreferences` VALUES \
        ('QueryAutoTruncate','0',NULL,NULL,'YesNo'),\
        ('PatronAnonymizeDelay','1095','','','Integer'),\
        ('OAI-PMH','1',NULL,NULL,'YesNo'),\
        ('OAI-PMH:archiveID','biblioteca',NULL,NULL,'Free'),\
        ('LibraryName','Biblioteca Pública de Exemplo',NULL,NULL,'Free'),\
        ('OpacResetPassword','1',NULL,NULL,'YesNo'),\
        ('OPACBaseURL','https://opac.example.org/',NULL,NULL,'Free'),\
        ('OpacAllowSharingPrivateLists','1',NULL,NULL,'YesNo'),\
        ('OpacAllowPublicListCreation','1',NULL,NULL,'YesNo'),\
        ('OPACUserCSS','#logo { display: none; }\\n',NULL,NULL,'free'),\
        ('SMSSendPassword','fictícia',NULL,NULL,'free'),\
        ('dateformat','us','metric|us|iso|dmydot','','Choice'),\
        ('LocalPreference','x',NULL,NULL,NULL),\
        ('maxoutstanding','5','','','Integer');\n";
    let dir = tempfile::tempdir().unwrap();
    let sql = path(dir.path(), "koha.sql");
    std::fs::write(&sql, dump).unwrap();
    let output = elzevir(&["import-koha-prefs", &sql]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let toml = text(&output.stdout);
    for line in [
        "[search]",
        "complete_words = false",
        "# [privacy]",
        "# anonymize_expired_days = 1095",
        "[oai]",
        "enabled = false",
        "repository_identifier = \"biblioteca\"",
        "repository_name = \"Biblioteca Pública de Exemplo\"",
        "[opac]",
        "address = \"https://opac.example.org\"",
        "[koha_legacy]",
        "OPACUserCSS = \"#logo { display: none; }\\n\"",
        "LocalPreference = \"x\"",
        "# SMSSendPassword: a password or a key, not copied",
    ] {
        assert!(
            toml.lines().any(|found| found == line),
            "{line} not in\n{toml}"
        );
    }
    // At Koha's default: left out.
    assert!(!toml.contains("dateformat") && !toml.contains("maxoutstanding"));
    assert!(!toml.contains("fictícia"));
    let report = text(&output.stderr);
    for line in [
        "system preferences: 14 read, 3 at Koha's default left out, 5 in fields, 2 in [koha_legacy] (1 not from Koha 26.05), 1 passwords or keys not copied",
        "  OpacAllowSharingPrivateLists: policy choice opac.account.list_sharing, saved by switch-from-koha",
        "OpacAllowPublicListCreation was on: patron lists are private in Elzevir; patrons' public lists come as library lists",
        "  QueryAutoTruncate -> [search] complete_words",
        // The three lists (koha-preferences.md, items 10 to 12).
        "applied (7):",
        "stored without effect, in [koha_legacy] (1):",
        "  PatronAnonymizeDelay: written to [privacy] anonymize_expired_days, turned off: the library decides",
        "expired patrons are not anonymized until the library takes the comment marks off [privacy] anonymize_expired_days",
        "not brought (3):",
        "  LocalPreference: not a Koha 26.05 preference",
        "  OPACUserCSS: Elzevir's interface does it its own way",
        "  SMSSendPassword: a password or a key, not copied",
        "OAI-PMH was on in Koha: [oai] is written turned off; check it and set enabled = true",
        "Koha sent e-mail for password recovery or self-registration: set [notices.email]; both then work by themselves",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    let refused = elzevir(&["import-koha-prefs", &path(dir.path(), "missing.sql")]);
    assert!(!refused.status.success());
}

/// A record of the synthetic catalog, as `biblio_metadata.metadata` keeps it.
fn marcxml(biblionumber: u32, title: &str) -> String {
    marcxml_with(biblionumber, title, "")
}

/// A record with `fields` before its title.
fn marcxml_with(biblionumber: u32, title: &str, fields: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\\n<record xmlns=\"http://www.loc.gov/MARC21/slim\">\
         <leader>00000nam a2200000 a 4500</leader>{fields}\
         <datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">{title}</subfield></datafield>\
         <datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield code=\"c\">{biblionumber}</subfield>\
         <subfield code=\"d\">{biblionumber}</subfield></datafield></record>"
    )
}

/// A PNG of `width` × 40 pixels as an `X'…'` literal of `MySQL`, a fictional cover.
fn cover_literal(width: u32) -> String {
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        width,
        40,
        image::Rgb([30, 60, 90]),
    ))
    .write_with_encoder(image::codecs::png::PngEncoder::new(&mut bytes))
    .unwrap();
    let hex = bytes.iter().fold(String::new(), |mut hex, byte| {
        std::fmt::Write::write_fmt(&mut hex, format_args!("{byte:02X}")).unwrap();
        hex
    });
    format!("X'{hex}'")
}

/// The patrons' synthetic dump, with the catalog, the item types, the preferences and the
/// covers of the same database, and the patrons' dump alone.
/// Koha's search filters of `switch_dump` (advanced-search.md, item 57): a staff filter,
/// one only for the OPAC, one whose name repeats the first's in capitals, one unreadable.
const SEARCH_FILTERS: &str = "CREATE TABLE `search_filters` (`search_filter_id` int(11) NOT NULL, `name` varchar(255) NOT NULL, \
     `query` mediumtext, `limits` mediumtext, `opac` tinyint(1) NOT NULL, `staff_client` tinyint(1) NOT NULL);\n\
     INSERT INTO `search_filters` VALUES \
     (1,'Romances do centro','{\"operators\":[],\"operands\":[\"cortiço\",\"\"],\"indexes\":[\"ti\",null]}',\
     '{\"limits\":[\"branch:CTR\",\"available\",\"mc-itype,phr:LIV\"]}',0,1),\
     (2,'Só no OPAC','{\"operands\":[\"x\"]}','{\"limits\":[]}',1,0),\
     (3,'ROMANCES DO CENTRO','{\"operands\":[\"y\"]}','{\"limits\":[]}',1,1),\
     (4,'Quebrado','{nada','{\"limits\":[]}',0,1);\n";

/// A fictional authority record of the switch's dump (authority-merge.md, item 36).
const AUTHORITY_ONE: &str = "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nz  a2200000n  4500</leader>\
    <controlfield tag=\"001\">1</controlfield><datafield tag=\"100\" ind1=\"1\" ind2=\" \">\
    <subfield code=\"a\">Ferraz, Clara</subfield></datafield></record>";
/// The headings of a record of the dump that name authority records by `$9`.
const LINKED_HEADINGS: &str = "<datafield tag=\"100\" ind1=\"1\" ind2=\" \"><subfield code=\"a\">Ferraz, Clara,</subfield>\
    <subfield code=\"9\">1</subfield></datafield><datafield tag=\"700\" ind1=\"1\" ind2=\" \">\
    <subfield code=\"a\">Lobo, Inês</subfield><subfield code=\"e\">ilustradora</subfield><subfield code=\"9\">77</subfield></datafield>";
/// A second one, whose `500` names the first by `$9` (item 38).
const AUTHORITY_THREE: &str = "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nz  a2200000n  4500</leader>\
    <controlfield tag=\"001\">3</controlfield><datafield tag=\"100\" ind1=\"1\" ind2=\" \">\
    <subfield code=\"a\">Ferraz, C.</subfield></datafield><datafield tag=\"500\" ind1=\"1\" ind2=\" \">\
    <subfield code=\"a\">Ferraz, Clara</subfield><subfield code=\"9\">1</subfield></datafield></record>";

/// Koha's opening hours: a closed weekday, one that comes, one that closes before it opens and
/// one of a branch the Elzevir does not have (koha-cutover.md, item 7b.1).
const LIBRARY_HOURS: &str = "CREATE TABLE `library_hours` (`library_id` varchar(10) NOT NULL, `day` enum('0','1','2','3','4','5','6') NOT NULL, \
    `open_time` time DEFAULT NULL, `close_time` time DEFAULT NULL);\n\
    INSERT INTO `library_hours` VALUES ('CTR','0',NULL,NULL),('CTR','1','08:00:00','18:00:00'),\
    ('CTR','2','18:00:00','08:00:00'),('LUA','1','08:00:00','18:00:00');\n";

/// The single days of the calendar (koha-cutover.md, item 7b).
const SPECIAL_HOLIDAYS: &str = "\
CREATE TABLE `special_holidays` (`id` int(11) NOT NULL, `branchcode` varchar(10) NOT NULL, \
`day` smallint(6) NOT NULL, `month` smallint(6) NOT NULL, `year` smallint(6) NOT NULL, \
`isexception` smallint(1) NOT NULL, `title` varchar(50) NOT NULL, `description` mediumtext NOT NULL);
INSERT INTO `special_holidays` VALUES (1,'NRT',24,12,2026,0,'Véspera',''),\
(2,'CTR',27,12,2026,1,'Aberto',''),(3,'NRT',24,12,2026,1,'Aberto',''),\
(4,'CTR',31,4,2026,0,'Nunca','');
";

/// The names Koha gives to locations and collections (koha-cutover.md, item 8a), and to the
/// groups of its reports (item 9b1).
const PLACE_VALUES: &str = "\
CREATE TABLE `authorised_values` (`id` int(11) NOT NULL, `category` varchar(32) NOT NULL, \
`authorised_value` varchar(80) NOT NULL, `lib` varchar(200), `lib_opac` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'LOC','GER','Estantes gerais',NULL),\
(2,'LOC','REF','Referência',NULL),(3,'LOC','MID','',NULL),(4,'CCODE','LIT','Literatura',NULL),\
(5,'REPORT_GROUP','CIRC','Circulação',NULL),(6,'REPORT_SUBGROUP','SEM','Semanais','CIRC'),\
(7,'REPORT_SUBGROUP','X','Solto',NULL);
";

/// Koha's groups of branches: two of branches, one empty and one of a branch not here.
const LIBRARY_GROUPS: &str =
    "CREATE TABLE `library_groups` (`id` int(11) NOT NULL, `parent_id` int(11), \
`branchcode` varchar(10), `title` varchar(100), `ft_local_hold_group` tinyint(1) NOT NULL);
INSERT INTO `library_groups` VALUES (1,NULL,NULL,'Rede',1),(2,1,'CTR',NULL,0),(3,1,'NRT',NULL,0),\
(4,NULL,NULL,'Vazio',1),(5,NULL,NULL,'Longe',1),(6,5,'LUA',NULL,0);
";

#[expect(clippy::too_many_lines, reason = "the whole dump, in one place")]
fn switch_dump() -> (String, String) {
    let patrons = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../elzevir-app/tests/data/koha-patrons.sql"
    ))
    .unwrap();
    let items = "  `homebranch` varchar(10) DEFAULT NULL,\n  PRIMARY KEY (`itemnumber`)";
    assert!(patrons.contains(items));
    let rows =
        "(100,10,'B100','CTR'),(101,10,'B101','CTR'),(110,11,'B110','CTR'),(120,11,'B120','CTR')";
    assert!(patrons.contains(rows));
    let (_, after_covers) = patrons.split_once("CREATE TABLE `cover_images`").unwrap();
    let (old_covers, _) = after_covers.split_once("UNLOCK TABLES;").unwrap();
    let old_covers = format!("CREATE TABLE `cover_images`{old_covers}");
    let dump = patrons.clone()
        .replace(
            items,
            "  `homebranch` varchar(10) DEFAULT NULL,\n  `holdingbranch` varchar(10) DEFAULT NULL,\n  \
             `itype` varchar(10) DEFAULT NULL,\n  `location` varchar(80) DEFAULT NULL,\n  \
             `ccode` varchar(80) DEFAULT NULL,\n  PRIMARY KEY (`itemnumber`)",
        )
        .replace(
            rows,
            "(100,10,'B100','CTR','CTR','LIV','GER','LIT'),\
             (101,10,'B101','CTR','CTR','LIV','GER',NULL),\
             (110,11,'B110','CTR','CTR','DVD','MID',NULL),\
             (120,11,'B120','NRT','NRT','LIV','GER',NULL),\
             (130,12,'B130','LUA','LUA','LIV',NULL,NULL)",
        )
        .replace(
            "-- Dump completed",
            &format!(
                "CREATE TABLE `itemtypes` (`itemtype` varchar(10) NOT NULL, `description` longtext);\n\
                 INSERT INTO `itemtypes` VALUES ('LIV','Livros'),('REV','Revistas');\n\
                 INSERT INTO `auth_header` (`authid`, `marcxml`) VALUES (1,'{a1}'),(2,NULL);\n\
                 INSERT INTO `AUTH_HEADER` (`authid`, `marcxml`) VALUES (3,'{a3}');\n\
                 CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL, \
                 `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);\n\
                 INSERT INTO `biblio_metadata` VALUES (1,10,'marcxml','MARC21','{}'),(2,11,'marcxml','MARC21','{}'),\
                 (3,12,'marcxml','MARC21','{}');\n\
                 CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);\n\
                 INSERT INTO `systempreferences` VALUES ('PatronAnonymizeDelay','1095'),('LocalPreference','x'),\
                 ('UseBranchTransferLimits','1'),('BranchTransferLimitsType','itemtype'),('StaticHoldsQueueWeight','NRT, LUA,NRT'),\
                 ('PatronSelfRegistration','1'),('PatronSelfRegistrationDefaultCategory','est'),\
                 ('PatronSelfRegistrationLibraryList','NRT|ZZZ'),('LibraryName','Biblioteca<br>Exemplo'),\
                 ('suggestionPatronCategoryExceptions','EST'),\
                 ('OPACUserJS','alert(1)');\n\
                 CREATE TABLE `branch_transfer_limits` (`limitId` int(8) NOT NULL, `toBranch` varchar(10) NOT NULL, \
                 `fromBranch` varchar(10) NOT NULL, `itemtype` varchar(10), `ccode` varchar(80));\n\
                 INSERT INTO `branch_transfer_limits` VALUES (1,'CTR','NRT','LIV',NULL),(2,'LUA','CTR','LIV',NULL),\
                 (3,'CTR','CTR','LIV',NULL),(4,'CTR','NRT',NULL,'X');\n\
                 CREATE TABLE `branchtransfers` (`branchtransfer_id` int(12) NOT NULL, `itemnumber` int(11) NOT NULL, \
                 `daterequested` timestamp NOT NULL, `datesent` datetime, `frombranch` varchar(10) NOT NULL, \
                 `datearrived` datetime, `datecancelled` datetime, `tobranch` varchar(10) NOT NULL, \
                 `comments` longtext, `reason` varchar(30), `cancellation_reason` varchar(30));\n\
                 INSERT INTO `branchtransfers` VALUES \
                 (1,100,'2026-11-30 13:00:00','2026-11-30 10:05:00','CTR',NULL,NULL,'NRT',NULL,'Manual',NULL),\
                 (2,100,'2026-12-01 12:00:00','2026-12-01 09:00:00','CTR',NULL,NULL,'NRT',NULL,'ReturnToHome',NULL),\
                 (3,101,'2026-12-01 12:00:00',NULL,'CTR',NULL,NULL,'NRT',NULL,'StockrotationAdvance',NULL),\
                 (4,110,'2026-12-01 12:00:00','2026-12-01 09:00:00','CTR','2026-12-02 09:00:00',NULL,'NRT',NULL,'Manual',NULL),\
                 (5,120,'2026-12-01 12:00:00','2026-12-01 09:00:00','NRT',NULL,NULL,'LUA',NULL,'Manual',NULL),\
                 (6,999,'2026-12-01 12:00:00','2026-12-01 09:00:00','CTR',NULL,NULL,'NRT',NULL,'Manual',NULL);\n\
                 CREATE TABLE `circulation_rules` (`id` int(11) NOT NULL, `branchcode` varchar(10), \
                 `categorycode` varchar(10), `itemtype` varchar(10), `rule_name` varchar(32) NOT NULL, \
                 `rule_value` varchar(32) NOT NULL);\n\
                 INSERT INTO `circulation_rules` VALUES (1,NULL,NULL,NULL,'issuelength','21'),\
                 (2,'CTR','ADU','LIV','issuelength','14'),(3,NULL,NULL,'REV','renewalsallowed','0'),\
                 (4,'LUA',NULL,NULL,'issuelength','7'),(5,NULL,NULL,NULL,'no_such_rule','1');\n\
                 CREATE TABLE `repeatable_holidays` (`id` int(11) NOT NULL, `branchcode` varchar(10) NOT NULL, \
                 `weekday` smallint(6), `day` smallint(6), `month` smallint(6), `title` varchar(50) NOT NULL, \
                 `description` mediumtext NOT NULL);\n\
                 INSERT INTO `repeatable_holidays` VALUES (1,'CTR',0,NULL,NULL,'Domingo',''),\
                 (2,'CTR',NULL,25,12,'','Fechado o dia todo'),(3,'LUA',6,NULL,NULL,'Sábado','');\n\
                 {SPECIAL_HOLIDAYS}\
                 {LIBRARY_HOURS}{LIBRARY_GROUPS}\
                 {PLACE_VALUES}\
                 {SEARCH_FILTERS}\
                 -- Dump completed",
                // Its author names authority 1 by `$9`, and its illustrator a record that
                // did not come (authority-merge.md, items 39 and 40).
                marcxml_with(10, "Memórias de um sargento de milícias", LINKED_HEADINGS),
                marcxml(11, "O cortiço"),
                marcxml(12, "Dom Casmurro"),
                a1 = AUTHORITY_ONE,
                a3 = AUTHORITY_THREE,
            ),
        )
        // Koha 26.05's `cover_images`, in place of the older one the patrons' dump has.
        .replace(
            &old_covers,
            &format!(
                "CREATE TABLE `cover_images` (`imagenumber` int(11) NOT NULL, `biblionumber` int(11), \
                 `itemnumber` int(11), `mimetype` varchar(15) NOT NULL, `imagefile` mediumblob NOT NULL, \
                 `thumbnail` mediumblob NOT NULL, `timestamp` timestamp NOT NULL);\n\
                 INSERT INTO `cover_images` VALUES (7,10,NULL,'image/png',{},X'00','2026-11-20 10:00:00'),\
                 (3,10,100,'image/png',{},X'00','2026-11-20 10:00:00'),\
                 (4,12,NULL,'image/png',{},X'00','2026-11-20 10:00:00'),\
                 (5,NULL,110,'image/png',{},X'00','2026-11-20 10:00:00');\n",
                cover_literal(37),
                cover_literal(33),
                cover_literal(34),
                cover_literal(35)
            ),
        );
    (dump, patrons)
}

/// The groups of `switch_dump`: LUA is not a branch of the Elzevir (branch-groups.md, item 19).
const GROUPS_LINE: &str = "groups of branches: 1 made, 1 with no branch and 0 that were only a \
    level left out, and not made because the Elzevir has the name or none of the branches: Longe";

/// The limits of `switch_dump`: LUA is not a branch of the Elzevir, row 3 names one
/// branch twice and row 4 has no item type (transfers.md, item 14).
const LIMITS_LINE: &str = "branch transfer limits: 1 set, 0 left out because \
    UseBranchTransferLimits is off, 0 because they limit by collection, 2 incomplete, 1 naming \
    a branch or itemtype not in the Elzevir";

/// The limits, calendar, open transfers, appearance and search filters of `switch_dump`: transfer 4
/// arrived, so it is not read (transfers.md, item 17), and the style script is named, not
/// copied (appearance.md, item 9).
const SWITCH_LINES: [&str; 25] = [
    GROUPS_LINE,
    LIMITS_LINE,
    // NRT is named twice and counts once, and CTR is not in Koha's list (holds-to-pull.md, item 29).
    "order of the branches that pull for holds: 1 set, not in the Elzevir: LUA, and asked last, because Koha's list never asks them: Biblioteca Central",
    // The names of Koha's lists, for the places the Items use (koha-cutover.md, item 8a).
    "locations: 1 named as in Koha, 0 already named, 1 in Koha's list that nothing uses, which do not come",
    "collections: 1 named as in Koha, 0 already named, 0 in Koha's list that nothing uses, which do not come",
    "  1 without a name in Koha, or with a code or name too long: they keep the code",
    "calendar: 4 entries set, 3 rows left out, 1 without a title in Koha, 0 with the description cut",
    "  repeatable_holidays id 3: branchcode not in the Elzevir",
    "  special_holidays id 1: an earlier row of the branch names the same day",
    "  special_holidays id 4: a day that does not exist",
    "opening hours: 1 set, 2 left out",
    "  library_hours CTR weekday 2: it does not close after it opens",
    "  library_hours LUA weekday 1: library_id not in the Elzevir",
    "open transfers: 1 migrated, 0 already migrated, 4 left out",
    "  branchtransfer_id 1: another open transfer of the Item comes",
    "  branchtransfer_id 3: asked for but never sent",
    "  branchtransfer_id 5: branchcode not in branches",
    "  branchtransfer_id 6: no Item, or two, with its itemnumber or barcode",
    "appearance: the library's name came from LibraryName",
    "appearance: not carried over, pick the logo and color in Elzevir: OPACUserJS",
    // The staff's filters become saved searches (advanced-search.md, item 57).
    "saved searches: 1 brought from Koha's search filters, 1 with a name already saved",
    "search filter 3 \"ROMANCES DO CENTRO\" not brought: its name is already saved",
    "search filter 2 \"Só no OPAC\" left out: shown only in the OPAC, which has no saved searches",
    "search filter 4 \"Quebrado\" left out: query or limits unreadable",
    // The groups of its reports come by name (reports.md, "Reports of the institution").
    "groups of reports: 2 brought from Koha by name, 0 already here, 1 without a name or a group left out",
];

/// The steps the switch times in its report.
const SWITCH_STEPS: [&str; 6] = [
    "reading the dump",
    "preferences",
    "catalog",
    "circulation",
    "covers",
    "search index",
];

/// The covers of `switch_dump`: record 12 was refused (covers.md, items 14 to 17).
const COVER_LINES: [&str; 4] = [
    "covers: 2 migrated to 1 Instances, 0 from an earlier switch replaced; 1 of them covers \
     of an Item, kept on its record",
    "covers left out: 1 whose record did not come",
    "covers left out: 1: a cover of an Item without its record",
    "covers: Koha had local covers off in the staff interface and the OPAC; Elzevir shows \
     them everywhere",
];

/// Koha's codes became the names the switch gave the category and the branch, which the
/// server finds when it starts (koha-preferences.md, item 4).
fn self_registration_after_the_switch(dir: &Path, toml: &str) {
    for line in [
        "self_registration_category = \"Estudante\"",
        "self_registration_branches = [\"Ramal Norte\"]",
    ] {
        assert!(
            toml.lines().any(|found| found == line),
            "{line} not in\n{toml}"
        );
    }
    let store = elzevir_store::ElzevirStore::open(
        &dir.join("data/elzevir.db"),
        &elzevir_store::StoreConfig::default(),
        elzevir_store::ElzevirHandler,
    )
    .unwrap();
    let offer = store
        .registration_offer("Estudante", &["Ramal Norte".to_owned()])
        .unwrap()
        .unwrap();
    assert_eq!(offer.branches.len(), 1);
    // The marks name the same, and stand over the file (patron-account.md, item 35).
    let marked = elzevir_app::self_registration::SelfRegistrations::marked(&store).unwrap();
    assert_eq!(marked, Some(offer));
    // `suggestionPatronCategoryExceptions` marks its category alone (suggestions.md, item 5).
    let categories = elzevir_app::patrons::PatronDesk::categories(&store).unwrap();
    let refused: Vec<&str> = categories
        .iter()
        .filter(|category| category.may_suggest == Some(false))
        .map(|category| category.name.as_str())
        .collect();
    assert_eq!(refused, ["Estudante"]);
    // Koha's `LibraryName` is the library's name (appearance.md, item 8).
    let appearance = elzevir_app::appearance::AppearanceSettings::appearance(&store).unwrap();
    assert_eq!(
        appearance
            .name
            .as_ref()
            .map(elzevir_app::appearance::LibraryName::as_str),
        Some("Biblioteca Exemplo")
    );
    drop(store);
}

/// The staff's search filter is a saved search with its title row, its branch as the place
/// Koha's code became and "available now"; the item type has no filter in Elzevir.
fn saved_search_after_the_switch(dir: &Path) {
    use elzevir_app::worklist::WorkListReader;
    let store = elzevir_store::ElzevirStore::open(
        &dir.join("data/elzevir.db"),
        &elzevir_store::StoreConfig::default(),
        elzevir_store::ElzevirHandler,
    )
    .unwrap();
    let saved = store.saved_searches().unwrap();
    assert_eq!(saved.len(), 1, "{saved:?}");
    let search = saved.first().unwrap();
    assert_eq!(search.name, "Romances do centro");
    let address = &search.address;
    assert!(address.starts_with("q=corti%C3%A7o&in=title"), "{address}");
    assert!(
        address.contains("&f=branch%3A") && address.contains("&f=availability%3Aavailable"),
        "{address}"
    );
    assert!(!address.contains("LIV"), "{address}");
    drop(store);
}

/// The shelving locations of both branches and the collection have Koha's names, and the one
/// Koha never named keeps its code (koha-cutover.md, item 8a).
fn place_names_after_the_switch(data: &str) {
    let database = rusqlite::Connection::open(Path::new(data).join("elzevir.db")).unwrap();
    let names: Vec<String> = database
        .prepare(
            "SELECT name FROM sublocations UNION ALL SELECT name FROM collections ORDER BY name",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        names,
        ["Estantes gerais", "Estantes gerais", "Literatura", "MID"]
    );
}

/// The author is the authority record's agent, its heading the record's; the
/// illustrator stays a typed heading (authority-merge.md, items 39 to 41).
fn linked_headings_after_the_switch(data: &str) {
    let database = rusqlite::Connection::open(Path::new(data).join("elzevir.db")).unwrap();
    let linked: (i64, i64) = database
        .query_row(
            "SELECT count(*) FILTER (WHERE n.id IS NOT NULL AND a.heading='Ferraz, Clara'), \
             count(*) FILTER (WHERE n.id IS NULL AND a.heading='Lobo, Inês') \
             FROM contributions c JOIN agents a ON a.id=c.agent_id \
             LEFT JOIN authority_nodes n ON n.agent_id=a.id",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(linked, (1, 1));
    // The source keeps the field as Koha had it: `$9` and no `$0`.
    let kept: (i64, i64) = database
        .query_row(
            "SELECT count(*) FILTER (WHERE instr(record, X'1F39311E')), \
             count(*) FILTER (WHERE instr(record, CAST('(Koha)1' AS BLOB))) FROM source_records",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(kept, (1, 0));
    drop(database);
}

/// The index is ready before the first `serve`.
fn the_index_is_ready_after_the_switch(dir: &Path) {
    let index = elzevir_search::TantivyIndex::open(
        &dir.join("data/index"),
        elzevir_app::parallelism::Parallelism::Serial,
    )
    .unwrap();
    let found = elzevir_app::search::SearchIndex::search(
        &index,
        &elzevir_app::search::SearchQuery::words("cortiço"),
        elzevir_app::search::SearchScope::Staff,
        0,
        10,
    )
    .unwrap();
    assert_eq!(found.hits.len(), 1);
}

#[test]
fn a_koha_dump_switches_to_elzevir_in_one_command() {
    // docs/specs/migration/koha-cutover.md.
    let (dump, patrons) = switch_dump();
    let dir = tempfile::tempdir().unwrap();
    let sql = path(dir.path(), "library-2026-11-27.sql");
    std::fs::write(&sql, &dump).unwrap();
    let data = path(dir.path(), "data");
    let switch = elzevir(&["switch-from-koha", "--rehearsal", "--data-dir", &data, &sql]);
    assert!(switch.status.success(), "{}", text(&switch.stderr));
    let report = text(&switch.stdout);
    for line in [
        "written to elzevir.toml",
        "branches: 2 created, 0 updated",
        "patrons: 3 migrated, 0 already migrated, 3 left out, 1 with staff permissions in Koha",
        "staff profiles: 1 created, 0 existing used",
        // DVD has no row in `itemtypes`: named by its code; REV only a rule names.
        "item types: 3 created with Koha's names",
        "circulation rules: 3 set, 2 left out",
        "  id 4: issuelength = \"7\" (branch LUA, category any, item type any): branchcode not in the Elzevir",
        "  id 5: a rule_name Koha 26.05 does not have",
        // A branch not in `branches` refuses its record, as the import does.
        "records: 3 read, 2 stored, 1 refused",
        "  biblionumber 12: unknown branch `LUA`",
        "Items: 4 stored, 0 refused",
        "authority records: 2 brought, 1 left out, 1 see-also links, 0 see-also fields without a record, 0 identifiers already claimed",
        "  authid 2: no MARCXML",
        "authority links by $9: 1 fields in 1 records, 0 written otherwise in the record; not followed: \
         1 naming no authority record, 0 of another class or kind, 0 with other subdivisions, \
         0 naming a name-title, 0 with two $9",
        "loans: 2 migrated, 4 left out",
        "loans and holds already migrated: 0",
        "search index: 2 documents",
    ]
    .into_iter()
    .chain(SWITCH_LINES)
    .chain(COVER_LINES)
    {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    for step in SWITCH_STEPS {
        assert!(
            report.contains(&format!("== {step} (")),
            "{step} not in\n{report}"
        );
    }
    linked_headings_after_the_switch(&data);
    place_names_after_the_switch(&data);
    for private in ["Silva", "A0001", "Acácias", "ana@example.org", "alert(1)"] {
        assert!(!report.contains(private), "{private} in the report");
    }
    let toml = std::fs::read_to_string(dir.path().join("data/elzevir.toml")).unwrap();
    // Turned off, for the library to decide (koha-preferences.md, item 4a).
    assert!(
        toml.contains("\n# anonymize_expired_days = 1095\n"),
        "{toml}"
    );
    self_registration_after_the_switch(dir.path(), &toml);
    saved_search_after_the_switch(dir.path());

    the_index_is_ready_after_the_switch(dir.path());

    verify_after_the_switch(dir.path(), &data, &sql);
    parity_after_the_switch(dir.path(), &data);
    desk_day_after_the_switch(dir.path(), &data);

    // A second run finds a catalog and writes nothing.
    let again = elzevir(&["switch-from-koha", "--rehearsal", "--data-dir", &data, &sql]);
    assert!(!again.status.success());
    assert!(text(&again.stderr).contains("starts from a new data directory"));
    assert!(!dir.path().join("data/elzevir.koha.toml").exists());

    // A library that already has its own configuration keeps it; the preferences go beside.
    let configured = dir.path().join("configured");
    std::fs::create_dir(&configured).unwrap();
    std::fs::write(configured.join("elzevir.toml"), "# the library's own\n").unwrap();
    let beside = elzevir(&[
        "switch-from-koha",
        "--rehearsal",
        "--data-dir",
        configured.to_str().unwrap(),
        &sql,
    ]);
    assert!(beside.status.success(), "{}", text(&beside.stderr));
    assert!(text(&beside.stdout).contains("written to elzevir.koha.toml\n"));
    assert_eq!(
        std::fs::read_to_string(configured.join("elzevir.toml")).unwrap(),
        "# the library's own\n"
    );
    assert!(
        std::fs::read_to_string(configured.join("elzevir.koha.toml"))
            .unwrap()
            .contains("\n# anonymize_expired_days = 1095\n")
    );

    // A dump without the catalog is refused before anything is written.
    let fresh = path(dir.path(), "fresh");
    let without = path(dir.path(), "without.sql");
    std::fs::write(&without, patrons).unwrap();
    let refused = elzevir(&[
        "switch-from-koha",
        "--rehearsal",
        "--data-dir",
        &fresh,
        &without,
    ]);
    assert!(!refused.status.success());
    assert!(!dir.path().join("fresh/elzevir.toml").exists());
}

#[test]
fn an_unreadable_record_is_set_aside_and_the_switch_goes_on() {
    // docs/specs/migration/koha-cutover.md, item 8: one record whose MARCXML is broken,
    // with an Item on loan, does not stop the switch of the others.
    let (dump, _) = switch_dump();
    let broken = marcxml(13, "Quincas Borba").replace("</record>", "");
    let dump = dump
        .replace(
            "(3,12,'marcxml','MARC21',",
            &format!("(4,13,'marcxml','MARC21','{broken}'),(3,12,'marcxml','MARC21',"),
        )
        .replace(
            "(130,12,'B130','LUA','LUA','LIV',NULL,NULL)",
            "(130,12,'B130','LUA','LUA','LIV',NULL,NULL),\
             (140,13,'B140','CTR','CTR','LIV',NULL,NULL)",
        )
        .replace(
            ",(6,2,NULL,110,",
            ",(7,1,NULL,140,'2026-12-10 23:59:00','CTR',NULL,NULL,0,0,0,NULL,\
             '2026-11-20 10:00:00','2026-11-20 10:00:00',0,NULL,NULL,NULL),(6,2,NULL,110,",
        );
    assert!(
        dump.contains("(4,13,") && dump.contains("(140,13,") && dump.contains("(7,1,NULL,140,")
    );
    let dir = tempfile::tempdir().unwrap();
    let sql = path(dir.path(), "library.sql");
    std::fs::write(&sql, &dump).unwrap();
    let data = path(dir.path(), "data");
    let switch = elzevir(&["switch-from-koha", "--rehearsal", "--data-dir", &data, &sql]);
    assert!(switch.status.success(), "{}", text(&switch.stderr));
    let report = text(&switch.stdout);
    for line in [
        "records: 4 read, 2 stored, 2 refused",
        "  biblionumber 13: MARCXML the Elzevir cannot read (expected one UTF-8 MARC21 XML \
         record in biblio_metadata.metadata); its Items left out: 140",
        "  biblionumber 12: unknown branch `LUA`",
        "Items: 4 stored, 0 refused",
        "loans: 2 migrated, 5 left out",
        "search index: 2 documents",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    assert!(
        !report.contains("Quincas"),
        "the record's values in the report"
    );

    let verify = elzevir(&["verify-koha", "--data-dir", &data, &sql]);
    assert!(verify.status.success(), "{}", text(&verify.stderr));
    let report = text(&verify.stdout);
    for line in [
        "records: 4 in the dump, 2 in the Elzevir, 2 left out with a cause, 0 differences without a cause",
        "  MARCXML the Elzevir cannot read: 1 (biblionumber 13)",
        "Items: 6 in the dump, 4 in the Elzevir, 2 left out with a cause, 0 differences without a cause",
        "  its record did not come: 2 (itemnumber 130, 140)",
        "loans: 7 in the dump, 2 in the Elzevir, 5 left out with a cause, 0 differences without a cause",
        "  its Item did not come: 2 (issue_id 4, 7)",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    assert!(!report.contains("WITHOUT A CAUSE"), "{report}");
}

/// docs/specs/migration/koha-verification.md: the switched folder has no difference
/// without a cause; a folder without the switch has nothing else.
/// Koha's answers for the switched dump, worked out by hand from its rules and calendar
/// (docs/specs/migration/koha-parity.md).
fn parity_after_the_switch(dir: &Path, data: &str) {
    // Issue 1: patron ADU at CTR, Item 100 of type LIV, issued Thursday 2026-11-05 14:30.
    // Rule 2 lends for 14 days, counted in open days (`useDaysMode` Calendar,
    // `Koha::Calendar::addDays`): CTR closes on Sundays, so 2026-11-08 and 2026-11-15 are
    // skipped and the loan is due on Saturday 2026-11-21. No rule has a fine.
    // No rule allows a renewal (`renewalsallowed` missing), so Koha answers `too_many`
    // before it looks at holds. Back at CTR, the Item fills reserve 1 of patron 2, the
    // first in the queue of record 10: reserve 2 is suspended and reserve 4 is in transit
    // with Item 101 (`CheckReserves`).
    let answers = |due: &str, fine: i64| {
        format!(
            r#"{{"koha_version":"26.05.05.000","now":"2026-12-15 10:00",
                "due_dates":[{{"issue_id":1,"itemnumber":100,"due":"{due}"}}],
                "fines":[{{"issue_id":1,"itemnumber":100,"amount_cents":{fine}}}],
                "renewals":[{{"issue_id":1,"itemnumber":100,"answer":"too_many"}}],
                "holds_on_return":[{{"issue_id":1,"itemnumber":100,"answer":"Reserved borrowernumber 2"}}]}}"#
        )
    };
    let same = path(dir, "answers.json");
    std::fs::write(&same, answers("2026-11-21 23:59", 0)).unwrap();
    let parity = elzevir(&["parity-koha", "--data-dir", data, &same]);
    assert!(
        parity.status.success(),
        "{}{}",
        text(&parity.stdout),
        text(&parity.stderr)
    );
    let report = text(&parity.stdout);
    for line in [
        "due dates: 1 answers from Koha, 1 the same, 0 without a counterpart, 0 different",
        "fines: 1 answers from Koha, 1 the same, 0 without a counterpart, 0 different",
        "renewals: 1 answers from Koha, 1 the same, 0 without a counterpart, 0 different",
        "holds of returned Items: 1 answers from Koha, 1 the same, 0 without a counterpart, 0 different",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }

    let other = path(dir, "other.json");
    std::fs::write(
        &other,
        answers("2026-11-20 23:59", 150)
            .replace(
                r#"{"issue_id":1,"itemnumber":100,"due""#,
                r#"{"issue_id":9,"itemnumber":4242,"due":"2026-11-19 23:59"},{"issue_id":1,"itemnumber":100,"due""#,
            )
            .replace("\"too_many\"", "\"on_reserve\"")
            .replace("Reserved borrowernumber 2", "Waiting borrowernumber 1"),
    )
    .unwrap();
    let parity = elzevir(&["parity-koha", "--data-dir", data, &other]);
    assert!(!parity.status.success());
    let report = text(&parity.stdout);
    for line in [
        "due dates: 2 answers from Koha, 0 the same, 1 without a counterpart, 1 different",
        "  the Item did not come: 1 (issue_id 9)",
        "  DIFFERENT issue_id 1: Koha 2026-11-20 23:59, Elzevir 2026-11-21 23:59",
        "  DIFFERENT issue_id 1: Koha 1.50, Elzevir 0.00",
        "  DIFFERENT issue_id 1: Koha on_reserve, Elzevir too_many",
        "  DIFFERENT issue_id 1: Koha Waiting borrowernumber 1, Elzevir Reserved borrowernumber 2",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
}

/// Koha's day on the switched dump, worked out by hand (docs/specs/migration/desk-day.md):
/// the renewal and the hold of Item 100 are the answers of `parity_after_the_switch`, and
/// patron 1 owes the two overdue fines of 2.00 still outstanding. One of them still grew with
/// the loan of Item 100, whose rule has no fine, so the return brings it to nothing
/// (`_CalculateAndUpdateFine` with a `return_date`; docs/specs/circulation/account.md,
/// item 5b). Writes to the folder, so it runs last.
fn desk_day_after_the_switch(dir: &Path, data: &str) {
    let day = |checkin: &str, owed_after_paying: i64| {
        format!(
            r#"{{"koha_version":"26.05.05.000","steps":[
                {{"op":"renew","itemnumber":100,"at":"2026-12-15 10:00","answer":"too_many","balance_cents":400}},
                {{"op":"checkin","itemnumber":100,"at":"2026-12-15 10:01","answer":"{checkin}","balance_cents":200}},
                {{"op":"pay","borrowernumber":1,"amount_cents":150,"at":"2026-12-15 10:02","answer":"ok","balance_cents":{owed_after_paying}}},
                {{"op":"checkin","itemnumber":4242,"at":"2026-12-15 10:03","answer":"unknown","balance_cents":null}}
            ]}}"#
        )
    };
    let refused = elzevir(&["desk-day", "--data-dir", data, "day.json"]);
    assert!(!refused.status.success());
    assert!(
        text(&refused.stderr).contains("--on-a-copy"),
        "{}",
        text(&refused.stderr)
    );

    let different = path(dir, "day.json");
    std::fs::write(&different, day("ok; Waiting borrowernumber 1", 100)).unwrap();
    let copy = path(dir, "copy");
    copy_dir(Path::new(data), Path::new(&copy));
    let run = elzevir(&["desk-day", "--data-dir", &copy, "--on-a-copy", &different]);
    assert!(!run.status.success());
    let report = text(&run.stdout);
    for line in [
        "Koha 26.05.05.000: 4 steps, 1 the same, 3 different",
        "  DIFFERENT step 2 (checkin): Koha ok; Waiting borrowernumber 1 (owes 200), \
         Elzevir ok; Reserved borrowernumber 2 (owes 200)",
        "  DIFFERENT step 3 (pay): Koha ok (owes 100), Elzevir ok (owes 50)",
        "  DIFFERENT step 4 (checkin): Koha unknown, Elzevir the Item 4242 did not come",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }

    let same = path(dir, "same.json");
    std::fs::write(
        &same,
        day("ok; Reserved borrowernumber 2", 50).replace(
            r#",
                {"op":"checkin","itemnumber":4242,"at":"2026-12-15 10:03","answer":"unknown","balance_cents":null}"#,
            "",
        ),
    )
    .unwrap();
    let run = elzevir(&["desk-day", "--data-dir", data, "--on-a-copy", &same]);
    assert!(
        run.status.success(),
        "{}{}",
        text(&run.stdout),
        text(&run.stderr)
    );
    assert_eq!(
        text(&run.stdout),
        "Koha 26.05.05.000: 3 steps, 3 the same, 0 different\n"
    );
}

/// A copy of a data folder, files only, one level deep.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_file() {
            std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
}

fn verify_after_the_switch(dir: &Path, data: &str, sql: &str) {
    let verify = elzevir(&["verify-koha", "--data-dir", data, sql]);
    assert!(verify.status.success(), "{}", text(&verify.stderr));
    let report = text(&verify.stdout);
    for line in [
        "branches: 2 in the dump, 2 in the Elzevir, 0 left out with a cause, 0 differences without a cause",
        "patrons: 6 in the dump, 3 in the Elzevir, 3 left out with a cause, 0 differences without a cause",
        "  branchcode not in branches: 1 (borrowernumber 4)",
        "records: 3 in the dump, 2 in the Elzevir, 1 left out with a cause, 0 differences without a cause",
        "  a branch the Elzevir lacks (LUA): 1 (biblionumber 12)",
        "standalone authorities: 3 auth_header rows, brought as authority records",
        "Items: 5 in the dump, 4 in the Elzevir, 1 left out with a cause, 0 differences without a cause",
        "  its record did not come: 1 (itemnumber 130)",
        "loans: 6 in the dump, 2 in the Elzevir, 4 left out with a cause, 0 differences without a cause",
        "  its Item came lent by another loan of the dump: 1 (issue_id 5)",
        "holds: 6 in the dump, 4 in the Elzevir, 2 left out with a cause, 0 differences without a cause",
        "  a branch the Elzevir lacks (ZZZ): 1 (reserve_id 6)",
        "patron accounts: 3 in the dump, 2 in the Elzevir, 1 left out with a cause, 0 differences without a cause",
        "returned loans: 6 in the dump, 4 in the Elzevir, 2 left out with a cause, 0 differences without a cause",
        "circulation rules: 5 in the dump, 3 in the Elzevir, 2 left out with a cause, 0 differences without a cause",
        "  a branch the Elzevir lacks (LUA): 1 (id 4)",
        "weekly and annual closings: 3 in the dump, 2 in the Elzevir, 1 left out with a cause, 0 differences without a cause",
        "  a branch the Elzevir lacks (LUA): 1 (repeatable_holidays id 3)",
        "dated closings and exceptions: 4 in the dump, 2 in the Elzevir, 2 left out with a cause, 0 differences without a cause",
        "opening hours: 3 in the dump, 1 in the Elzevir, 2 left out with a cause, 0 differences without a cause",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    for private in ["Silva", "A0001", "B100", "ana@example.org"] {
        assert!(!report.contains(private), "{private} in the report");
    }
    let altered = dir.join("altered-originals");
    copy_dir(Path::new(data), &altered);
    let database = rusqlite::Connection::open(altered.join("elzevir.db")).unwrap();
    for (number, mutation) in [
        (
            "10",
            "UPDATE original_records SET original = CAST(original || ' ' AS BLOB)",
        ),
        ("11", "DELETE FROM original_records"),
    ] {
        let sql = format!("{mutation} WHERE instance_id IN
            (SELECT instance_id FROM import_identities WHERE system='koha.biblionumber' AND external_id=?1)");
        assert_eq!(database.execute(&sql, [number]).unwrap(), 1);
    }
    drop(database);
    let changed = elzevir(&["verify-koha", "--data-dir", altered.to_str().unwrap(), sql]);
    assert!(!changed.status.success());
    for number in ["10", "11"] {
        assert!(text(&changed.stdout).contains(&format!(
            "WITHOUT A CAUSE biblionumber {number}: metadata differs"
        )));
    }
    assert!(text(&changed.stderr).contains("2 differences without a cause"));
    assert!(!text(&changed.stdout).contains("private heading"));
    let empty = elzevir(&["verify-koha", "--data-dir", &path(dir, "empty"), sql]);
    assert!(!empty.status.success());
    assert!(text(&empty.stdout).contains("WITHOUT A CAUSE borrowernumber 1: not in the Elzevir"));
    assert!(text(&empty.stderr).contains("differences without a cause"));
}

#[test]
fn the_switch_reports_serial_frequencies_and_patterns() {
    // frequencies-and-patterns.md, items 21 to 25: the fictional rows recorded on the oracle.
    let dump = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../elzevir-store/tests/data/koha-serials-oracle.sql"
    );
    let dir = tempfile::tempdir().unwrap();
    let data = path(dir.path(), "data");
    let first = elzevir(&["migrate-koha", "--data-dir", &data, dump]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    let report = text(&first.stdout);
    for line in [
        "serial frequencies: 4 as factory rows, 2 of the library; numbering patterns: 3 as \
         factory rows, 5 of the library; 0 found again from an earlier switch",
        "serial frequency left out: 6 \"Two every two weeks\": both counts above 1",
        "serial frequency 7 \"Monthly\" became the factory row monthly",
        "numbering pattern 14 \"Odd numbers\" repaired: counter X every set to 1; check it",
        "numbering pattern 15 \"Weekly word\" repaired: {Week} kept as text; check it",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    let again = elzevir(&["migrate-koha", "--data-dir", &data, dump]);
    assert!(
        text(&again.stdout).lines().any(|line| line
            == "serial frequencies: 4 as factory rows, 2 of the library; numbering patterns: \
                3 as factory rows, 5 of the library; 7 found again from an earlier switch"),
        "{}",
        text(&again.stdout)
    ); // koha-verification.md, items 20 and 21; verify-koha also reads the catalog, so the
    // dump declares an empty one.
    let catalog = "CREATE TABLE `biblio_metadata` (`id` int, `biblionumber` int, `metadata` text);";
    let verified = path(dir.path(), "verified.sql");
    let recording = std::fs::read_to_string(dump).unwrap();
    std::fs::write(&verified, format!("{recording}{catalog}\n")).unwrap();
    let verify = elzevir(&["verify-koha", "--data-dir", &data, &verified]);
    let report = text(&verify.stdout);
    assert!(verify.status.success(), "{report}");
    for line in [
        "serial frequencies: 7 in the dump, 6 in the Elzevir, 1 left out with a cause, 0 \
         differences without a cause",
        "  a frequency left out with both counts above 1: 1 (id 6)",
        "numbering patterns: 8 in the dump, 8 in the Elzevir, 0 left out with a cause, 0 \
         differences without a cause",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
}

#[test]
fn the_switch_reports_serial_subscriptions_by_koha_number() {
    // subscriptions.md, items 25 to 27, with fictional rows; `migrate-koha` brings no
    // records, so subscription 1 waits for its record.
    let patrons = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
    let serials = "
CREATE TABLE `subscription_frequencies` (`id` int, `description` mediumtext,
  `displayorder` int, `unit` enum('day','week','month','year'), `unitsperissue` int,
  `issuesperunit` int);
INSERT INTO `subscription_frequencies` VALUES (7,'1/month',7,'month',1,1);
CREATE TABLE `subscription_numberpatterns` (`id` int, `label` varchar(255),
  `displayorder` int, `description` mediumtext, `numberingmethod` varchar(255),
  `label1` varchar(255), `add1` int, `every1` int, `whenmorethan1` int, `setto1` int);
INSERT INTO `subscription_numberpatterns` VALUES (1,'Number',1,'','No. {X}','Number',1,1,
  99999,1);
CREATE TABLE `subscription` (`subscriptionid` int, `biblionumber` int,
  `branchcode` varchar(10), `periodicity` int, `numberpattern` int, `locale` varchar(80),
  `lastvalue1` int, `countissuesperunit` int, `firstacquidate` date, `startdate` date,
  `numberlength` int, `enddate` date, `irregularity` mediumtext, `cost` int,
  `aqbooksellerid` int, `notes` longtext);
INSERT INTO `subscription` VALUES
  (1,501,'CTR',7,1,'fr-FR',1,1,'2026-01-15','2026-01-15',12,'2027-01-15','3;x',120,4,
   'Na hemeroteca.'),
  (2,501,'CTR',NULL,1,'en',1,1,'2026-01-15','2026-01-15',12,'2027-01-15','',0,NULL,NULL);
";
    let dir = tempfile::tempdir().unwrap();
    let dump = dir.path().join("serials.sql");
    std::fs::write(&dump, format!("{patrons}\n{serials}")).unwrap();
    let data = path(dir.path(), "data");
    let switched = elzevir(&["migrate-koha", "--data-dir", &data, dump.to_str().unwrap()]);
    assert!(switched.status.success(), "{}", text(&switched.stderr));
    let report = text(&switched.stdout);
    for line in [
        "serial subscriptions: 0 written, 0 found again from an earlier switch, 2 left out",
        "serial subscription 2 left out: it has no frequency the switch brings",
        "serial subscription 1 left out: its record did not arrive",
        "serial subscription 1: not kept, bring by hand if needed: cost",
        "serial subscription 1: irregular issues that are not positions, dropped: x",
        "serial subscription 1: locale \"fr-FR\" became the library's language",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    assert!(
        !report.contains("hemeroteca"),
        "notes stay out of the report"
    );
}

#[test]
fn the_switch_brings_label_templates_printer_profiles_and_layouts_once() {
    // docs/specs/catalog/labels.md, items 27 to 30 and 50 to 52, and
    // docs/specs/circulation/patron-cards.md, item 29, with fictional rows.
    let patrons = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
    let print = "
CREATE TABLE `creator_templates` (`template_id` int(4), `profile_id` int(4),
  `template_code` char(100), `template_desc` char(100), `page_width` float,
  `page_height` float, `label_width` float, `label_height` float, `top_text_margin` float,
  `left_text_margin` float, `top_margin` float, `left_margin` float, `cols` int(2),
  `rows` int(2), `col_gap` float, `row_gap` float, `units` char(20), `creator` char(15));
INSERT INTO `creator_templates` VALUES
  (1,2,'Lombada fictícia','5 colunas',21.1,29.8,3.8,2.1,0.15,0.35,2.5,0.96,5,13,0.3,0.01,'CM','Labels'),
  (3,0,'Unidade estranha','',1,1,1,1,0,0,0,0,1,1,0,0,'FURLONG','Labels');
CREATE TABLE `printers_profile` (`profile_id` int(4), `printer_name` varchar(40),
  `template_id` int(4), `paper_bin` varchar(20), `offset_horz` float, `offset_vert` float,
  `creep_horz` float, `creep_vert` float, `units` char(20), `creator` char(15));
INSERT INTO `printers_profile` VALUES (2,'Laser fictícia',1,'Bypass',0.5,0,0,0,'MM','Labels');
CREATE TABLE `creator_layouts` (`layout_id` int(4), `barcode_type` char(100),
  `start_label` int(2), `printing_type` char(32), `layout_name` char(25), `guidebox` int(1),
  `oblique_title` int(1), `font` char(10), `font_size` int(4), `scale_width` decimal(28,6),
  `scale_height` decimal(28,6), `units` char(20), `callnum_split` int(1),
  `text_justify` char(1), `format_string` varchar(210), `layout_xml` mediumtext,
  `creator` char(15));
INSERT INTO `creator_layouts` VALUES
  (5,'CODE39',1,'BIBBAR','Lombada fictícia',0,1,'TR',7,0.800000,0.010000,'POINT',1,'L',
   'title, itemcallnumber, booksellerid','','Labels'),
  (9,'CODE39',1,'BAR','Cartão',0,1,'TR',10,0.800000,0.010000,'POINT',0,'L','barcode',
   '<opt units=\"POINT\"><text>&lt;cardnumber&gt; &lt;email&gt;</text><text font=\"TR\" font_size=\"10\" llx=\"10\" lly=\"20\" /></opt>',
   'Patroncards');
";
    let dir = tempfile::tempdir().unwrap();
    let dump = dir.path().join("print.sql");
    std::fs::write(&dump, format!("{patrons}\n{print}")).unwrap();
    let data = path(dir.path(), "data");
    let run = || {
        let switched = elzevir(&["migrate-koha", "--data-dir", &data, dump.to_str().unwrap()]);
        assert!(switched.status.success(), "{}", text(&switched.stderr));
        text(&switched.stdout)
    };
    let has = |report: &str, lines: &[&str]| {
        for line in lines {
            assert!(
                report.lines().any(|found| found == *line),
                "{line} not in\n{report}"
            );
        }
    };
    has(
        &run(),
        &[
            "printer profiles: 1 brought, 0 updated, 0 already here",
            "label and card templates: 1 brought, 0 updated, 0 already here",
            "template 3 \"Unidade estranha\" left out: unit FURLONG is not one Koha knows",
            "template 1: the last column ends 0.6 mm past the page's right edge (kept, with a warning)",
            "template 1: the last row ends 1.2 mm past the page's bottom edge (kept, with a warning)",
            "label layouts: 1 brought, 0 updated, 0 already here",
            "layout 5 \"Lombada fictícia\": token booksellerid prints nothing in Elzevir, left out",
            "card layouts: 1 brought, 0 updated, 0 already here",
            "card layout 9: <email> prints nothing in Elzevir, left out",
        ],
    );
    has(
        &run(),
        &[
            "printer profiles: 0 brought, 0 updated, 1 already here",
            "label and card templates: 0 brought, 0 updated, 1 already here",
            "label layouts: 0 brought, 0 updated, 1 already here",
            "card layouts: 0 brought, 0 updated, 1 already here",
        ],
    );
}

#[test]
fn the_switch_brings_the_currencies_koha_stored() {
    // docs/specs/acquisitions/budgets.md, item 7: the fictional currencies Koha's own code
    // stored on the oracle. REAL, the active one, has no ISO code, as on the copy.
    let recording = include_str!("../../elzevir-store/tests/data/koha-currencies-oracle.sql");
    let dir = tempfile::tempdir().unwrap();
    // verify-koha also reads the catalog, so the dump declares an empty one.
    let dump = path(dir.path(), "library.sql");
    let catalog = "CREATE TABLE `biblio_metadata` (`id` int, `biblionumber` int, `metadata` text);";
    std::fs::write(&dump, format!("{recording}{catalog}\n")).unwrap();
    let run = |command: &str, data: &str, names: &[&str]| {
        let mut args = vec![command, "--data-dir", data];
        for name in names {
            args.extend(["--currency", name]);
        }
        args.push(&dump);
        let output = elzevir(&args);
        (output.status.success(), text(&output.stdout))
    };
    let has = |report: &str, lines: &[&str]| {
        for line in lines {
            assert!(
                report.lines().any(|found| found == *line),
                "{line} not in\n{report}"
            );
        }
    };
    let (done, report) = run("migrate-koha", &path(dir.path(), "unnamed"), &[]);
    assert!(done);
    has(
        &report,
        &[
            "currencies: 0 brought, 0 already here",
            "currencies without a code: PESO, REAL",
        ],
    );
    let data = path(dir.path(), "data");
    let (done, report) = run("migrate-koha", &data, &["REAL=BRL"]);
    assert!(done);
    has(
        &report,
        &[
            "currencies: 5 brought, 0 already here",
            "currencies whose code --currency gave: 1",
            "currencies without a symbol, given their code as symbol: 1",
            "currencies without a code: PESO",
        ],
    );
    let (done, report) = run("verify-koha", &data, &["REAL=BRL"]);
    assert!(done, "{report}");
    has(
        &report,
        &[
            "currencies: 8 in the dump, 5 in the Elzevir, 3 left out with a cause, 0 differences without a cause",
            "  a currency left out without a rate: 1 (currency LIBRA)",
            "  a currency left out giving a code another Koha currency already gave: 1 (currency USD)",
        ],
    );
    // Checked without the names the switch was given, what it brought has no cause.
    let (done, report) = run("verify-koha", &data, &[]);
    assert!(!done);
    assert!(
        report.contains("WITHOUT A CAUSE currency REAL: "),
        "{report}"
    );
    // Changing a stored rate is a difference without a cause.
    let database = rusqlite::Connection::open(Path::new(&data).join("elzevir.db")).unwrap();
    let changed = "UPDATE currencies SET rate = rate + 1 WHERE code = 'EUR'";
    assert_eq!(database.execute(changed, []).unwrap(), 1);
    drop(database);
    let (done, report) = run("verify-koha", &data, &["REAL=BRL"]);
    assert!(!done);
    assert!(
        report.contains("WITHOUT A CAUSE currency EURO: rate differs"),
        "{report}"
    );
}

#[test]
fn the_switch_brings_the_budgets_and_funds_koha_stored() {
    // docs/specs/acquisitions/budgets.md, item 22: the fictional budgets and funds Koha's
    // own code stored on the oracle, with what Koha accepts and the Elzevir leaves out.
    let recording = include_str!("../../elzevir-store/tests/data/koha-budgets-oracle.sql");
    let dir = tempfile::tempdir().unwrap();
    // verify-koha also reads the catalog, so the dump declares an empty one.
    let dump = path(dir.path(), "library.sql");
    let catalog = "CREATE TABLE `biblio_metadata` (`id` int, `biblionumber` int, `metadata` text);";
    std::fs::write(&dump, format!("{recording}{catalog}\n")).unwrap();
    let data = path(dir.path(), "data");
    let run = |command: &str| {
        let output = elzevir(&[command, "--data-dir", &data, &dump]);
        (output.status.success(), text(&output.stdout))
    };
    let has = |report: &str, lines: &[&str]| {
        for line in lines {
            assert!(
                report.lines().any(|found| found == *line),
                "{line} not in\n{report}"
            );
        }
    };
    let (done, report) = run("migrate-koha");
    assert!(done, "{report}");
    has(
        &report,
        &[
            "budgets: 2 brought with 5 funds, 0 already here",
            "fund owners and users without a staff account, left off: 1",
            "budgets without a description, described by their days: 1",
            "funds without a code, coded by their Koha number: 1",
            "funds without a name, named by their code: 1",
            "fund thresholds negative, unreadable or above 1,000%, brought as none: 2",
            "fund percentages rounded to the hundredth: 1",
            "budget 3 left out ending before it starts",
            "fund 3 left out repeating the code of another fund of its budget",
            "fund 4 left out under fund 3, which did not come",
            "fund 6 left out with a negative or too large amount",
            "fund 9 left out whose parent is in another budget",
            "fund 10 left out whose budget did not come",
            "funds whose funds were given more than they have, brought as they were: 1",
            "budgets whose funds were given more than the total, brought as they were: 1",
        ],
    );
    let (done, report) = run("verify-koha");
    assert!(done, "{report}");
    has(
        &report,
        &[
            "budgets: 3 in the dump, 2 in the Elzevir, 1 left out with a cause, 0 differences without a cause",
            "funds: 10 in the dump, 5 in the Elzevir, 5 left out with a cause, 0 differences without a cause",
        ],
    );
    // Switching again adds nothing, and the comparison still holds.
    let (done, report) = run("migrate-koha");
    assert!(done, "{report}");
    has(
        &report,
        &["budgets: 0 brought with 0 funds, 2 already here"],
    );
    // A fund moved to the top is a difference without a cause.
    let database = rusqlite::Connection::open(Path::new(&data).join("elzevir.db")).unwrap();
    let moved = "UPDATE funds SET parent_id = NULL WHERE code = 'liv-inf'";
    assert_eq!(database.execute(moved, []).unwrap(), 1);
    drop(database);
    let (done, report) = run("verify-koha");
    assert!(!done);
    assert!(
        report.contains("WITHOUT A CAUSE budget_id 2: budget_parent_id differs"),
        "{report}"
    );
}

/// A switched suggestion's cost: Koha number, fund code, price, currency and total.
type SuggestionCost = (String, Option<String>, i64, Option<String>, i64);

/// The cost of each switched suggestion, in Koha's order.
fn suggestion_costs(data: &str) -> Vec<SuggestionCost> {
    let database = rusqlite::Connection::open(Path::new(data).join("elzevir.db")).unwrap();
    let mut statement = database
        .prepare(
            "SELECT k.koha_key, f.code, c.price, c.currency, c.total FROM suggestion_costs c
             JOIN koha_keys k ON k.kind = 11 AND k.local_id = c.suggestion_id
             LEFT JOIN funds f ON f.id = c.fund_id ORDER BY CAST(k.koha_key AS INTEGER)",
        )
        .unwrap();
    statement
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn the_switch_brings_each_suggestion_s_fund_price_and_currency() {
    // docs/specs/acquisitions/budgets.md, item 22: fictional suggestions Koha's own code
    // stored on the oracle with a fund, a price and a currency, REAL being the copy's
    // active currency without an ISO code and FICEUR an archived one.
    let recording = include_str!("../../elzevir-store/tests/data/koha-suggestion-costs-oracle.sql");
    let dir = tempfile::tempdir().unwrap();
    // A switch needs the patrons table and verify-koha reads the catalog, so the dump
    // declares both, empty.
    let dump = path(dir.path(), "library.sql");
    let patrons = "CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), \
                   `surname` longtext, `branchcode` varchar(10), `categorycode` varchar(10));";
    let catalog = "CREATE TABLE `biblio_metadata` (`id` int, `biblionumber` int, `metadata` text);";
    std::fs::write(&dump, format!("{recording}{patrons}\n{catalog}\n")).unwrap();
    let data = path(dir.path(), "data");
    let run = |command: &str| {
        let output = elzevir(&[
            command,
            "--data-dir",
            &data,
            "--currency",
            "REAL=BRL",
            &dump,
        ]);
        (output.status.success(), text(&output.stdout))
    };
    let has = |report: &str, lines: &[&str]| {
        for line in lines {
            assert!(
                report.lines().any(|found| found == *line),
                "{line} not in\n{report}"
            );
        }
    };
    let (done, report) = run("migrate-koha");
    assert!(done, "{report}");
    has(
        &report,
        &[
            "purchase suggestions: 6 brought, 0 found again from an earlier switch; 0 reasons added",
            "purchase suggestions whose fund did not come, brought without one: 1",
            "purchase suggestions whose currency has no code, priced in the active one: 1",
        ],
    );
    let costs = suggestion_costs(&data);
    let cost = |number: &str, fund: Option<&str>, price: i64, currency: &str, total: i64| {
        (
            number.to_owned(),
            fund.map(str::to_owned),
            price,
            Some(currency.to_owned()),
            total,
        )
    };
    // 2 has neither fund nor price; 4's archived euro stays, at the rate of the switch;
    // 5's fund has a negative amount and did not come; 6's currency has no code.
    assert_eq!(
        costs,
        [
            cost("1", Some("LIV"), 12_500_000, "USD", 37_500_000),
            cost("3", Some("PER"), 0, "BRL", 0),
            cost("4", None, 10_000_000, "EUR", 62_500_000),
            cost("5", None, 5_000_000, "BRL", 5_000_000),
            cost("6", None, 7_250_000, "BRL", 14_500_000),
        ]
    );
    let (done, report) = run("verify-koha");
    assert!(done, "{report}");
    has(
        &report,
        &[
            "purchase suggestions: 6 in the dump, 6 in the Elzevir, 0 left out with a cause, 0 differences without a cause",
        ],
    );
    // Switching again leaves each cost as it is.
    let (done, report) = run("migrate-koha");
    assert!(done, "{report}");
    has(
        &report,
        &["purchase suggestions: 0 brought, 6 found again from an earlier switch; 0 reasons added"],
    );
    // A price changed afterwards is a difference without a cause.
    let database = rusqlite::Connection::open(Path::new(&data).join("elzevir.db")).unwrap();
    let changed = "UPDATE suggestion_costs SET price = price + 1 WHERE total = 37500000";
    assert_eq!(database.execute(changed, []).unwrap(), 1);
    drop(database);
    let (done, report) = run("verify-koha");
    assert!(!done);
    assert!(
        report.contains("WITHOUT A CAUSE suggestionid 1: price differs"),
        "{report}"
    );
}

const PDF: &str = "0123456789abcdef0123456789abcdef";
const PNG: &str = "11111111111111111111111111111111";
const PRIVATE: &str = "22222222222222222222222222222222";
const MISSING: &str = "33333333333333333333333333333333";
const TEMPORARY: &str = "44444444444444444444444444444444";

#[test]
fn the_switch_brings_the_public_files_that_records_link_to() {
    // docs/specs/repository/deposit.md, item 28: fictional uploads, as Koha keeps them
    // under its `upload_path` and its temporary directory.
    use elzevir_app::catalog::StatementReader;
    use elzevir_app::export::RecordSource;
    use elzevir_domain::catalog::InstanceId;
    use elzevir_domain::statement::{EntityKind, EntityRef};
    let dump = uploads_dump();
    let dir = tempfile::tempdir().unwrap();
    let sql = path(dir.path(), "library.sql");
    std::fs::write(&sql, &dump).unwrap();
    let uploads = dir.path().join("uploads/theses");
    std::fs::create_dir_all(&uploads).unwrap();
    std::fs::write(uploads.join(format!("{PDF}_thesis.pdf")), b"%PDF-1.4").unwrap();
    std::fs::write(
        uploads.join(format!("{PNG}_plate.png")),
        b"\x89PNG\r\n\x1a\n",
    )
    .unwrap();
    let temporary = dir.path().join("tmp/koha_library_upload");
    std::fs::create_dir_all(&temporary).unwrap();
    std::fs::write(
        temporary.join(format!("{TEMPORARY}_notes.pdf")),
        b"%PDF-1.7",
    )
    .unwrap();
    let data = path(dir.path(), "data");
    let switch = elzevir(&[
        "switch-from-koha",
        "--rehearsal",
        "--data-dir",
        &data,
        "--koha-uploads",
        &path(dir.path(), "uploads"),
        "--koha-temporary-uploads",
        &path(dir.path(), "tmp"),
        &sql,
    ]);
    assert!(switch.status.success(), "{}", text(&switch.stderr));
    let report = text(&switch.stdout);
    for line in [
        "digital files: 1 deposits published with 3 files (24 bytes)",
        "digital files left out, their link kept on the record: 1: not public in Koha",
        "digital files left out, their link kept on the record: 1: no file at its path",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    assert!(report.contains("== digital files ("), "{report}");
    assert!(!report.contains("thesis"), "a file name in the report");
    let store = elzevir_store::ElzevirStore::open(
        &dir.path().join("data/elzevir.db"),
        &elzevir_store::StoreConfig::default(),
        elzevir_store::ElzevirHandler,
    )
    .unwrap();
    let addresses = |instance: i64| -> String {
        format!(
            "{:?}",
            store
                .statements(EntityRef {
                    entity: EntityKind::Instance,
                    id: instance,
                })
                .unwrap()
        )
    };
    let (with, without): (Vec<i64>, Vec<i64>) =
        (1..=2).partition(|&instance| store.deposit(InstanceId(instance)).unwrap().is_some());
    let [with] = with[..] else {
        panic!("one deposit: {with:?}");
    };
    let deposit = store.deposit(InstanceId(with)).unwrap().unwrap();
    let primary = deposit.primary.unwrap();
    assert_eq!(
        (
            primary.label.as_str(),
            primary.media_type.as_str(),
            primary.bytes
        ),
        ("thesis.pdf", "application/pdf", 8)
    );
    let supplements: Vec<_> = deposit
        .supplements
        .iter()
        .map(|file| (file.label.as_str(), file.media_type.as_str()))
        .collect();
    assert_eq!(
        supplements,
        [("plate.png", "image/png"), ("notes.pdf", "application/pdf")],
        "in record order"
    );
    // The migrated links left the record; the private one stayed, and so did the
    // missing file's on the other record.
    let kept = addresses(with);
    assert!(
        !kept.contains(PDF) && !kept.contains(PNG) && !kept.contains(TEMPORARY),
        "{kept}"
    );
    assert!(kept.contains(PRIVATE), "{kept}");
    assert!(addresses(without[0]).contains(MISSING));
    drop(store);
}

/// `switch_dump` with records 10 and 11 linking to Koha uploads, and `uploaded_files`.
fn uploads_dump() -> String {
    let link = |hash: &str, second: char| {
        format!(
            "<datafield tag=\"856\" ind1=\"4\" ind2=\"{second}\"><subfield code=\"u\">\
             https://old.example/cgi-bin/koha/opac-retrieve-file.pl?id={hash}</subfield></datafield>"
        )
    };
    let last = |biblionumber: u32| {
        format!("<datafield tag=\"999\" ind1=\" \" ind2=\" \"><subfield code=\"c\">{biblionumber}<")
    };
    let (dump, _) = switch_dump();
    assert!(dump.contains(&last(10)) && dump.contains(&last(11)));
    dump.replace(
        &last(10),
        &format!(
            "{}{}{}{}{}",
            link(PDF, ' '),
            link(PNG, '2'),
            link(PRIVATE, '0'),
            link(TEMPORARY, '2'),
            last(10)
        ),
    )
    .replace(&last(11), &format!("{}{}", link(MISSING, ' '), last(11)))
    .replace(
        "-- Dump completed",
        &format!(
            "CREATE TABLE `uploaded_files` (`id` int(11) NOT NULL, `hashvalue` char(40) NOT NULL, \
                 `filename` mediumtext NOT NULL, `dir` mediumtext NOT NULL, `filesize` int(11), \
                 `dtcreated` timestamp NOT NULL, `uploadcategorycode` text, `owner` int(11), \
                 `public` tinyint(4), `permanent` tinyint(4));\n\
                 INSERT INTO `uploaded_files` VALUES \
                 (1,'{PDF}','thesis.pdf','theses',8,'2026-11-20 10:00:00','theses',NULL,1,1),\
                 (2,'{PNG}','plate.png','theses',8,'2026-11-20 10:00:00','theses',NULL,1,1),\
                 (3,'{PRIVATE}','draft.pdf','theses',8,'2026-11-20 10:00:00','theses',NULL,0,1),\
                 (4,'{MISSING}','gone.pdf','theses',8,'2026-11-20 10:00:00','theses',NULL,1,1),\
                 (5,'{TEMPORARY}','notes.pdf','koha_library_upload',8,'2026-11-20 10:00:00',\
                 'koha_library_upload',NULL,1,0);\n\
                 -- Dump completed"
        ),
    )
}

/// `switch_dump` with these rows more in `systempreferences`, switched into `folder`; the
/// report and the new library.
fn switched_into(folder: &Path, preferences: &str) -> (String, rusqlite::Connection) {
    let (dump, _) = switch_dump();
    let first = "('PatronAnonymizeDelay','1095')";
    assert!(dump.contains(first));
    let dump = dump.replace(first, &format!("{first},{preferences}"));
    let sql = path(folder, "library.sql");
    std::fs::write(&sql, dump).unwrap();
    let data = path(folder, "data");
    let switch = elzevir(&["switch-from-koha", "--rehearsal", "--data-dir", &data, &sql]);
    assert!(switch.status.success(), "{}", text(&switch.stderr));
    let database = rusqlite::Connection::open(Path::new(&data).join("elzevir.db")).unwrap();
    (text(&switch.stdout), database)
}

/// The same, with the report and the barcodes the public does not see, then the records.
fn switched_with(preferences: &str) -> (String, Vec<String>, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let (report, database) = switched_into(dir.path(), preferences);
    let column = |sql: &str| -> Vec<String> {
        let mut statement = database.prepare(sql).unwrap();
        let rows = statement.query_map([], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    // The index, written after the rules, has the public's document of what is left.
    let index = elzevir_search::TantivyIndex::open(
        &dir.path().join("data/index"),
        elzevir_app::parallelism::Parallelism::Serial,
    )
    .unwrap();
    let mut titles: Vec<String> = ["cortiço", "sargento"]
        .into_iter()
        .filter(|word| {
            elzevir_app::search::SearchIndex::search(
                &index,
                &elzevir_app::search::SearchQuery::words(word),
                elzevir_app::search::SearchScope::Public,
                0,
                10,
            )
            .unwrap()
            .hits
            .is_empty()
        })
        .map(str::to_owned)
        .collect();
    titles.sort();
    (
        report,
        column("SELECT barcode FROM items JOIN opac_hidden_items h ON h.id = items.id ORDER BY 1"),
        titles,
    )
}

#[test]
fn the_switch_keeps_what_koha_asked_of_the_staff_besides_the_password() {
    // docs/specs/operations/second-factor.md, item 22.
    for answer in ["disabled", "enabled", "enforced"] {
        let dir = tempfile::tempdir().unwrap();
        let preference = format!("('TwoFactorAuthentication','{answer}')");
        let (_, database) = switched_into(dir.path(), &preference);
        let saved: Option<String> = database
            .query_row("SELECT second_factor FROM staff_settings", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(saved.as_deref(), Some(answer));
    }
}

#[test]
fn the_switch_hides_from_the_public_what_koha_hid() {
    // docs/specs/catalog/opac-visibility.md, items 22 to 25.
    let (report, hidden, gone) = switched_with(
        "('OpacHiddenItems','itype: [DVD, ZZZ]\\nccode:\\n  - LIT # reserve\\n\
         homebranch: [\"NRT\"]\\nbarcode: [B101]'),('hidelostitems','1'),\
         ('OpacHiddenItemsExceptions','ADU,ZZZ')",
    );
    for line in [
        "  OpacHiddenItems: no rule of Elzevir hides by barcode; the rest came",
        "  hidelostitems: read by the switch: what the public does not see",
        "what the public does not see: 4 rules from Koha, hiding 3 items and 1 records left \
         without a visible one",
        "  itype: 1 of its values name nothing the switch brought",
        "  OpacHiddenItemsExceptions: read by the switch: what the public does not see",
        "  1 patron categories see them all the same in the OPAC, signed in, as in Koha",
        "  OpacHiddenItemsExceptions: 1 of its codes name no patron category the switch brought",
    ] {
        assert!(
            report.lines().any(|found| found == line),
            "{line} not in\n{report}"
        );
    }
    assert!(!report.contains("ZZZ"), "a value in the report");
    assert_eq!(hidden, ["B100", "B110", "B120"]);
    assert_eq!(gone, ["cortiço"]);

    // Koha kept the records in the OPAC; a text its reader refuses hid nothing.
    let (report, hidden, gone) = switched_with(
        "('OpacHiddenItems','homebranch: [NRT, CTR]'),('OpacHiddenItemsHidesRecord','0')",
    );
    assert!(report.contains("  records whose items are all hidden stay in the OPAC, as in Koha\n"));
    assert_eq!(hidden.len(), 4);
    assert!(gone.is_empty());
    let (report, hidden, _) = switched_with("('OpacHiddenItems','withdrawn: 1')");
    assert!(report.contains("what the public does not see: Koha hid no item by rule\n"));
    assert!(report.contains(
        "  OpacHiddenItems: not columns with lists of values, which is all that Koha can use\n"
    ));
    assert!(hidden.is_empty());
}
