// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeps what an author sends: the words in the register, the bytes in the store of objects
//! (docs/specs/repository/academic-output.md, item 17).

use std::io::{Read, Seek};
use std::sync::{Arc, Mutex, PoisonError};

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;

use super::review::{
    Decision, Received, ReceivedWork, ReviewAction, ReviewCommand, ReviewError, ReviewRefusal,
    SubmissionReview,
};
use super::{
    AuthorStanding, FileRefusal, NewSentFile, SendRules, SentFile, SentRole, Submission,
    SubmissionAction, SubmissionCommand, SubmissionError, SubmissionFileId, SubmissionId,
    SubmissionRefusal, SubmissionRegister,
};
use crate::purchase_files::{DocumentType, PurchaseFileRefusal, document_name};
use crate::repository::{InstalledObject as _, ObjectStore, Operator, RepositoryError};

/// How many of the first bytes tell what a file is.
const HEAD: usize = 4096;

/// The types taken beside the PDF: what a student writes with, pictures, tables and a
/// package of files. None of them is one a browser runs.
const TAKEN: [&str; 14] = [
    "pdf", "png", "jpg", "jpeg", "tif", "tiff", "docx", "xlsx", "odt", "ods", "csv", "txt", "xml",
    "zip",
];

/// A file while it arrives, somewhere it can be read again.
pub trait Spooled: Read + Seek + Send {}

impl<T: Read + Seek + Send> Spooled for T {}

/// Port: where a file waits while it arrives, so that a slow sender keeps nobody else from
/// the store of objects.
pub trait Spool: Send + Sync {
    /// Takes `source` whole, up to `most` bytes, and gives it back at its start with its
    /// size.
    ///
    /// # Errors
    /// `TooLarge` past `most`, `InsufficientSpace`, or `Unavailable` when it does not arrive.
    fn take(
        &self,
        source: &mut dyn Read,
        most: u64,
    ) -> Result<(Box<dyn Spooled>, u64), RepositoryError>;
}

/// A file as it arrives.
pub struct SentUpload<'a> {
    /// What it is.
    pub role: SentRole,
    /// The name it came with.
    pub name: &'a str,
    /// Its bytes.
    pub source: &'a mut dyn Read,
}

/// A file with its bytes.
pub type OpenedFile = (SentFile, Box<dyn Read + Send>);

/// Port: what an author does on the OPAC.
pub trait SubmissionDesk: SubmissionRegister + SubmissionReview {
    /// Keeps `upload` in the work `id` of `patron`, at `now`.
    ///
    /// # Errors
    /// Why the file or the change was refused, or that it could not be kept.
    fn attach(
        &self,
        patron: PatronId,
        id: SubmissionId,
        upload: SentUpload<'_>,
        rules: &SendRules,
        now: &Zoned,
    ) -> Result<(), SubmissionError>;

    /// The file `file` of the work `id` of `patron`, with its bytes.
    ///
    /// # Errors
    /// [`SubmissionRefusal::Unknown`] when it is not theirs, or that the bytes are missing or
    /// damaged.
    fn open(
        &self,
        patron: PatronId,
        id: SubmissionId,
        file: SubmissionFileId,
    ) -> Result<OpenedFile, SubmissionError>;

    /// The file of a work that was sent, for who decides, which is on record as opening the
    /// work. `None` when there is no such file.
    ///
    /// # Errors
    /// [`ReviewError::Unavailable`], also when the bytes are missing or damaged.
    fn open_received_file(
        &self,
        actor: Operator,
        file: (SubmissionId, SubmissionFileId),
        now: &Zoned,
    ) -> Result<Option<OpenedFile>, ReviewError>;
}

/// The register, the bytes and the place where they wait.
pub struct KeptSubmissions<R, O, S> {
    register: Arc<R>,
    objects: O,
    spool: S,
    /// One file enters the store at a time.
    keeping: Mutex<()>,
}

impl<R, O, S> KeptSubmissions<R, O, S> {
    /// Over the ports of one library.
    pub const fn new(register: Arc<R>, objects: O, spool: S) -> Self {
        Self {
            register,
            objects,
            spool,
            keeping: Mutex::new(()),
        }
    }
}

