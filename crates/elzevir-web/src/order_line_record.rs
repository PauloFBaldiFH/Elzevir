// SPDX-License-Identifier: GPL-3.0-or-later
//! The record typed on a new order line's form (docs/specs/acquisitions/orders.md,
//! item 12): its fields, the record they make and the stored records it may repeat.

use elzevir_app::catalog::NewRecord;
use elzevir_app::duplicates::{Candidate, Likeness};
use elzevir_app::editing::FieldError;
use elzevir_app::material::ContentKind;
use elzevir_app::order_record::{MAX_SHORT_CHARS, ShortRecord};
use elzevir_app::purchase_suggestions::SuggestionFields;
use elzevir_web_templates::{I18n, OrderLineDuplicate, SuggestionInput, SuggestionInputKind};

use crate::AppState;
use crate::duplicates::{Created, look_up, page};
use crate::opac_suggestions::formats;

/// The record's fields as posted.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct TypedRecord {
    title: String,
    author: String,
    isbn: String,
    ean: String,
    publisher: String,
    year: String,
    edition: String,
    series: String,
    format: String,
}

impl TypedRecord {
    /// Keeps `value` when `name` is one of the record's fields; whether it was.
    pub(crate) fn read(&mut self, name: &str, value: &str) -> bool {
        let field = match name {
            "title" => &mut self.title,
            "author" => &mut self.author,
            "isbn" => &mut self.isbn,
            "ean" => &mut self.ean,
            "publisher" => &mut self.publisher,
            "year" => &mut self.year,
            "edition" => &mut self.edition,
            "series" => &mut self.series,
            "format" => &mut self.format,
            _ => return false,
        };
        value.clone_into(field);
        true
    }

    /// The fields of an accepted suggestion without a record (orders.md, item 14).
    pub(crate) fn of_suggestion(fields: &SuggestionFields) -> Self {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        Self {
            title: fields.title.clone(),
            author: text(&fields.author),
            isbn: text(&fields.isbn),
            ean: String::new(),
            publisher: text(&fields.publisher),
            year: fields.year.map(|year| year.to_string()).unwrap_or_default(),
            edition: String::new(),
            series: text(&fields.series),
            format: text(&fields.format),
        }
    }

    /// The record as the catalog will check it; an unknown kind of content is none.
    pub(crate) fn short(&self) -> ShortRecord {
        ShortRecord {
            title: self.title.clone(),
            author: self.author.clone(),
            isbn: self.isbn.clone(),
            ean: self.ean.clone(),
            publisher: self.publisher.clone(),
            year: self.year.clone(),
            edition: self.edition.clone(),
            series: self.series.clone(),
            content: ContentKind::from_name(self.format.trim()),
        }
    }

    /// The fields as the form draws them.
    pub(crate) fn inputs(&self, t: &I18n) -> Vec<SuggestionInput> {
        let text = |name: &'static str, key: &str, value: &str, required: bool| SuggestionInput {
            name,
            label: t.get(key),
            required,
            value: value.to_owned(),
            kind: SuggestionInputKind::Text(MAX_SHORT_CHARS),
        };
        let format = self.format.trim();
        vec![
            text("title", "suggestion-field-title", &self.title, true),
            text("author", "suggestion-field-author", &self.author, false),
            text("isbn", "suggestion-field-isbn", &self.isbn, false),
            text("ean", "order-record-ean", &self.ean, false),
            text(
                "publisher",
                "suggestion-field-publisher",
                &self.publisher,
                false,
            ),
            text("year", "suggestion-field-year", &self.year, false),
            text("edition", "order-record-edition", &self.edition, false),
            text("series", "suggestion-field-series", &self.series, false),
            SuggestionInput {
                name: "format",
                label: t.get("suggestion-field-format"),
                required: false,
                value: format.to_owned(),
                kind: SuggestionInputKind::Select(formats(
                    t,
                    (!format.is_empty()).then_some(format),
                )),
            },
        ]
    }
}

/// The form field an error of the record names: the ISBN for the identifiers, as the
/// EAN is not checked, and the kind of content for the classes.
pub(crate) fn field_of(error: &FieldError) -> &'static str {
    match error.field {
        "identifiers" => "isbn",
        "classes" => "format",
        field => field,
    }
}

/// The stored records the new one may repeat, each with the line's form for it, `form`
/// followed by the record's number
/// (record-creation.md, items 30 to 32).
pub(crate) async fn duplicates(
    state: &AppState,
    record: NewRecord,
    form: &str,
) -> Vec<OrderLineDuplicate> {
    let t = &state.inner.i18n;
    look_up(state, Created::Family(Box::new(record)))
        .await
        .into_iter()
        .map(|candidate| view(t, &candidate, form))
        .collect()
}

fn view(t: &I18n, candidate: &Candidate, form: &str) -> OrderLineDuplicate {
    OrderLineDuplicate {
        title: candidate.title.clone(),
        detail: [candidate.work.agent.clone(), candidate.date.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
        why: t.get(match candidate.likeness {
            Likeness::SameIsbn(_) => "duplicates-why-isbn",
            Likeness::SameTitleAndAuthor => "duplicates-why-title",
        }),
        use_url: candidate
            .instance
            .map(|instance| format!("{form}{}", instance.0)),
        open_url: page(candidate),
    }
}
