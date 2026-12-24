// SPDX-License-Identifier: GPL-3.0-or-later
//! The whole of a report as a file (docs/specs/operations/reports.md, "Report files").

use std::io::{self, BufWriter, Read, Seek, SeekFrom};
use std::ops::ControlFlow;
use std::sync::Arc;

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::compiler::{Filled, Given};
use elzevir_app::reports::definition::Checked;
use elzevir_app::reports::file::{FileCell, FileError, FileFormat, ReportFile};
use elzevir_app::reports::kept::Content;
use elzevir_app::reports::run::{Heads, Piece, RunError, Totals};
use elzevir_app::reports::sql::{self, SqlError};
use elzevir_app::reports::studio::{Cell, Download};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{CsvOptions, I18n, url_encode};
use tokio::sync::OwnedSemaphorePermit;

use super::super::lines::{Heading, View, headings};
use super::{Refused, Running, Runs, Stopped, Typed, values};
use crate::AppState;

/// Lines written between two looks at whether someone still waits for the file.
const LOOK: usize = 256;

/// Characters of a file name taken from the title, well within what every system holds.
const NAME: usize = 100;

/// How a CSV file is to be written, as the form says or as it starts.
pub(in crate::report_studio) fn csv_options(t: &I18n, typed: &Typed) -> CsvOptions {
    let ticked = |name| values(typed, name).next().is_some();
    // The result form always sends its size, so an unticked box is told from one never seen.
    if ticked("size") {
        return CsvOptions {
            semicolon: ticked("csv_semicolon"),
            bom: ticked("csv_bom"),
        };
    }
    first_csv(t)
}

/// How a CSV file is written until somebody says otherwise.
pub(in crate::report_studio) fn first_csv(t: &I18n) -> CsvOptions {
    CsvOptions {
        // Where the comma is the decimal mark, Excel takes the semicolon between cells.
        semicolon: t.get("money-decimal-separator") == ",",
        bom: true,
    }
}

/// The kind of file one of the buttons asks for.
#[derive(Clone, Copy)]
pub(in crate::report_studio) struct Format {
    /// How the history of runs calls it.
    pub(in crate::report_studio) noted: Download,
    written: FileFormat,
    media_type: &'static str,
    ending: &'static str,
}

impl Format {
    pub(in crate::report_studio) fn named(name: &str, csv: &CsvOptions) -> Option<Self> {
        let (written, noted, media_type, ending) = match name {
            "csv" => (
                FileFormat::Delimited {
                    separator: if csv.semicolon { ';' } else { ',' },
                    bom: csv.bom,
                },
                Download::Csv,
                "text/csv; charset=utf-8",
                "csv",
            ),
            "tsv" => (
                FileFormat::Delimited {
                    separator: '\t',
                    bom: false,
                },
                Download::Tsv,
                "text/tab-separated-values; charset=utf-8",
                "tsv",
            ),
            "json" => (FileFormat::Json, Download::Json, "application/json", "json"),
            "ods" => (
                FileFormat::Ods,
                Download::Ods,
                "application/vnd.oasis.opendocument.spreadsheet",
                "ods",
            ),
            "xlsx" => (
                FileFormat::Xlsx,
                Download::Xlsx,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                "xlsx",
            ),
            _ => return None,
        };
        Some(Self {
            noted,
            written,
            media_type,
            ending,
        })
    }
}

/// Why there is no file.
pub(in crate::report_studio) enum Failed {
    Run(Stopped),
    File(FileError),
    /// Nobody waits for it any more.
    Left,
    /// The account may not download reports.
    NotAllowed,
}

/// A file that was not made, of this kind.
pub(in crate::report_studio) struct NoFile {
    pub(in crate::report_studio) failed: Failed,
    ending: &'static str,
}

impl NoFile {
    pub(in crate::report_studio) fn words(&self, t: &I18n) -> Refused {
        explain(t, &self.failed, self.ending)
    }
}

impl From<Stopped> for Failed {
    fn from(stopped: Stopped) -> Self {
        Self::Run(stopped)
    }
}

impl From<FileError> for Failed {
    fn from(error: FileError) -> Self {
        Self::File(error)
    }
}

impl From<io::Error> for Failed {
    fn from(error: io::Error) -> Self {
        Self::File(error.into())
    }
}

