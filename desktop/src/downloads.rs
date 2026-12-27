// SPDX-License-Identifier: GPL-3.0-or-later
//! Files the window saved for the web view. The bar may open one of them, or
//! its folder, by number: never a path that a page names.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::Url;

/// Finished downloads the bar can still open.
const KEPT: usize = 20;

/// Downloads that have not finished yet, kept against a page that starts
/// many and never finishes them.
const PENDING: usize = 64;

/// A finished download, as the bar shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Saved {
    /// The number the bar passes back to open the file.
    pub(crate) id: u64,
    /// The file name, without its folder.
    pub(crate) name: String,
}

/// Where each download went.
#[derive(Debug, Default)]
pub(crate) struct Downloads {
    pending: HashMap<Url, PathBuf>,
    saved: VecDeque<(u64, PathBuf)>,
    next: u64,
}

impl Downloads {
    /// Remembers where a download from `url` is going, because macOS reports
    /// no path when it finishes.
    pub(crate) fn start(&mut self, url: Url, destination: PathBuf) {
        if self.pending.len() >= PENDING {
            self.pending.clear();
        }
        self.pending.insert(url, destination);
    }

    /// Records a finished download and names it for the bar.
    pub(crate) fn finish(&mut self, url: &Url, reported: Option<PathBuf>) -> Option<Saved> {
        let expected = self.pending.remove(url);
        self.keep(reported.or(expected)?)
    }

    /// Keeps a file that the window saved, and names it for the bar.
    pub(crate) fn keep(&mut self, path: PathBuf) -> Option<Saved> {
        let name = path.file_name()?.to_string_lossy().into_owned();
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        if self.saved.len() >= KEPT {
            self.saved.pop_front();
        }
        self.saved.push_back((id, path));
        Some(Saved { id, name })
    }

    /// Forgets a download that failed.
    pub(crate) fn fail(&mut self, url: &Url) {
        self.pending.remove(url);
    }

    /// The file saved under `id`, while the bar may still open it.
    pub(crate) fn file(&self, id: u64) -> Option<&Path> {
        self.saved
            .iter()
            .find(|(saved, _)| *saved == id)
            .map(|(_, path)| path.as_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn a_finished_download_is_named_and_opened_by_number_only() {
        let mut downloads = Downloads::default();
        let source = url("http://127.0.0.1:7390/equipe/leitores/carteirinhas");
        downloads.start(
            source.clone(),
            PathBuf::from("/home/ana/Downloads/carteirinhas.pdf"),
        );
        let saved = downloads
            .finish(
                &source,
                Some(PathBuf::from("/home/ana/Downloads/carteirinhas (1).pdf")),
            )
            .unwrap();
        assert_eq!(saved.name, "carteirinhas (1).pdf");
        assert_eq!(
            downloads.file(saved.id),
            Some(Path::new("/home/ana/Downloads/carteirinhas (1).pdf"))
        );
        assert_eq!(downloads.file(saved.id + 1), None);
    }

    #[test]
    fn without_a_reported_path_the_chosen_destination_is_used() {
        let mut downloads = Downloads::default();
        let source = url("http://127.0.0.1:7390/equipe/exportar.mrc");
        downloads.start(
            source.clone(),
            PathBuf::from("/Users/ana/Downloads/exportar.mrc"),
        );
        let saved = downloads.finish(&source, None).unwrap();
        assert_eq!(saved.name, "exportar.mrc");
        assert!(downloads.finish(&source, None).is_none());
    }

    #[test]
    fn failed_and_old_downloads_are_forgotten() {
        let mut downloads = Downloads::default();
        let failed = url("http://127.0.0.1:7390/a");
        downloads.start(failed.clone(), PathBuf::from("/tmp/a"));
        downloads.fail(&failed);
        assert!(downloads.finish(&failed, None).is_none());
        let first = downloads
            .finish(&failed, Some(PathBuf::from("/tmp/first")))
            .unwrap();
        for index in 0..KEPT {
            downloads.finish(&failed, Some(PathBuf::from(format!("/tmp/{index}"))));
        }
        assert_eq!(downloads.file(first.id), None);
    }
}
