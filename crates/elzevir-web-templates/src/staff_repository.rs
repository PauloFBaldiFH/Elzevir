// SPDX-License-Identifier: GPL-3.0-or-later
use crate::I18n;

/// A cataloguer's repository workspace.
#[derive(askama::Template)]
#[template(path = "staff_repository.html")]
pub struct StaffDeposit<'a> {
    /// Localized messages.
    pub t: &'a I18n,
    /// Token for this authenticated session.
    pub csrf: String,
    /// Instance selected for lookup or editing.
    pub instance: Option<i64>,
    /// Selected catalogue title.
    pub title: String,
    /// Whether the linked instance is concealed in the OPAC.
    pub opac_hidden: bool,
    /// Canonical identifier of the open deposit.
    pub id: Option<String>,
    /// Localized state label.
    pub state_key: &'static str,
    /// Logical files with their version controls.
    pub files: Vec<StaffDepositFile>,
    /// Collection identifier, name and membership.
    pub collections: Vec<(String, String, bool)>,
    /// Current collection name filter.
    pub filter: String,
}

/// One logical file shown to the staff member.
pub struct StaffDepositFile {
    /// Canonical file identifier.
    pub id: String,
    /// Human-readable label.
    pub label: String,
    /// Localization key for its role.
    pub role: &'static str,
    /// Staff-only access.
    pub restricted: bool,
    /// Current version or zero when there is none.
    pub current: u64,
    /// Last sequence issued, including retired versions.
    pub last: u64,
    /// Retry key for the upload form.
    pub operation: String,
}

/// The files of an Instance's "Digital files" card in the cataloging canvas, loaded when
/// its family opens (docs/specs/repository/deposit.md, stage 5, item 16).
#[derive(askama::Template)]
#[template(path = "staff_deposit_card.html")]
pub struct StaffDepositCard<'a> {
    /// Localized messages.
    pub t: &'a I18n,
    /// The Instance, for the deposit screen's address.
    pub instance: i64,
    /// The deposit's files, primary first.
    pub files: Vec<DepositCardFile>,
}

/// One file of the "Digital files" card.
pub struct DepositCardFile {
    /// Its label.
    pub label: String,
    /// Message key of its role.
    pub role_key: &'static str,
    /// Whether only staff may read it.
    pub restricted: bool,
    /// Its current version's format, size and address; `None` without one.
    pub current: Option<DepositCardVersion>,
}

/// The current version of a file in the "Digital files" card.
pub struct DepositCardVersion {
    /// The format's icon and name.
    pub format: crate::Badge,
    /// Its size, as people read it.
    pub size: String,
    /// The staff download address of this version.
    pub download_url: String,
    /// How the card shows it, for PDF and images only (stage 5, item 13).
    pub view: Option<DepositCardView>,
}

/// How the "Digital files" card shows a file inside itself.
pub struct DepositCardView {
    /// The staff address that answers inline.
    pub url: String,
    /// `document` for a frame, `image` for a picture.
    pub viewer: &'static str,
}
