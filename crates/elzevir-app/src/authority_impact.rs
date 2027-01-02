// SPDX-License-Identifier: GPL-3.0-or-later
//! What renaming an authority changes, read before it is saved
//! (docs/specs/catalog/authorities.md, items 42 to 49).

use elzevir_domain::catalog::WorkId;

/// How many Works the preview names; the Works dialog and the catalog have the rest.
pub const IMPACT_SAMPLE: usize = 5;

/// Which Works an operation on an authority changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactScope {
    /// Correcting its heading: both sides, when a record joins the agent and the subject
    /// of the same name.
    Correction,
    /// Merging it into another: only the links of its own side move (item 48).
    Merge,
}

/// The reach of an authority: what saving its heading changes and what else shows it. No
/// count says who has, asked for or keeps a record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuthorityImpact {
    /// The Works that name it within the scope asked, each once: those that get a new
    /// version.
    pub works: usize,
    /// The Instances of those Works: the public records that get a new version.
    pub instances: usize,
    /// How the Works name it, the most Works first. A Work that names it in two roles
    /// counts in both.
    pub roles: Vec<ImpactRole>,
    /// Subscriptions still open to those records.
    pub subscriptions: usize,
    /// Order lines for those records still to be received.
    pub orders: usize,
    /// The library's own lists with one of those records. Patrons' lists are not counted.
    pub lists: usize,
    /// The Works, of these or others, that have the same name on the other side, in an
    /// authority of its own that this correction reaches only when asked (item 46a).
    pub same_name: usize,
    /// Up to [`IMPACT_SAMPLE`] of the Works, by title.
    pub sample: Vec<ImpactWork>,
}

/// One way of naming an authority, with the Works that name it so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpactRole {
    /// The role.
    pub role: ImpactRoleName,
    /// How many Works.
    pub works: usize,
}

/// How a Work names an authority.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ImpactRoleName {
    /// A contributor with this role, as catalogued (a relator code or a term).
    Contributor(String),
    /// A contributor whose record gives no role.
    ContributorWithoutRole,
    /// A subject.
    Subject,
    /// The place of publication of an edition of it.
    PlaceOfPublication,
}

/// A Work of the sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpactWork {
    /// The Work.
    pub work: WorkId,
    /// Its title.
    pub title: String,
    /// The publication date of its first Instance that has one, as catalogued.
    pub date: Option<String>,
    /// How it names the authority, each once.
    pub roles: Vec<ImpactRoleName>,
}
