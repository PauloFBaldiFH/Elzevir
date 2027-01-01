// SPDX-License-Identifier: GPL-3.0-or-later
//! The documents of a purchase, attached to a basket or to an invoice
//! (docs/specs/acquisitions/purchase-documents.md).
//!
//! The bytes stay in the digital repository's storage; what they are and whose they are
//! stays in a register of their own, which the portal does not read.

use std::io::{Cursor, Read};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::baskets::BasketId;
use crate::invoices::InvoiceId;
use crate::online_collection::agreements::AgreementId;
use crate::repository::{InstalledObject, ObjectInfo, ObjectStore, RepositoryError};
use crate::staff::{Permission, StaffId};

/// Most bytes of a document (item 4).
pub const MAX_DOCUMENT_BYTES: usize = 20 * 1024 * 1024;

/// Most documents of one basket or invoice (item 4).
pub const MAX_DOCUMENTS: usize = 100;

/// The media type of a file of Koha's that is of no type taken.
const OTHER_TYPE: &str = "application/octet-stream";

/// Longest file name, and longest description, in characters; Koha's `misc_files` keeps
/// 255 of each.
pub const MAX_DOCUMENT_TEXT: usize = 255;

/// Number of a document, never given again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PurchaseFileId(pub i64);

/// A purchase: what has documents (item 1) and the library's own fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PurchaseOwner {
    /// A basket of orders.
    Basket(BasketId),
    /// A vendor's invoice.
    Invoice(InvoiceId),
}

/// What a document is attached to: a purchase, or an agreement about electronic resources
/// (electronic-resources.md, item 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileOwner {
    /// A basket of orders.
    Basket(BasketId),
    /// A vendor's invoice.
    Invoice(InvoiceId),
    /// An agreement about electronic resources.
    Agreement(AgreementId),
}

impl From<PurchaseOwner> for FileOwner {
    fn from(owner: PurchaseOwner) -> Self {
        match owner {
            PurchaseOwner::Basket(id) => Self::Basket(id),
            PurchaseOwner::Invoice(id) => Self::Invoice(id),
        }
    }
}

/// A type of file a document may be (item 3). The name says which, and the first bytes
/// must agree with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentType {
    /// The end of the file's name, without the dot, in lower case.
    pub extension: &'static str,
    /// Its media type.
    pub media_type: &'static str,
    signature: Signature,
}

/// How the bytes of a type are recognized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signature {
    /// They start with one of these.
    Starts(&'static [&'static [u8]]),
    /// They hold no byte zero, which no text has.
    Text,
}

const ZIP: Signature = Signature::Starts(&[b"PK\x03\x04"]);
const JPEG: Signature = Signature::Starts(&[b"\xff\xd8\xff"]);
const TIFF: Signature = Signature::Starts(&[b"II*\0", b"MM\0*"]);
/// The compound file of the older Office programs.
const COMPOUND: Signature = Signature::Starts(&[b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"]);
/// A DER sequence with a length of one to four bytes, or an indefinite one.
const DER: Signature = Signature::Starts(&[
    b"\x30\x80",
    b"\x30\x81",
    b"\x30\x82",
    b"\x30\x83",
    b"\x30\x84",
]);

const fn of(
    extension: &'static str,
    media_type: &'static str,
    signature: Signature,
) -> DocumentType {
    DocumentType {
        extension,
        media_type,
        signature,
    }
}

impl DocumentType {
    /// Every type taken, in the order the page names them.
    pub const ALL: &'static [Self] = &[
        of("pdf", "application/pdf", Signature::Starts(&[b"%PDF-"])),
        of(
            "png",
            "image/png",
            Signature::Starts(&[b"\x89PNG\r\n\x1a\n"]),
        ),
        of("jpg", "image/jpeg", JPEG),
        of("jpeg", "image/jpeg", JPEG),
        of("tif", "image/tiff", TIFF),
        of("tiff", "image/tiff", TIFF),
        of(
            "docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            ZIP,
        ),
        of(
            "xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            ZIP,
        ),
        of("odt", "application/vnd.oasis.opendocument.text", ZIP),
        of("ods", "application/vnd.oasis.opendocument.spreadsheet", ZIP),
        of("doc", "application/msword", COMPOUND),
        of("xls", "application/vnd.ms-excel", COMPOUND),
        of("csv", "text/csv", Signature::Text),
        of("txt", "text/plain", Signature::Text),
        of("xml", "application/xml", Signature::Text),
        of("p7s", "application/pkcs7-signature", DER),
    ];

    /// The type of a file named `name` that holds `bytes` (item 3).
    ///
    /// # Errors
    /// [`PurchaseFileRefusal::Type`] for a type that is not taken, and
    /// [`PurchaseFileRefusal::Content`] when the bytes are not of the type the name says.
    pub fn read(name: &str, bytes: &[u8]) -> Result<Self, PurchaseFileRefusal> {
        let extension = name
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase());
        let found = Self::ALL
            .iter()
            .find(|kind| extension.as_deref() == Some(kind.extension))
            .ok_or(PurchaseFileRefusal::Type)?;
        let agrees = match found.signature {
            Signature::Starts(marks) => marks.iter().any(|mark| bytes.starts_with(mark)),
            Signature::Text => !bytes.contains(&0),
        };
        if agrees {
            Ok(*found)
        } else {
            Err(PurchaseFileRefusal::Content)
        }
    }
}

