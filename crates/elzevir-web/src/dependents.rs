// SPDX-License-Identifier: GPL-3.0-or-later
//! Registering a dependent from the guarantor's record: the form that comes with the
//! guarantor's contact (docs/specs/circulation/guarantors.md, items 16 to 19).

use std::sync::Arc;

use axum::response::Response;
use elzevir_app::guarantors::message_key;
use elzevir_app::patrons::{Patron, PatronDesk, PatronDeskError};
use elzevir_app::staff::StaffId;
use elzevir_domain::guarantor::{GuarantorRefusal, SharedField, SharedFields};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{DependentView, PatronFormValues};

use crate::AppState;
use crate::desk_registration::{opens_record, patron_url};
use crate::patrons::full_name;
use crate::session::ActiveSession;

/// The guarantor a new patron's form names.
pub(crate) struct Link {
    pub(crate) guarantor: PatronId,
    pub(crate) relationship: String,
}

/// The form as it opens.
pub(crate) struct Start {
    pub(crate) link: Link,
    pub(crate) values: PatronFormValues,
    /// Message key of why this patron cannot be a guarantor.
    pub(crate) refused: Option<&'static str>,
}

/// Opens the guarantor's record, which is logged, and copies the fields the library chose.
///
/// Koha: `members/memberentry.pl`, `PrefillGuaranteeField`.
pub(crate) async fn start(
    state: &AppState,
    session: &ActiveSession,
    desk: &Arc<dyn PatronDesk>,
    guarantor: PatronId,
) -> Result<Start, Response> {
    let patron = crate::patron_form::viewed(desk, session, guarantor).await?;
    let copied = crate::patron_form_rules::of_dependents(state).await;
    let guarantors = &patron.guarantors;
    let refusal = if guarantors.may_have_dependents {
        None
    } else if guarantors.guarantors.is_empty() {
        Some(GuarantorRefusal::GuarantorIsMinor)
    } else {
        Some(GuarantorRefusal::GuarantorIsGuarantee)
    };
    Ok(Start {
        link: Link {
            guarantor,
            relationship: String::new(),
        },
        values: shared(&patron, copied),
        refused: refusal.map(message_key),
    })
}

/// The new patron's form with the guarantor's `copied` fields; one that the form of the
/// category leaves out is not drawn, and so not saved.
fn shared(patron: &Patron, copied: SharedFields) -> PatronFormValues {
    let mut values = PatronFormValues::default();
    let fields = &patron.fields;
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    for field in copied.iter() {
        match field {
            SharedField::Surname => values.surname.clone_from(&fields.surname),
            SharedField::Email => {
                values.email = text(&fields.email);
                values.second_email = text(&fields.second_email);
            }
            SharedField::Phone => values.phone = text(&fields.phone),
            SharedField::Address => values.address = text(&fields.address),
        }
    }
    values
}

/// What the form shows of the guarantor.
pub(crate) struct Known {
    name: String,
    relationships: Vec<String>,
}

impl Known {
    /// `None` when there is no such patron, or the account does not see them.
    pub(crate) fn read(
        desk: &dyn PatronDesk,
        actor: StaffId,
        guarantor: PatronId,
    ) -> Result<Option<Self>, PatronDeskError> {
        if desk.out_of_sight(actor, guarantor)?.is_some() {
            return Ok(None);
        }
        let Some(patron) = desk.patron(guarantor)? else {
            return Ok(None);
        };
        Ok(Some(Self {
            name: full_name(&patron.fields.surname, patron.fields.called()),
            relationships: desk.relationships()?,
        }))
    }

    /// The form's part with the guarantor and the relationship `link` holds.
    pub(crate) fn view(
        self,
        state: &AppState,
        session: &ActiveSession,
        link: Link,
    ) -> DependentView {
        DependentView {
            guarantor: link.guarantor.0,
            name: self.name,
            url: patron_url(link.guarantor, opens_record(state, session)),
            relationships: self.relationships,
            relationship: link.relationship,
        }
    }
}
