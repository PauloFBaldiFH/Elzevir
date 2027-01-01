// SPDX-License-Identifier: GPL-3.0-or-later
//! What the desk reads of guarantors (docs/specs/circulation/guarantors.md, item 6).

use elzevir_domain::guarantor::{GuarantorRefusal, GuarantorView};
use elzevir_domain::patron::PatronId;

use crate::read_mark::ReadMark;

/// One guarantor or guarantee of a patron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuarantorLine {
    /// The patron; `None` for a guarantor outside the library.
    pub patron: Option<PatronId>,
    /// Their card number, for a patron.
    pub cardnumber: Option<String>,
    /// Their name: first name and surname, or the outside guarantor's.
    pub name: String,
    /// The relationship; may be empty.
    pub relationship: String,
}

/// A patron's links.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Guarantors {
    /// Who answers for the patron, patrons first by surname, then the person outside.
    pub guarantors: Vec<GuarantorLine>,
    /// Whom the patron answers for, by surname.
    pub guarantees: Vec<GuarantorLine>,
    /// Whether the patron's category requires a guarantor and they have none (item 5).
    pub missing: bool,
    /// Whether a new patron may be registered with this one as guarantor (item 16).
    pub may_have_dependents: bool,
    /// What the patron lets their guarantors see (item 13).
    pub view: GuarantorView,
}

impl Guarantors {
    /// The mark of who answers for the patron. A guarantor who is a patron goes by their
    /// number: another name of theirs changes no link.
    #[must_use]
    pub fn mark(&self) -> ReadMark {
        let link = |line: &GuarantorLine| {
            let outside = line.patron.is_none().then(|| line.name.clone());
            (line.patron, outside, line.relationship.clone())
        };
        ReadMark::of(&self.guarantors.iter().map(link).collect::<Vec<_>>())
    }
}

/// A guarantee who lets the patron, their guarantor, see something on the OPAC
/// (item 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedGuarantee {
    /// The guarantee.
    pub patron: PatronId,
    /// First name and surname.
    pub name: String,
    /// What they let the guarantor see.
    pub view: GuarantorView,
}

/// Fluent key of a refusal.
#[must_use]
pub const fn message_key(refusal: GuarantorRefusal) -> &'static str {
    match refusal {
        GuarantorRefusal::NotAllowed => "guarantor-error-not-allowed",
        GuarantorRefusal::Required => "guarantor-error-required",
        GuarantorRefusal::Itself => "guarantor-error-itself",
        GuarantorRefusal::UnknownGuarantor => "guarantor-error-unknown",
        GuarantorRefusal::Repeated => "guarantor-error-repeated",
        GuarantorRefusal::GuarantorIsGuarantee => "guarantor-error-is-guarantee",
        GuarantorRefusal::GuarantorIsMinor => "guarantor-error-is-minor",
        GuarantorRefusal::PatronIsGuarantor => "guarantor-error-patron-is-guarantor",
        GuarantorRefusal::BadRelationship => "guarantor-error-relationship",
        GuarantorRefusal::BadGuarantors => "guarantor-error-invalid",
    }
}