/// The last part of `name`, as some browsers send the whole path, without the characters
/// that no file name should show; cut to [`MAX_DOCUMENT_TEXT`] keeping its end, which says
/// the type.
#[must_use]
pub fn document_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last
        .chars()
        .filter(|c| !c.is_control() && !is_direction_mark(*c))
        .collect();
    let clean = clean.trim();
    let extra = clean.chars().count().saturating_sub(MAX_DOCUMENT_TEXT);
    clean.chars().skip(extra).collect()
}

/// Whether `c` changes the direction of the text after it, which can make `exe.pdf` show
/// as something else.
const fn is_direction_mark(c: char) -> bool {
    matches!(
        c,
        '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

/// A document as the register keeps it. Its name and description stay out of the audit log,
/// so that taking a document out takes them too (item 9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPurchaseFile {
    /// The name it was sent with.
    #[serde(skip)]
    pub name: String,
    /// What it is, in the library's words; empty when not said.
    #[serde(skip)]
    pub description: String,
    /// Its media type.
    pub media_type: String,
    /// The SHA-256 of its bytes.
    pub sha256: [u8; 32],
    /// Its size.
    pub bytes: u64,
    /// When it was attached, in seconds.
    pub at: i64,
}

/// A change to the documents of a purchase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PurchaseFileCommand {
    /// Attaches a document whose bytes are already kept (item 2; Koha:
    /// `Koha::Misc::Files::addFile`).
    Attach {
        /// The basket or invoice.
        owner: FileOwner,
        /// The document.
        file: NewPurchaseFile,
    },
    /// Takes a document out (item 6; Koha: `Koha::Misc::Files::delFile`).
    Detach {
        /// The basket or invoice it is attached to.
        owner: FileOwner,
        /// The document.
        id: PurchaseFileId,
    },
}

impl PurchaseFileCommand {
    /// What the document is attached to.
    #[must_use]
    pub const fn owner(&self) -> FileOwner {
        match self {
            Self::Attach { owner, .. } | Self::Detach { owner, .. } => *owner,
        }
    }

    /// Who may change the purchase may change its documents (purchase-documents.md, item 2).
    /// Koha: any acquisitions permission, on `invoice-files.pl`.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self.owner() {
            FileOwner::Basket(_) => Permission::Orders,
            FileOwner::Invoice(_) => Permission::Invoices,
            FileOwner::Agreement(_) => Permission::OnlineAgreements,
        }
    }

    /// Its name in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Attach { .. } => "acquisitions.attach_document",
            Self::Detach { .. } => "acquisitions.detach_document",
        }
    }
}

