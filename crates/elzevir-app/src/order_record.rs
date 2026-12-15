// SPDX-License-Identifier: GPL-3.0-or-later
//! The record of an order line typed as a short description (docs/specs/acquisitions/
//! orders.md, item 12): title, author, ISBN, EAN, publisher, year, edition, series and
//! the kind of content, made into a new family through the catalog's own record
//! creation.
//!
//! Koha: `acqui/neworderempty.pl` without `biblionumber`, whose "catalog details" become
//! a biblio in `acqui/addorder.pl` (`AddBiblio` of `title`, `author`, `isbn`, `ean`,
//! `publishercode`, `publicationyear`, `editionstatement`, `series` and `itemtype`).

use elzevir_domain::catalog::{AgentKind, IdentifierKind};

use crate::catalog::{
    ClassChoice, InstanceChange, NewContribution, NewIdentifier, NewRecord, WorkChange,
};
use crate::creating::new_record;
use crate::editing::FieldError;
use crate::material::ContentKind;

/// Most characters of one field, as a suggestion's (suggestions.md, item 1).
pub const MAX_SHORT_CHARS: usize = 255;

/// A record typed for an order line; empty text is left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShortRecord {
    /// The title, required.
    pub title: String,
    /// The main contributor, as written.
    pub author: String,
    /// The ISBN.
    pub isbn: String,
    /// The EAN.
    pub ean: String,
    /// The publisher.
    pub publisher: String,
    /// The year of publication, as written.
    pub year: String,
    /// The edition statement.
    pub edition: String,
    /// The series statement.
    pub series: String,
    /// The kind of content, one of the official categories.
    pub content: Option<ContentKind>,
}

/// `text` trimmed, `None` when empty.
fn given(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// A class chosen, when there is one.
fn chosen(class: Option<&str>) -> Vec<ClassChoice> {
    class
        .map(|class| ClassChoice {
            class: class.to_owned(),
        })
        .into_iter()
        .collect()
}

impl ShortRecord {
    /// The fields, by their form names, longer than [`MAX_SHORT_CHARS`].
    fn too_long(&self) -> Vec<FieldError> {
        [
            ("title", &self.title),
            ("author", &self.author),
            ("isbn", &self.isbn),
            ("ean", &self.ean),
            ("publisher", &self.publisher),
            ("year", &self.year),
            ("edition", &self.edition),
            ("series", &self.series),
        ]
        .into_iter()
        .filter(|(_, text)| text.trim().chars().count() > MAX_SHORT_CHARS)
        .map(|(field, _)| FieldError {
            field,
            message_key: "order-record-error-long",
        })
        .collect()
    }

    /// The new family: a Work with the title, the author as its main contributor and the
    /// kind's class; its Instance with the rest.
    ///
    /// # Errors
    ///
    /// The fields that cannot be stored as written, named as the form names them
    /// (`identifiers` stands for the ISBN and the EAN).
    pub fn record(&self) -> Result<NewRecord, Vec<FieldError>> {
        let long = self.too_long();
        if !long.is_empty() {
            return Err(long);
        }
        let (work_class, instance_class) = self.content.map_or((None, None), ContentKind::classes);
        let mut work = vec![
            WorkChange::Title(self.title.clone()),
            WorkChange::Classes(chosen(work_class)),
        ];
        if let Some(author) = given(&self.author) {
            work.push(WorkChange::Contributions(vec![NewContribution {
                kind: AgentKind::Person,
                heading: author,
                role: None,
                role_term: None,
                primary: true,
                name_parts: Vec::new(),
                identifiers: Vec::new(),
                authority: None,
            }]));
        }
        let identifiers = [
            (IdentifierKind::Isbn, &self.isbn),
            (IdentifierKind::Ean, &self.ean),
        ]
        .into_iter()
        .filter_map(|(kind, value)| {
            given(value).map(|value| NewIdentifier {
                kind,
                value,
                qualifier: None,
            })
        })
        .collect();
        let instance = vec![
            InstanceChange::Classes(chosen(instance_class)),
            InstanceChange::Publisher(given(&self.publisher)),
            InstanceChange::Date(given(&self.year)),
            InstanceChange::Edition(given(&self.edition)),
            InstanceChange::Series(given(&self.series)),
            InstanceChange::Identifiers(identifiers),
        ];
        new_record(work, instance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_record_makes_a_family() {
        let short = ShortRecord {
            title: "  Romance Fictício das Marés ".to_owned(),
            author: "Silva, Ana Fictícia".to_owned(),
            isbn: "978-85-359-0277-8".to_owned(),
            ean: String::new(),
            publisher: "Editora Fictícia".to_owned(),
            year: "2027".to_owned(),
            edition: "2. ed.".to_owned(),
            series: String::new(),
            content: Some(ContentKind::Text),
        };
        let record = short.record().unwrap();
        assert_eq!(record.work_title, "Romance Fictício das Marés");
        assert_eq!(record.instance.title, "Romance Fictício das Marés");
        assert_eq!(record.work_description.classes, ["Text"]);
        let [author] = record.contributions.as_slice() else {
            panic!("one contributor: {:?}", record.contributions)
        };
        assert!(author.primary);
        assert_eq!(author.heading, "Silva, Ana Fictícia");
        assert_eq!(
            record.instance.publisher.as_deref(),
            Some("Editora Fictícia")
        );
        assert_eq!(record.instance.date.as_deref(), Some("2027"));
        assert_eq!(record.instance.edition.as_deref(), Some("2. ed."));
        assert_eq!(record.instance.series, None);
        let [isbn] = record.instance.identifiers.as_slice() else {
            panic!("one identifier: {:?}", record.instance.identifiers)
        };
        assert_eq!(isbn.kind, IdentifierKind::Isbn);
    }

    #[test]
    fn tactile_content_is_a_tactile_instance() {
        let record = ShortRecord {
            title: "Mapa em relevo".to_owned(),
            content: Some(ContentKind::Tactile),
            ..ShortRecord::default()
        }
        .record()
        .unwrap();
        assert!(record.work_description.classes.is_empty());
        assert_eq!(record.instance.description.classes, ["Tactile"]);
        assert!(record.contributions.is_empty());
    }

    #[test]
    fn a_record_without_title_or_with_long_text_is_refused() {
        let untitled = ShortRecord {
            title: "   ".to_owned(),
            ..ShortRecord::default()
        };
        let errors = untitled.record().unwrap_err();
        assert!(
            errors.iter().any(|error| error.field == "title"),
            "{errors:?}"
        );

        let long = ShortRecord {
            title: "Título".to_owned(),
            publisher: "x".repeat(MAX_SHORT_CHARS + 1),
            ..ShortRecord::default()
        };
        let errors = long.record().unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].field, "publisher");
    }

    #[test]
    fn a_wrong_isbn_is_named() {
        let errors = ShortRecord {
            title: "Título".to_owned(),
            isbn: "978-85-359-0277-0".to_owned(),
            ..ShortRecord::default()
        }
        .record()
        .unwrap_err();
        assert!(
            errors.iter().any(|error| error.field == "identifiers"),
            "{errors:?}"
        );
    }
}
