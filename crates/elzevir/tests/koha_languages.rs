// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's languages, forms, translated texts and patrons' choices through the whole switch
//! (docs/specs/opac/language.md, items 22 to 28), with fictional patrons.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::{Command, Output};

const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('OPACLanguages','pt-BR,en,fr-FR'),
  ('opaclanguagesdisplay','1'),('OpacLangSelectorMode','footer'),('TranslateNotices','1'),
  ('dateformat','dmydot'),('TimeFormat','12hr'),('CurrencyFormat','US');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('CTR','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10), `lang` varchar(25));
INSERT INTO `borrowers` VALUES (1,'X1','Fictícia','CTR','ADU','default'),
  (2,'X2','Fictício','CTR','ADU','en'),(3,'X3','Fictional','CTR','ADU','pt-BR');
CREATE TABLE `additional_contents` (`id` int, `category` varchar(20), `location` varchar(255),
  `branchcode` varchar(10), `published_on` date, `expirationdate` date, `number` int,
  `borrowernumber` int);
INSERT INTO `additional_contents` VALUES (11,'pages','opac_only',NULL,'2026-01-01',NULL,1,NULL);
CREATE TABLE `additional_contents_localizations` (`id` int, `additional_content_id` int,
  `title` varchar(250), `content` mediumtext, `lang` varchar(50));
INSERT INTO `additional_contents_localizations` VALUES
  (1,11,'Horário','<p>Das 8 às 18.</p>','default'),(2,11,'Opening hours','<p>8 to 18.</p>','en'),
  (3,11,'Horaires','<p>De 8 à 18.</p>','fr-FR');
CREATE TABLE `letter` (`id` int, `module` varchar(20), `code` varchar(20),
  `branchcode` varchar(10), `is_html` tinyint(1), `title` mediumtext, `content` mediumtext,
  `message_transport_type` varchar(20), `lang` varchar(25));
INSERT INTO `letter` VALUES
  (1,'suggestions','REJECTED','',0,'Recusada','<<suggestions.title>>','email','default'),
  (2,'suggestions','REJECTED','',0,'Refused','<<suggestions.title>>','email','en'),
  (3,'suggestions','REJECTED','',0,'Recusada mesmo','<<suggestions.title>>','email','pt-BR');
CREATE TABLE `biblio_metadata` (`id` int(11) NOT NULL, `biblionumber` int(11) NOT NULL,
  `format` varchar(16) NOT NULL, `schema` varchar(16) NOT NULL, `metadata` longtext NOT NULL);
";

fn elzevir(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(args)
        .env_remove("ELZEVIR_SERIAL")
        .output()
        .unwrap()
}

/// Every `line` is one of the report's.
fn says(output: &Output, lines: &[&str]) {
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    let report = String::from_utf8_lossy(&output.stdout);
    for line in lines {
        assert!(
            report.lines().any(|found| found == *line),
            "{line} not in\n{report}"
        );
    }
    for private in ["Fictícia", "Opening hours", "Recusada"] {
        assert!(!report.contains(private), "{private} in the report");
    }
}

fn rows(data: &Path, sql: &str) -> Vec<String> {
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = database.prepare(sql).unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn the_switch_brings_the_languages_the_forms_and_what_was_written_in_each_language() {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    std::fs::write(&sql, DUMP).unwrap();
    let (sql, folder) = (sql.to_str().unwrap(), data.to_str().unwrap());
    let switch = elzevir(&[
        "switch-from-koha",
        "--rehearsal",
        "--lang",
        "pt-BR",
        "--data-dir",
        folder,
        sql,
    ]);
    says(
        &switch,
        &[
            "appearance: the OPAC offers pt-BR, en from OPACLanguages, with the choice at the foot",
            "appearance: languages of OPACLanguages without an interface here: fr-FR",
            "appearance: dates written as \"dmy_dots\" from dateformat",
            "appearance: times written as \"12\" from TimeFormat",
            "patrons: 1 keep their own language for the messages",
            "notice texts: 1 brought from Koha's letters, 0 with the library's text already",
            "notice texts in other languages: 1 brought from Koha's letters, 0 with the library's text already",
            "letter 3 (suggestions REJECTED) left out: it is for one language",
        ],
    );
    let report = String::from_utf8_lossy(&switch.stdout);
    assert!(
        report.contains("; 1 texts in other languages brought, 1 left out;"),
        "{report}"
    );
    assert_eq!(
        rows(
            &data,
            "SELECT opac_languages || ' ' || language_selector || ' ' || date_form || ' ' ||
                    time_form || ' ' || amount_form FROM appearance",
        ),
        ["pt-BR,en footer dmy_dots 12 language"]
    );
    assert_eq!(
        rows(
            &data,
            "SELECT cardnumber || ' ' || coalesce(notice_language, '-') FROM patrons ORDER BY 1",
        ),
        ["X1 -", "X2 en", "X3 -"]
    );
    assert_eq!(
        rows(
            &data,
            "SELECT c.title || ' ' || t.language || ' ' || t.title
               FROM contents c JOIN content_translations t ON t.content_id = c.id",
        ),
        ["Horário en Opening hours"]
    );
    assert_eq!(
        rows(
            &data,
            "SELECT kind || ' ' || language || ' ' || subject FROM notice_text_translations",
        ),
        ["SUGGESTION_REJECTED en Refused"]
    );
    says(
        &elzevir(&["verify-koha", "--data-dir", folder, sql]),
        &[
            "patrons: 3 in the dump, 3 in the Elzevir, 0 left out with a cause, 0 differences without a cause",
            "notice texts from letters: 3 in the dump, 2 in the Elzevir, 1 left out with a cause, 0 differences without a cause",
        ],
    );
}

#[test]
fn the_switch_brings_koha_s_page_for_who_signed_in() {
    let dir = tempfile::tempdir().unwrap();
    let (sql, data) = (dir.path().join("koha.sql"), dir.path().join("data"));
    let page = "('RestrictedPageTitle',''),('RestrictedPageContent',
      '<h2>Bases</h2><p>Usuário: <b>ficticio</b></p>'),";
    let dump = DUMP.replacen("('OPACLanguages'", &format!("{page}('OPACLanguages'"), 1);
    std::fs::write(&sql, dump).unwrap();
    let (sql, folder) = (sql.to_str().unwrap(), data.to_str().unwrap());
    let args = [
        "switch-from-koha",
        "--rehearsal",
        "--lang",
        "pt-BR",
        "--data-dir",
    ];
    let switch = elzevir(&[&args[..], &[folder, sql]].concat());
    says(&switch, &[]);
    assert_eq!(
        rows(
            &data,
            "SELECT title || '|' || slug || '|' || state || '|' || on_home || '|' || restricted
                 || '|' || body FROM contents WHERE restricted = 1"
        ),
        ["Página restrita|pagina-restrita|published|0|1|## Bases\n\nUsuário: **ficticio**"]
    );
}