/// Why a document is not attached or taken out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PurchaseFileRefusal {
    /// No basket or invoice has this number.
    #[error("there is no such basket or invoice")]
    UnknownOwner,
    /// The staff member may not manage the basket (orders.md, item 4).
    #[error("the basket is managed by others")]
    NotYours,
    /// The basket or invoice has no such document.
    #[error("there is no such document here")]
    Unknown,
    /// No file came, or an empty one.
    #[error("no file, or an empty one")]
    Empty,
    /// The file is over [`MAX_DOCUMENT_BYTES`].
    #[error("the file is over {MAX_DOCUMENT_BYTES} bytes")]
    TooLarge,
    /// The type is not one of [`DocumentType::ALL`].
    #[error("this type of file is not taken")]
    Type,
    /// The bytes are not of the type the name says.
    #[error("the file's content is not what its name says")]
    Content,
    /// The description is over [`MAX_DOCUMENT_TEXT`] characters or holds a control one.
    #[error("the description takes at most {MAX_DOCUMENT_TEXT} characters")]
    Description,
    /// The basket or invoice has [`MAX_DOCUMENTS`] documents.
    #[error("there are {MAX_DOCUMENTS} documents already")]
    TooMany,
    /// The very same file is attached here already, as when the form is sent twice.
    #[error("this very file is here already")]
    AlreadyHere,
}

impl PurchaseFileRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownOwner => "purchase-files-error-owner",
            Self::NotYours => "basket-error-not-yours",
            Self::Unknown => "purchase-files-error-unknown",
            Self::Empty => "purchase-files-error-empty",
            Self::TooLarge => "purchase-files-error-too-large",
            Self::Type => "purchase-files-error-type",
            Self::Content => "purchase-files-error-content",
            Self::Description => "purchase-files-error-description",
            Self::TooMany => "purchase-files-error-too-many",
            Self::AlreadyHere => "purchase-files-error-already-here",
        }
    }
}

/// A refusal, or a failure of storage.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PurchaseFilesError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] PurchaseFileRefusal),
    /// The disk has no room left for the file.
    #[error("there is no room for the file")]
    NoRoom,
    /// The bytes are missing or are no longer the ones attached.
    #[error("the document's bytes are missing or damaged")]
    Damaged,
    /// Storage failed or is busy.
    #[error("the documents are unavailable: {0}")]
    Unavailable(String),
}

impl From<RepositoryError> for PurchaseFilesError {
    fn from(error: RepositoryError) -> Self {
        match error {
            RepositoryError::TooLarge => PurchaseFileRefusal::TooLarge.into(),
            RepositoryError::InvalidState => PurchaseFileRefusal::Empty.into(),
            RepositoryError::InsufficientSpace => Self::NoRoom,
            RepositoryError::ObjectUnavailable => Self::Damaged,
            other => Self::Unavailable(other.code().to_owned()),
        }
    }
}

/// A document attached to a basket or invoice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurchaseFile {
    /// Its number.
    pub id: PurchaseFileId,
    /// The name it was sent with.
    pub name: String,
    /// What it is, in the library's words.
    pub description: String,
    /// Its media type.
    pub media_type: String,
    /// Its bytes in the storage.
    pub object: ObjectInfo,
    /// The login of who attached it, while the account exists.
    pub added_by: Option<String>,
    /// When, in seconds.
    pub added_at: i64,
}

/// The register of the documents, without their bytes.
pub trait PurchaseFileRegister {
    /// The documents of `owner`, in the order they were attached; none for an unknown one.
    ///
    /// # Errors
    /// [`PurchaseFilesError::Unavailable`] when storage fails.
    fn files_of(&self, owner: FileOwner) -> Result<Vec<PurchaseFile>, PurchaseFilesError>;

    /// Applies `command` as `actor`, waiting for the writer; the switch from Koha has none.
    ///
    /// # Errors
    /// [`PurchaseFilesError`] when it is refused or storage fails.
    fn change_files(
        &self,
        actor: Option<StaffId>,
        command: PurchaseFileCommand,
    ) -> Result<(), PurchaseFilesError>;
}

/// A document sent by a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentDocument {
    /// The name the browser sent.
    pub name: String,
    /// What it is, as typed.
    pub description: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// The documents of the purchases, with their bytes.
