// SPDX-License-Identifier: GPL-3.0-or-later
//! The letters of `switch-from-koha`: the decisions on a suggestion, the basket's order and
//! the claim of late lines become the library's notice texts when they translate exactly
//! (docs/specs/migration/koha-cutover.md, item 9d).

use std::fmt::Write as _;

use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleBook as _};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{BranchLetter, KohaPlan, LetterLeftOut};
use elzevir_domain::language::Language;
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind};
use elzevir_store::ElzevirStore;

/// What the step did, with Koha's key, module and code of each letter it left out.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct LettersDone {
    /// The notices whose text came from Koha.
    pub(crate) set: Vec<NoticeTextKind>,
    /// The notices that had the library's text already, which stays.
    pub(crate) kept: Vec<NoticeTextKind>,
    /// The notices whose text in another language came, and those that had one already
    /// (docs/specs/opac/language.md, item 27).
    pub(crate) translated: (usize, usize),
    /// The texts of one branch that came, and those of a notice that had one already
    /// (docs/specs/circulation/notices.md, item 58).
    pub(crate) of_branches: (usize, usize),
    /// The letters left out, by why.
    pub(crate) left: Vec<(u64, String, String, LetterLeftOut)>,
}

/// The texts, after the rest of acquisitions: those of every language in one command, then
/// one for each text of a language besides `library`, whose text is the one of every
/// language.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
    library: Language,
) -> Result<LettersDone, String> {
    let mut planned = plan.letters_plan();
    let own;
    (own, planned.translations) = planned
        .translations
        .into_iter()
        .partition(|(_, _, language, _)| *language == library);
    let translated = translations(store, planned.translations)?;
    let (of_branches, unknown) = of_branches(store, planned.of_branches, library)?;
    let mut left = planned.left;
    let own = own
        .into_iter()
        .map(|(id, ..)| (id, LetterLeftOut::Language));
    left.extend(own.chain(unknown).filter_map(|(id, why)| {
        let letter = plan.letters.iter().find(|letter| letter.id == id)?;
        Some((id, letter.module.clone(), letter.code.clone(), why))
    }));
    let texts = planned
        .texts
        .into_iter()
        .map(|(_, kind, text)| (kind, text))
        .collect();
    let answer = store
        .submit(WriteCommand::Circulation(
            CirculationCommand::MigrateKohaNoticeTexts(texts),
        ))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::Circulation(CirculationOutput::NoticeTextsSwitched { set, kept }) = answer
    else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok(LettersDone {
        set,
        kept,
        translated,
        of_branches,
        left,
    })
}

/// Writes the texts of the other languages that have none yet; returns how many came and
/// how many had one.
fn translations(
    store: &ElzevirStore,
    planned: Vec<(u64, NoticeTextKind, Language, NoticeText)>,
) -> Result<(usize, usize), String> {
    if planned.is_empty() {
        return Ok((0, 0));
    }
    let written = store.notice_rules().map_err(|e| e.to_string())?.other_texts;
    let (mut came, mut kept) = (0, 0);
    for (_, kind, language, text) in planned {
        if written
            .iter()
            .any(|(spoken, known, _)| (*spoken, *known) == (language, kind))
        {
            kept += 1;
            continue;
        }
        store
            .submit(WriteCommand::Circulation(
                CirculationCommand::SetNoticeText {
                    kind,
                    branch: None,
                    language: Some(language),
                    text: Some(text),
                    read: None,
                },
            ))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        came += 1;
    }
    Ok((came, kept))
}

/// What the branches' letters gave: how many came and how many had a text already, and the
/// letters left out with why.
type OfBranches = ((usize, usize), Vec<(u64, LetterLeftOut)>);

