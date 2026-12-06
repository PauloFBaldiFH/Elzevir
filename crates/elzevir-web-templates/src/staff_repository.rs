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
    /// Whether the Instance is a `bf:Print`, for the digital copy note (stage 5, item 18).
    pub print: bool,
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

/// One logical file of the deposit screen, as a card (docs/specs/repository/deposit.md,
/// stage 5, item 19).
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
    /// The current version's format and size, when there is one.
    pub shown: Option<DeskFileFormat>,
    /// Retry key for the upload form.
    pub operation: String,
    /// Its versions, newest first.
    pub versions: Vec<DeskVersionRow>,
    /// Whether it can move one place earlier among the files of its role.
    pub earlier: bool,
    /// Whether it can move one place later among the files of its role.
    pub later: bool,
}

/// The format and size of a file's current version on its card.
pub struct DeskFileFormat {
    /// The format's icon and name.
    pub format: crate::Badge,
    /// Its size, as people read it.
    pub size: String,
}

/// One row of a file's version history table.
pub struct DeskVersionRow {
    /// Its sequence number.
    pub seq: u64,
    /// Upload date and time in the library's time zone.
    pub uploaded: String,
    /// Login of the staff member who uploaded it.
    pub operator: String,
    /// The file name it was uploaded with.
    pub name: String,
    /// Its size, as people read it.
    pub size: String,
    /// Message key of its status: current, older or withdrawn.
    pub status_key: &'static str,
    /// Whether it can still be withdrawn.
    pub withdrawable: bool,
    /// Whether withdrawing it must also withdraw the published deposit, being the current
    /// public primary file.
    pub takes_deposit: bool,
    /// The staff download address of this version.
    pub download_url: String,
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