/// The media type of a file named `name` that starts with `head`.
fn media_type(
    role: SentRole,
    name: &str,
    head: &[u8],
    only_pdf: bool,
) -> Result<&'static str, FileRefusal> {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    if role == SentRole::Main && only_pdf && extension != "pdf" {
        return Err(FileRefusal::OnlyPdf);
    }
    if !TAKEN.contains(&&*extension) {
        return Err(FileRefusal::Type);
    }
    if extension == "zip" {
        return if head.starts_with(b"PK\x03\x04") {
            Ok("application/zip")
        } else {
            Err(FileRefusal::Content)
        };
    }
    DocumentType::read(name, head)
        .map(|kind| kind.media_type)
        .map_err(|refusal| match refusal {
            PurchaseFileRefusal::Content => FileRefusal::Content,
            _ => FileRefusal::Type,
        })
}

/// The first bytes of `file`, which goes back to its start.
fn head_of(file: &mut dyn Spooled) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::with_capacity(HEAD);
    file.take(HEAD as u64).read_to_end(&mut head)?;
    file.rewind()?;
    Ok(head)
}

impl<R, O, S> SubmissionRegister for KeptSubmissions<R, O, S>
where
    R: SubmissionRegister,
    O: Send + Sync,
    S: Send + Sync,
{
    fn standing(
        &self,
        patron: PatronId,
        today: jiff::civil::Date,
    ) -> Result<Option<AuthorStanding>, SubmissionError> {
        self.register.standing(patron, today)
    }

    fn own_works(&self, patron: PatronId) -> Result<Vec<Submission>, SubmissionError> {
        self.register.own_works(patron)
    }

    fn own_work(
        &self,
        patron: PatronId,
        id: SubmissionId,
    ) -> Result<Option<Submission>, SubmissionError> {
        self.register.own_work(patron, id)
    }

    fn change_works(&self, command: SubmissionCommand) -> Result<SubmissionId, SubmissionError> {
        self.register.change_works(command)
    }
}

impl<R, O, S> SubmissionDesk for KeptSubmissions<R, O, S>
where
    R: SubmissionRegister + SubmissionReview,
    O: ObjectStore + Send + Sync,
    S: Spool,
{
    fn attach(
        &self,
        patron: PatronId,
        id: SubmissionId,
        upload: SentUpload<'_>,
        rules: &SendRules,
        now: &Zoned,
    ) -> Result<(), SubmissionError> {
        // Asked before a byte is read; the writer asks again.
        let work = self
            .register
            .own_work(patron, id)?
            .ok_or(SubmissionRefusal::Unknown)?;
        if !work.state.may_change() {
            return Err(SubmissionRefusal::NotNow(work.state).into());
        }
        let name = document_name(upload.name);
        let limit = u64::from(rules.file_megabytes) * 1024 * 1024;
        let (mut file, bytes) =
            self.spool
                .take(upload.source, limit)
                .map_err(|error| match error {
                    RepositoryError::TooLarge => FileRefusal::TooLarge(rules.file_megabytes).into(),
                    other => SubmissionError::Kept(other),
                })?;
        if bytes == 0 {
            return Err(FileRefusal::Empty.into());
        }
        let unread = |_| SubmissionError::Kept(RepositoryError::Unavailable);
        let head = head_of(&mut *file).map_err(unread)?;
        let media_type = media_type(upload.role, &name, &head, rules.only_pdf)?;
        // Nothing is kept behind this lock, so one poisoned by a panic is as good as new.
        let _keeping = self.keeping.lock().unwrap_or_else(PoisonError::into_inner);
        // Held until the register names the bytes, so that maintenance does not take them.
        let installed = self
            .objects
            .install(&mut file, None, now.timestamp().as_second())
            .map_err(SubmissionError::Kept)?;
        self.register
            .change_works(SubmissionCommand {
                patron,
                action: SubmissionAction::Attach {
                    id,
                    file: NewSentFile {
                        role: upload.role,
                        name,
                        media_type,
                        object: installed.info(),
                    },
                },
                at: now.timestamp(),
                today: now.date(),
            })
            .map(drop)
    }

    fn open(
        &self,
        patron: PatronId,
        id: SubmissionId,
        file: SubmissionFileId,
    ) -> Result<OpenedFile, SubmissionError> {
        let file = self
            .register
            .own_work(patron, id)?
            .and_then(|work| work.files.into_iter().find(|one| one.id == file))
            .ok_or(SubmissionRefusal::Unknown)?;
        let bytes = self
            .objects
            .open(file.object)
            .map_err(SubmissionError::Kept)?;
        Ok((file, bytes))
    }

    fn open_received_file(
        &self,
        actor: Operator,
        (id, file): (SubmissionId, SubmissionFileId),
        now: &Zoned,
    ) -> Result<Option<OpenedFile>, ReviewError> {
        let found = self
            .register
            .open_received(actor, id, now)?
            .and_then(|work| work.submission.files.into_iter().find(|one| one.id == file));
        found
            .map(|file| {
                self.objects
                    .open(file.object)
                    .map(|bytes| (file, bytes))
                    .map_err(|error| ReviewError::Unavailable(error.code().to_owned()))
            })
            .transpose()
    }
}

