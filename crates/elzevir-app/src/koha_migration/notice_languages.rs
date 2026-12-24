// SPDX-License-Identifier: GPL-3.0-or-later
//! The language of the notices of each patron, `borrowers.lang`, for the switch
//! (docs/specs/opac/language.md, items 26 and 27).

use std::collections::BTreeMap;

use elzevir_domain::language::Language;

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};
use crate::koha_languages::language_of;

/// Reads whether Koha translated its notices and, when it did, what each patron chose.
/// With `TranslateNotices` off, its default, `borrowers.lang` has no effect in Koha, so
/// nothing comes.
///
/// Koha: `Koha::Notice::Templates::find_effective_template`.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    plan.notices_by_language = super::transfer_limits::preference(tables, "TranslateNotices")
        .is_some_and(|value| !matches!(value.trim(), "" | "0"));
    if !plan.notices_by_language {
        return;
    }
    let chosen: BTreeMap<u64, Language> = tables
        .get(&Table::Borrowers)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|row| {
            Some((
                number(text(row, "borrowernumber").as_deref())?,
                language_of(&text(row, "lang")?)?,
            ))
        })
        .collect();
    for patron in &mut plan.patrons {
        patron.notice_language = chosen.get(&patron.borrowernumber).copied();
    }
}

impl KohaPlan {
    /// Leaves no choice to whoever chose `library`, the language of the library: they
    /// follow it, also when it changes (docs/specs/circulation/notice-language.md, item 1).
    /// Returns how many patrons keep a choice.
    pub fn follow_the_library(&mut self, library: Language) -> usize {
        let mut kept = 0;
        for patron in &mut self.patrons {
            patron.notice_language = patron.notice_language.filter(|chosen| *chosen != library);
            kept += usize::from(patron.notice_language.is_some());
        }
        kept
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;
    use crate::koha_migration::plan;

    fn read(translate: &str) -> KohaPlan {
        let dump = format!(
            "CREATE TABLE `systempreferences` (`variable` varchar(50), `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('TranslateNotices','{translate}');
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('CTR','Central');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10), `lang` varchar(25));
INSERT INTO `borrowers` VALUES (1,'X1','Um','CTR','ADU','default'),
  (2,'X2','Dois','CTR','ADU','en'),(3,'X3','Três','CTR','ADU','pt-BR'),
  (4,'X4','Quatro','CTR','ADU','fr-FR'),(5,'X5','Cinco','CTR','ADU',NULL);
"
        );
        plan(
            dump.as_bytes(),
            date(2026, 12, 24),
            &TimeZone::get("America/Sao_Paulo").unwrap(),
        )
        .unwrap()
    }

    fn choices(plan: &KohaPlan) -> Vec<Option<Language>> {
        plan.patrons.iter().map(|p| p.notice_language).collect()
    }

    #[test]
    fn a_patron_s_choice_comes_unless_it_is_the_library_s() {
        let (en, pt) = (Some(Language::English), Some(Language::Portuguese));
        let mut plan = read("1");
        assert_eq!(choices(&plan), [None, en, pt, None, None]);
        assert_eq!(plan.follow_the_library(Language::Portuguese), 1);
        assert_eq!(choices(&plan), [None, en, None, None, None]);
    }

    #[test]
    fn no_choice_comes_from_a_koha_that_did_not_translate_its_notices() {
        for off in ["0", ""] {
            let plan = read(off);
            assert!(!plan.notices_by_language);
            assert_eq!(choices(&plan), [None; 5]);
        }
    }
}
