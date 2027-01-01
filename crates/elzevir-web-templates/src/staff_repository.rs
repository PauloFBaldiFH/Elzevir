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
    /// The embargo and the licence, of an open deposit.
    pub terms: Option<DepositTerms>,
}

/// Until when a deposit does not reach the public, and what others may do with it
/// (docs/specs/repository/academic-output.md, sections 2 and 3).
pub struct DepositTerms {
    /// The embargo, while there is one.
    pub embargo: Option<EmbargoView>,
    /// What the form of the embargo has: the one there is, or what was typed and refused.
    pub form: EmbargoForm,
    /// Why the last form sent was refused, with its action.
    pub refused: Option<(String, String)>,
    /// What the embargo and the licence were when this page read them.
    pub embargo_read: String,
    /// The same of the licence.
    pub licence_read: String,
    /// Every reason: its code, its name and whether the form has it.
    pub reasons: Vec<(&'static str, String, bool)>,
    /// Today, the earliest last day.
    pub today: String,
    /// Every licence.
    pub licences: Vec<LicenceChoice>,
    /// Whether the deposit is public now, which takes no embargo.
    pub published: bool,
}

/// The embargo of a deposit.
pub struct EmbargoView {
    /// Its last day, as people read it.
    pub until: String,
    /// Whether the record shows meanwhile.
    pub shows_record: bool,
}

/// The fields of the form of an embargo.
#[derive(Default)]
pub struct EmbargoForm {
    /// Its last day.
    pub last_day: String,
    /// What is written beside the reason.
    pub words: String,
    /// Whether the record shows meanwhile.
    pub shows_record: bool,
    /// Why it is lifted, as typed.
    pub lift_words: String,
}

/// A licence of the list.
pub struct LicenceChoice {
    /// Its code.
    pub code: &'static str,
    /// Its name.
    pub name: String,
    /// Whether the form has it.
    pub chosen: bool,
}

impl DepositTerms {
    /// Why the form `action` was refused.
    #[must_use]
    pub fn refusal(&self, action: &str) -> Option<&str> {
        let (refused, why) = self.refused.as_ref()?;
        (refused == action).then_some(why.as_str())
    }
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
    /// Whether the desk may say that it is the text of a recording, or that it is not.
    pub text: Option<DeskText>,
}

/// What a file is to a recording of the deposit, on the deposit screen
/// (docs/specs/repository/deposit.md, "Audio and video on the record", item 5).
pub struct DeskText {
    /// The recordings it may go with: the key, the name, and whether it is this one.
    pub recordings: Vec<(String, String, bool)>,
    /// Whether it is the transcript, and not the captions.
    pub transcript: bool,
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
    /// How the card shows it, when a browser can (stage 5, item 13).
    pub view: Option<FileView>,
}

/// How a page shows a file without saving it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileView {
    /// The address that answers inline.
    pub url: String,
    /// `document` for a frame, `image` for a picture, `player` for a recording.
    pub viewer: &'static str,
    /// Message key of the link: to see, to listen, or to watch.
    pub key: &'static str,
    /// The player, for a recording.
    pub player: Option<Player>,
}

impl FileView {
    /// The name of the recording it plays.
    #[must_use]
    pub fn label(&self) -> &str {
        (self.player.as_ref()).map_or("", |player| player.label.as_str())
    }
}

/// The browser's own player of a recording, with its texts
/// (docs/specs/repository/deposit.md, "Audio and video on the record").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    /// Whether it has a picture, or captions to draw where one would be.
    pub video: bool,
    /// Where the recording is.
    pub url: String,
    /// Its name.
    pub label: String,
    /// The name and address of each file of captions, the first one on.
    pub captions: Vec<(String, String)>,
    /// The name and address of each transcript.
    pub transcripts: Vec<(String, String)>,
}
