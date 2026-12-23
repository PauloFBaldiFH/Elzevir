// SPDX-License-Identifier: GPL-3.0-or-later
//! Subjects from the photographs of a table of contents or a back cover
//! (docs/specs/catalog/ai-proposals.md, "Subjects from a photograph").

use askama::Template;

use crate::I18n;

/// A subject of the library that a suggested heading found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoSubject {
    /// The subject.
    pub id: i64,
    /// Its heading.
    pub heading: String,
    /// What it names and its thesaurus, as shown.
    pub detail: String,
    /// How many Works have it.
    pub works: u64,
    /// Whether this Work already does.
    pub present: bool,
}

/// `GET /equipe/acervo/instancia/{id}/assuntos-por-foto`, and its answers.
#[derive(Template)]
#[template(path = "staff_photo_subjects.html")]
pub struct StaffPhotoSubjects<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// The screen's address.
    pub path: String,
    /// The Instance.
    pub instance: i64,
    /// Its title.
    pub title: String,
    /// How many editions of the Work the library has.
    pub editions: usize,
    /// The headings of the Work now.
    pub subjects: Vec<String>,
    /// Each heading suggested, with the subjects of the library that it found.
    pub found: Vec<(String, Vec<PhotoSubject>)>,
    /// The headings suggested that the library does not have.
    pub unknown: Vec<String>,
    /// What was done, as shown.
    pub notice: Option<String>,
    /// The page that undoes it.
    pub undo: Option<String>,
    /// Why nothing was done, as shown.
    pub refused: Option<String>,
}

impl StaffPhotoSubjects<'_> {
    fn count(&self, key: &str, count: u64) -> String {
        self.t.get_numbers(key, &[("count", count)])
    }

    fn editions(&self) -> Option<String> {
        let count = u64::try_from(self.editions).unwrap_or(u64::MAX);
        (count > 1).then(|| self.count("photo-subjects-editions", count))
    }

    /// The search of the authorities by the words of a heading.
    #[expect(clippy::unused_self, reason = "askama calls it on the template")]
    fn search(&self, heading: &str) -> String {
        format!(
            "/equipe/acervo/autoridades?classe=assuntos&q={}",
            crate::url_encode(heading)
        )
    }

    /// Whether some box can be marked.
    fn addable(&self) -> bool {
        self.found
            .iter()
            .any(|(_, found)| found.iter().any(|one| !one.present))
    }
}