impl<R, O, S> SubmissionReview for KeptSubmissions<R, O, S>
where
    R: SubmissionReview + SubmissionRegister,
    O: ObjectStore + Send + Sync,
    S: Send + Sync,
{
    fn received(&self, all: bool, page: u32) -> Result<Received, ReviewError> {
        self.register.received(all, page)
    }

    fn open_received(
        &self,
        actor: Operator,
        id: SubmissionId,
        now: &Zoned,
    ) -> Result<Option<ReceivedWork>, ReviewError> {
        self.register.open_received(actor, id, now)
    }

    fn decide(&self, command: ReviewCommand) -> Result<Option<InstanceId>, ReviewError> {
        if let ReviewAction::Approve(_) = command.action {
            // Nothing is published whose bytes are not there: each is read before the writer
            // takes the approval.
            let work = self
                .register
                .own_work(command.author, command.id)
                .map_err(|error| ReviewError::Unavailable(error.to_string()))?
                .ok_or(ReviewRefusal::Unknown)?;
            for file in &work.files {
                self.objects
                    .open(file.object)
                    .map_err(ReviewRefusal::Repository)?;
            }
        }
        self.register.decide(command)
    }

    fn decisions(
        &self,
        patron: PatronId,
        id: SubmissionId,
    ) -> Result<Vec<Decision>, SubmissionError> {
        self.register.decisions(patron, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_file_is_a_pdf_unless_the_library_takes_others() {
        let of = |role, name, head: &[u8], only_pdf| media_type(role, name, head, only_pdf);
        assert_eq!(
            of(SentRole::Main, "Tese.PDF", b"%PDF-1.7", true),
            Ok("application/pdf")
        );
        assert_eq!(
            of(SentRole::Main, "tese.docx", b"PK\x03\x04", true),
            Err(FileRefusal::OnlyPdf)
        );
        assert!(of(SentRole::Main, "tese.docx", b"PK\x03\x04", false).is_ok());
        assert!(of(SentRole::Supplement, "dados.csv", b"a;b", true).is_ok());
    }

    #[test]
    fn a_file_is_what_its_name_says() {
        let of = |name, head: &[u8]| media_type(SentRole::Supplement, name, head, true);
        assert_eq!(of("dados.zip", b"PK\x03\x04.."), Ok("application/zip"));
        assert_eq!(of("dados.zip", b"MZ"), Err(FileRefusal::Content));
        assert_eq!(of("tese.pdf", b"<html>"), Err(FileRefusal::Content));
        for name in ["pagina.html", "programa.exe", "desenho.svg", "sem-nome"] {
            assert_eq!(of(name, b"<svg>"), Err(FileRefusal::Type), "{name}");
        }
    }
}