impl Running {
    /// Reads the whole report into a temporary file and hands that over, with the names of the
    /// personal fields in it.
    pub(in crate::report_studio) async fn download(
        &self,
        state: &AppState,
        answers: Vec<Vec<Given>>,
        view: View,
        format: Format,
    ) -> Result<(Response, Vec<&'static str>), NoFile> {
        let failed = |failed| NoFile {
            failed,
            ending: format.ending,
        };
        if !self.can_export {
            return Err(failed(Failed::NotAllowed));
        }
        let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
            return Err(failed(Stopped::Busy.into()));
        };
        let report = self.sorted(view).1;
        // Dropping this request closes the channel, which stops the read.
        let (waited_for, _request) = tokio::sync::oneshot::channel::<()>();
        let job = Job {
            state: state.clone(),
            opened: (Arc::clone(&self.reader), self.operator),
            title: self.name.clone(),
            report,
            answers,
            format: format.written,
        };
        let written = tokio::task::spawn_blocking(move || {
            job.write(|| !waited_for.is_closed())
                .map(|written| (written, slot))
        })
        .await;
        let ((file, personal), slot) = match written {
            Ok(Ok(written)) => written,
            Ok(Err(why)) => return Err(failed(why)),
            Err(_) => return Err(failed(Stopped::Failed.into())),
        };
        Ok((sent(file, &self.name, format, slot), personal))
    }
}

/// The file a kept result is, under the title it had.
pub(super) async fn of_kept(
    state: &AppState,
    report: &Checked,
    content: Content,
    format: Format,
    slot: OwnedSemaphorePermit,
) -> Result<Response, Refused> {
    let t = &state.inner.i18n;
    let columns = headings(t, report, content.heads);
    let title = content.name;
    let (words, name) = (state.clone(), title.clone());
    let written = tokio::task::spawn_blocking(move || {
        let t = &words.inner.i18n;
        let mut file = begin(tempfile::tempfile()?, format.written, &title, &columns)?;
        for line in content.lines {
            file.line(&cells(t, &columns, line))?;
        }
        Ok((finished(t, &columns, file, content.totals)?, slot))
    })
    .await;
    let written = written.unwrap_or_else(|_| Err(Stopped::Failed.into()));
    let (file, slot) = written.map_err(|failed| explain(t, &failed, format.ending))?;
    Ok(sent(file, &name, format, slot))
}