pub trait PurchaseFiles: Send + Sync {
    /// The documents of `owner`, in the order they were attached.
    ///
    /// # Errors
    /// [`PurchaseFilesError::Unavailable`] when storage fails.
    fn files(&self, owner: FileOwner) -> Result<Vec<PurchaseFile>, PurchaseFilesError>;

    /// Attaches `document` to `owner` (items 2 to 4), at `now` in seconds.
    ///
    /// # Errors
    /// [`PurchaseFilesError`] when it is refused, there is no room or storage fails.
    fn attach(
        &self,
        actor: StaffId,
        owner: FileOwner,
        document: SentDocument,
        now: i64,
    ) -> Result<(), PurchaseFilesError>;

    /// Takes document `id` out of `owner` (item 6).
    ///
    /// # Errors
    /// [`PurchaseFilesError`] when it is refused or storage fails.
    fn detach(
        &self,
        actor: StaffId,
        owner: FileOwner,
        id: PurchaseFileId,
    ) -> Result<(), PurchaseFilesError>;

    /// Document `id` of `owner` with its verified bytes (item 5).
    ///
    /// # Errors
    /// [`PurchaseFileRefusal::Unknown`] when `owner` has no such document,
    /// [`PurchaseFilesError::Damaged`] when its bytes are missing or changed.
    fn open(
        &self,
        owner: FileOwner,
        id: PurchaseFileId,
    ) -> Result<(PurchaseFile, Vec<u8>), PurchaseFilesError>;
}

/// The register and the storage of one library, together.
pub struct KeptPurchaseFiles<R, O> {
    register: Arc<R>,
    objects: O,
    /// One document is kept at a time: the storage refuses a second one meanwhile.
    keeping: Mutex<()>,
}

impl<R: PurchaseFileRegister, O: ObjectStore> KeptPurchaseFiles<R, O> {
    /// The documents of `register`, with their bytes in `objects`.
    pub const fn new(register: Arc<R>, objects: O) -> Self {
        Self {
            register,
            objects,
            keeping: Mutex::new(()),
        }
    }

    /// Attaches a document that Koha kept, at `at` in seconds, by nobody. A file of a type
    /// not taken today comes too, because the paper is the library's: it is saved and never
    /// shown, like the others (item 13).
    ///
    /// # Errors
    /// [`PurchaseFilesError`] when it is refused, there is no room or storage fails.
    pub fn bring(
        &self,
        owner: FileOwner,
        document: SentDocument,
        at: i64,
    ) -> Result<(), PurchaseFilesError> {
        let name = document_name(&document.name);
        let media_type =
            DocumentType::read(&name, &document.bytes).map_or(OTHER_TYPE, |kind| kind.media_type);
        self.keep(None, owner, document, (name, media_type), at)
    }

    fn keep(
        &self,
        actor: Option<StaffId>,
        owner: FileOwner,
        document: SentDocument,
        (name, media_type): (String, &str),
        at: i64,
    ) -> Result<(), PurchaseFilesError> {
        fits(&document.bytes)?;
        let description = checked_description(&document.description)?;
        // Nothing is kept behind this lock, so one poisoned by a panic is as good as new.
        let _keeping = self.keeping.lock().unwrap_or_else(PoisonError::into_inner);
        // Held until the register names it, so that maintenance does not take the bytes.
        let installed = self
            .objects
            .install(&mut Cursor::new(document.bytes), None, at)?;
        let info = installed.info();
        self.register.change_files(
            actor,
            PurchaseFileCommand::Attach {
                owner,
                file: NewPurchaseFile {
                    name,
                    description,
                    media_type: media_type.to_owned(),
                    sha256: info.hash.0,
                    bytes: info.bytes,
                    at,
                },
            },
        )
    }
}

/// Refuses a file without bytes or with too many.
const fn fits(bytes: &[u8]) -> Result<(), PurchaseFileRefusal> {
    if bytes.is_empty() {
        Err(PurchaseFileRefusal::Empty)
    } else if bytes.len() > MAX_DOCUMENT_BYTES {
        Err(PurchaseFileRefusal::TooLarge)
    } else {
        Ok(())
    }
}

