// SPDX-License-Identifier: GPL-3.0-or-later
//! Fields of a title that a recipe writes from one plain column, although
//! the generated BIBFRAME model has no column for them (spec
//! `import-recipe.md`, "Fields of the publication").
use elzevir_domain::statement::{Resource, Statement, Value};

use crate::catalog::{InstanceChange, WorkChange};

/// One field. Each takes one value per title.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CatalogField {
    /// The rest of the Instance's title, after ` : `.
    Subtitle,
    /// The place of publication.
    Place,
    /// The publisher.
    Publisher,
    /// The date of publication, as written.
    Date,
    /// The physical description, as written.
    Extent,
    /// The Dewey number of the Work.
    Ddc,
    /// The Universal Decimal Classification number of the Work.
    Udc,
}

/// The values a row gives these fields, until its record is built.
#[derive(Debug, Default)]
pub(super) struct CatalogValues {
    subtitle: Option<String>,
    ddc: Option<String>,
    udc: Option<String>,
}

impl CatalogField {
    /// Every field, in the order they are offered.
    pub(super) const ALL: [Self; 7] = [
        Self::Subtitle,
        Self::Place,
        Self::Publisher,
        Self::Date,
        Self::Extent,
        Self::Ddc,
        Self::Udc,
    ];

    /// The qualified destination in a recipe.
    pub(super) const fn target(self) -> &'static str {
        match self {
            Self::Subtitle => "Instance.catalog.subtitle",
            Self::Place => "Instance.catalog.place",
            Self::Publisher => "Instance.catalog.publisher",
            Self::Date => "Instance.catalog.date",
            Self::Extent => "Instance.catalog.extent",
            Self::Ddc => "Work.catalog.ddc",
            Self::Udc => "Work.catalog.udc",
        }
    }

    /// The field with exactly this destination.
    pub(super) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.target() == name)
    }
}

impl CatalogValues {
    /// Takes the value of one field: into `instance` when the Instance has a
    /// change of its own for it, or kept for [`Self::finish`].
    pub(super) fn take(
        &mut self,
        field: CatalogField,
        value: String,
        instance: &mut Vec<InstanceChange>,
    ) {
        match field {
            CatalogField::Subtitle => self.subtitle = Some(value),
            CatalogField::Ddc => self.ddc = Some(value),
            CatalogField::Udc => self.udc = Some(value),
            CatalogField::Place => instance.push(InstanceChange::Place(Some(value))),
            CatalogField::Publisher => instance.push(InstanceChange::Publisher(Some(value))),
            CatalogField::Date => instance.push(InstanceChange::Date(Some(value))),
            CatalogField::Extent => instance.push(InstanceChange::Extent(Some(value))),
        }
    }

    /// Adds what needs the other changes: the subtitle after the Instance's
    /// title, or the Work's when it has none, and the main classification.
    /// The Dewey number is the main one when there are both, as in a MARC
    /// record; the other becomes the returned statement of the Work.
    pub(super) fn finish(
        self,
        work: &mut Vec<WorkChange>,
        instance: &mut Vec<InstanceChange>,
    ) -> Option<Statement> {
        if let Some(subtitle) = self.subtitle {
            let own = instance.iter_mut().find_map(|change| match change {
                InstanceChange::Title(title) => Some(title),
                _ => None,
            });
            if let Some(title) = own {
                *title = format!("{} : {}", title.trim_end(), subtitle.trim_start());
            } else if let Some(title) = work.iter().find_map(|change| match change {
                WorkChange::Title(title) => Some(title),
                _ => None,
            }) {
                instance.push(InstanceChange::Title(format!(
                    "{} : {}",
                    title.trim_end(),
                    subtitle.trim_start()
                )));
            }
        }
        let (main, scheme, other) = match (self.ddc, self.udc) {
            (Some(ddc), udc) => (ddc, "ddc", udc),
            (None, Some(udc)) => (udc, "udc", None),
            (None, None) => return None,
        };
        work.push(WorkChange::Classification {
            number: Some(main),
            scheme: Some(scheme.to_owned()),
        });
        other.as_deref().map(udc)
    }
}

/// The UDC number a Work has beside its main classification.
fn udc(number: &str) -> Statement {
    Statement {
        property: "classification".to_owned(),
        value: Value::Resource(Resource {
            class: "ClassificationUdc".to_owned(),
            statements: vec![Statement {
                property: "classificationPortion".to_owned(),
                value: Value::Literal {
                    text: number.trim().to_owned(),
                    language: None,
                },
            }],
            label: None,
        }),
    }
}