/// The answer that carries the file. The slot is free once it left.
fn sent(
    (file, bytes): (std::fs::File, u64),
    title: &str,
    format: Format,
    slot: OwnedSemaphorePermit,
) -> Response {
    let reader: Box<dyn Read + Send> = Box::new(file);
    let name = url_encode(&format!("{}.{}", file_name(title), format.ending));
    let response = (
        [
            (header::CONTENT_TYPE, format.media_type.to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename*=UTF-8''{name}"),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
            (header::CONTENT_LENGTH, bytes.to_string()),
        ],
        crate::repository::stream(reader.take(bytes), slot),
    );
    response.into_response()
}

type Sheet = ReportFile<BufWriter<std::fs::File>>;

/// A whole result as a file, in memory: a kept result has a limit of bytes.
pub(super) fn in_memory(
    t: &I18n,
    report: &Checked,
    title: &str,
    format: FileFormat,
    (heads, lines, totals): (Heads, Vec<Vec<Option<Cell>>>, Option<Totals>),
) -> Result<Vec<u8>, FileError> {
    let columns = headings(t, report, heads);
    let names: Vec<_> = columns.iter().map(|column| column.text.clone()).collect();
    let out = io::Cursor::new(Vec::new());
    let mut file = ReportFile::new(out, format, title, &names)?;
    for line in lines {
        file.line(&cells(t, &columns, line))?;
    }
    if let Some(totals) = totals {
        // JSON has them apart, with no words.
        let words = match format {
            FileFormat::Json => String::new(),
            _ => t.get("studio-run-totals"),
        };
        file.totals(&words, cells(t, &columns, totals))?;
    }
    Ok(file.finish()?.0.into_inner())
}

fn begin(
    out: std::fs::File,
    format: FileFormat,
    title: &str,
    columns: &[Heading],
) -> Result<Sheet, FileError> {
    let names: Vec<_> = columns.iter().map(|column| column.text.clone()).collect();
    ReportFile::new(BufWriter::new(out), format, title, &names)
}

/// The file with its totals, ready to be read from its start, and its bytes.
fn finished(
    t: &I18n,
    columns: &[Heading],
    mut file: Sheet,
    totals: Option<Totals>,
) -> Result<(std::fs::File, u64), Failed> {
    if let Some(totals) = totals {
        file.totals(&t.get("studio-run-totals"), cells(t, columns, totals))?;
    }
    let (out, _) = file.finish()?;
    let mut file = out.into_inner().map_err(io::IntoInnerError::into_error)?;
    let bytes = file.seek(SeekFrom::End(0))?;
    file.rewind()?;
    Ok((file, bytes))
}

/// All it takes to write the file, away from the request.
struct Job {
    state: AppState,
    opened: (
        Arc<dyn elzevir_app::reports::ReportReader>,
        elzevir_app::staff::StaffId,
    ),
    title: String,
    report: Runs,
    answers: Vec<Vec<Given>>,
    format: FileFormat,
}

type Written = ((std::fs::File, u64), Vec<&'static str>);

impl Job {
    /// The file with its bytes, and the names of the personal fields in it.
    fn write(self, wanted: impl Fn() -> bool) -> Result<Written, Failed> {
        let t = &self.state.inner.i18n;
        let mut out = Some(tempfile::tempfile()?);
        // Its columns are known once the report is read.
        let mut file = None;
        let mut stopped = None;
        let mut lines = 0_usize;
        let mut write = |piece| -> Result<(), Failed> {
            match piece {
                Piece::Heads(heads) => {
                    let columns = self.report.headings(t, heads);
                    if let Some(out) = out.take() {
                        let new = begin(out, self.format, &self.title, &columns)?;
                        file = Some((columns, new));
                    }
                }
                Piece::Line(line) => {
                    if lines.is_multiple_of(LOOK) && !wanted() {
                        return Err(Failed::Left);
                    }
                    lines += 1;
                    if let Some((columns, file)) = &mut file {
                        file.line(&cells(t, columns, line))?;
                    }
                }
            }
            Ok(())
        };
        let mut visit = |piece| match write(piece) {
            Ok(()) => ControlFlow::Continue(()),
            Err(failed) => {
                stopped = Some(failed);
                ControlFlow::Break(())
            }
        };
        let (reader, operator) = &self.opened;
        let today = crate::patrons::today(&self.state);
        let funds = self.state.inner.config.fund_values;
        let visited = match &self.report {
            Runs::Blocks(report) => {
                let filled = Filled {
                    report,
                    answers: &self.answers,
                    today,
                    funds,
                };
                (reader.visit_report(*operator, filled, &mut visit)).map_err(Stopped::Blocks)
            }
            Runs::Sql(query) => {
                let filled = sql::Filled {
                    query,
                    answers: &self.answers,
                    today,
                    funds,
                };
                (reader.visit_sql(*operator, filled, &mut visit)).map_err(Stopped::Sql)
            }
        }?;
        if let Some(stopped) = stopped {
            return Err(stopped);
        }
        let Some((columns, file)) = file else {
            return Err(io::Error::other("the report was read without its columns").into());
        };
        let file = finished(t, &columns, file, visited.totals)?;
        Ok((file, visited.personal))
    }
}

/// The cells of a line as the file holds them.
fn cells(t: &I18n, columns: &[Heading], line: Vec<Option<Cell>>) -> Vec<FileCell> {
    (columns.iter().zip(line))
        .map(|(column, cell)| column.file_cell(t, cell))
        .collect()
}

/// The title as a file name every system takes.
pub(super) fn file_name(title: &str) -> String {
    let name: String = title
        .chars()
        .take(NAME)
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    // A leading dot hides a file, and Windows drops a dot or a space at the end.
    name.trim_matches(['.', ' ']).to_owned()
}

pub(super) fn not_allowed(t: &I18n) -> String {
    let permission = format!("staff-permission-{}", Permission::ReportExport.as_str());
    t.get_with("studio-file-not-allowed", "permission", &t.get(&permission))
}

fn explain(t: &I18n, failed: &Failed, ending: &str) -> (StatusCode, String) {
    let format = ending.to_uppercase();
    // Both limits are those of the format itself, so the words hold them.
    let limit = |key: &str| t.get_with(key, "format", &format);
    let too_much = StatusCode::UNPROCESSABLE_ENTITY;
    match failed {
        Failed::NotAllowed
        | Failed::Run(Stopped::Blocks(RunError::NotAllowed) | Stopped::Sql(SqlError::NotAllowed)) => {
            (StatusCode::FORBIDDEN, not_allowed(t))
        }
        Failed::Run(stopped) => stopped.words(t),
        Failed::File(FileError::TooManyLines) => (too_much, limit("studio-file-rows")),
        Failed::File(FileError::TooLongCell) => (too_much, limit("studio-file-cell")),
        Failed::File(FileError::TooLarge) => (too_much, t.get("studio-file-size")),
        // Nobody reads the answer to a request that was dropped.
        Failed::File(FileError::Io(_)) | Failed::Left => {
            (StatusCode::SERVICE_UNAVAILABLE, t.get("studio-file-failed"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn a_title_becomes_a_name_every_system_takes() {
        assert_eq!(
            file_name("Acervo 2026: preços/unidade?"),
            "Acervo 2026- preços-unidade-"
        );
        assert_eq!(file_name(" ..perdidos. "), "perdidos");
        assert_eq!(file_name(&"é".repeat(300)).chars().count(), 100);
    }
}