/// `text` without the spaces around it, when it fits in a description.
fn checked_description(text: &str) -> Result<String, PurchaseFileRefusal> {
    let text = text.trim();
    if text.chars().count() > MAX_DOCUMENT_TEXT || text.chars().any(char::is_control) {
        return Err(PurchaseFileRefusal::Description);
    }
    Ok(text.to_owned())
}

impl<R, O> PurchaseFiles for KeptPurchaseFiles<R, O>
where
    R: PurchaseFileRegister + Send + Sync,
    O: ObjectStore + Send + Sync,
{
    fn files(&self, owner: FileOwner) -> Result<Vec<PurchaseFile>, PurchaseFilesError> {
        self.register.files_of(owner)
    }

    fn attach(
        &self,
        actor: StaffId,
        owner: FileOwner,
        document: SentDocument,
        now: i64,
    ) -> Result<(), PurchaseFilesError> {
        fits(&document.bytes)?;
        fits(&document.bytes)?;
        let name = document_name(&document.name);
        let kind = DocumentType::read(&name, &document.bytes)?;
        self.keep(Some(actor), owner, document, (name, kind.media_type), now)
    }

    fn detach(
        &self,
        actor: StaffId,
        owner: FileOwner,
        id: PurchaseFileId,
    ) -> Result<(), PurchaseFilesError> {
        self.register
            .change_files(Some(actor), PurchaseFileCommand::Detach { owner, id })
    }

    fn open(
        &self,
        owner: FileOwner,
        id: PurchaseFileId,
    ) -> Result<(PurchaseFile, Vec<u8>), PurchaseFilesError> {
        let file = self
            .register
            .files_of(owner)?
            .into_iter()
            .find(|file| file.id == id)
            .ok_or(PurchaseFileRefusal::Unknown)?;
        let mut bytes = Vec::new();
        self.objects
            .open(file.object)?
            .read_to_end(&mut bytes)
            .map_err(|error| PurchaseFilesError::Unavailable(error.to_string()))?;
        Ok((file, bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_says_the_type_and_the_bytes_agree() {
        let kind =
            |name: &str, bytes: &[u8]| DocumentType::read(name, bytes).map(|kind| kind.media_type);
        assert_eq!(kind("nota.PDF", b"%PDF-1.7 ..."), Ok("application/pdf"));
        assert_eq!(
            kind("nota.xml", "<nfe>ação</nfe>".as_bytes()),
            Ok("application/xml")
        );
        // A text in an older encoding is a text too.
        assert_eq!(kind("nota.txt", b"a\xe7\xe3o"), Ok("text/plain"));
        for refused in [
            "page.html",
            "logo.svg",
            "setup.exe",
            "macro.docm",
            "nota",
            "pdf",
        ] {
            assert_eq!(
                kind(refused, b"%PDF-1.7"),
                Err(PurchaseFileRefusal::Type),
                "{refused}"
            );
        }
        assert_eq!(
            kind("nota.pdf", b"<html><script>"),
            Err(PurchaseFileRefusal::Content)
        );
        assert_eq!(
            kind("nota.txt", b"MZ\0\0"),
            Err(PurchaseFileRefusal::Content)
        );
    }

    #[test]
    fn a_name_loses_its_folders_and_what_would_disguise_it() {
        assert_eq!(document_name(r"C:\papers\nota.pdf"), "nota.pdf");
        assert_eq!(document_name("../../etc/nota.pdf"), "nota.pdf");
        assert_eq!(document_name("nota\u{202e}fdp.exe"), "notafdp.exe");
        assert_eq!(document_name("a\r\nb.pdf"), "ab.pdf");
        let long = format!("{}.pdf", "ç".repeat(300));
        let cut = document_name(&long);
        assert_eq!(cut.chars().count(), MAX_DOCUMENT_TEXT);
        assert_eq!(cut.rsplit_once('.').map(|(_, end)| end), Some("pdf"));
    }
}