/// Writes the texts of each branch that has none yet. One in the `library`'s own language
/// has no place, as the library's: its text is the one of every language.
fn of_branches(
    store: &ElzevirStore,
    planned: Vec<BranchLetter>,
    library: Language,
) -> Result<OfBranches, String> {
    let (mut came, mut kept) = (0, 0);
    let mut left = Vec::new();
    if planned.is_empty() {
        return Ok(((0, 0), left));
    }
    let branches = store.koha_branch_codes().map_err(|e| e.to_string())?;
    let written = store
        .notice_rules()
        .map_err(|e| e.to_string())?
        .branch_texts;
    for letter in planned {
        let Some(&branch) = branches.get(&letter.branch) else {
            left.push((letter.id, LetterLeftOut::UnknownBranch));
            continue;
        };
        if letter.language == Some(library) {
            left.push((letter.id, LetterLeftOut::Language));
            continue;
        }
        let asked = (branch, letter.language, letter.kind);
        if written
            .iter()
            .any(|(known, spoken, kind, _)| (*known, *spoken, *kind) == asked)
        {
            kept += 1;
            continue;
        }
        store
            .submit(WriteCommand::Circulation(
                CirculationCommand::SetNoticeText {
                    kind: letter.kind,
                    branch: Some(branch),
                    language: letter.language,
                    text: Some(letter.text),
                    read: None,
                },
            ))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        came += 1;
    }
    Ok(((came, kept), left))
}

/// Why a letter was left out, naming the placeholder Koha wrote.
pub(crate) fn leftover(why: &LetterLeftOut) -> String {
    match why {
        LetterLeftOut::Branch => "it is for one branch and goes to a vendor".to_owned(),
        LetterLeftOut::UnknownBranch => "its branch is not in the Elzevir".to_owned(),
        LetterLeftOut::Transport => "it is not for e-mail".to_owned(),
        LetterLeftOut::Language => "it is for one language".to_owned(),
        LetterLeftOut::NoNotice => "Elzevir has no notice for it".to_owned(),
        LetterLeftOut::Html => "it is HTML".to_owned(),
        LetterLeftOut::Markup(written) => format!("{written} has no counterpart"),
        LetterLeftOut::Text(error) => error.to_string(),
    }
}

/// The report: the notices and the letters' keys, never their texts.
pub(crate) fn report(done: &LettersDone) -> String {
    let mut text = format!(
        "notice texts: {} brought from Koha's letters, {} with the library's text already\n",
        done.set.len(),
        done.kept.len()
    );
    // Writing to a String cannot fail.
    if done.translated != (0, 0) {
        let (came, kept) = done.translated;
        writeln!(
            text,
            "notice texts in other languages: {came} brought from Koha's letters, {kept} \
             with the library's text already"
        )
        .unwrap_or_default();
    }
    if done.of_branches != (0, 0) {
        let (came, kept) = done.of_branches;
        writeln!(
            text,
            "notice texts of one branch: {came} brought from Koha's letters, {kept} with a \
             text already"
        )
        .unwrap_or_default();
    }
    for kind in &done.kept {
        writeln!(text, "notice {} keeps the library's text", kind.as_str()).unwrap_or_default();
    }
    for (id, module, code, why) in &done.left {
        writeln!(
            text,
            "letter {id} ({module} {code}) left out: {}",
            leftover(why)
        )
        .unwrap_or_default();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_names_the_kept_notices_and_why_each_letter_was_left_out() {
        let done = LettersDone {
            set: vec![NoticeTextKind::Order],
            kept: vec![NoticeTextKind::OrderClaim],
            translated: (2, 1),
            of_branches: (3, 0),
            left: vec![
                (
                    7,
                    "suggestions".to_owned(),
                    "ACCEPTED".to_owned(),
                    LetterLeftOut::Markup("[% branch.branchemail %]".to_owned()),
                ),
                (
                    9,
                    "suggestions".to_owned(),
                    "TO_PROCESS".to_owned(),
                    LetterLeftOut::NoNotice,
                ),
            ],
        };
        let text = report(&done);
        assert!(text.starts_with(
            "notice texts: 1 brought from Koha's letters, 1 with the library's text already\n"
        ));
        assert!(text.contains("notice texts of one branch: 3 brought"));
        assert!(text.contains(&format!(
            "notice {} keeps the library's text\n",
            NoticeTextKind::OrderClaim.as_str()
        )));
        assert!(text.contains(
            "letter 7 (suggestions ACCEPTED) left out: [% branch.branchemail %] has no counterpart\n"
        ));
        assert!(text.contains(
            "letter 9 (suggestions TO_PROCESS) left out: Elzevir has no notice for it\n"
        ));
    }
}
