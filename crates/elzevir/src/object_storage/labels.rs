// SPDX-License-Identifier: GPL-3.0-or-later
//! A label beside each copy says which backup it is, so that a computer that never sent it
//! can find it. The name holds everything: listing the folder is enough, and nothing that
//! another program writes there is ever opened to know what it is.
use super::{
    CORRUPT, Operator, Path, Receipt, Sha256, Target, controlled, failure, operator, read_object,
    recovery_receipt, runtime, validate_digest, write_missing,
};
use elzevir_panel::BackupFormat;
use futures_util::TryStreamExt as _;
use opendal::ErrorKind;
use std::{collections::BTreeMap, time::Duration};

const PREFIX: &str = "elzevir-copy-v1.";
const TIME: &str = "%Y%m%dT%H%M%SZ";
/// How many of the newest copies a computer learns about at once.
const NEWEST: usize = 100;
pub(crate) const NONE: &str = "The folder has no backup that Elzevir can identify.";

/// One backup in the remote folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Label {
    pub(super) made: jiff::Timestamp,
    pub(super) id: String,
    pub(super) format: BackupFormat,
    pub(super) sha256: String,
}

impl Label {
    fn name(&self) -> String {
        let made = self.made.strftime(TIME);
        let format = match self.format {
            BackupFormat::Age => "age",
            BackupFormat::Zstandard => "zst",
        };
        format!("{PREFIX}{made}.{}.{format}.{}.txt", self.id, self.sha256)
    }

    fn parse(name: &str) -> Option<Self> {
        let mut parts = name.strip_prefix(PREFIX)?.strip_suffix(".txt")?.split('.');
        let made = jiff::civil::DateTime::strptime(TIME, parts.next()?)
            .ok()?
            .to_zoned(jiff::tz::TimeZone::UTC)
            .ok()?
            .timestamp();
        let id = parts.next()?;
        let format = match parts.next()? {
            "age" => BackupFormat::Age,
            "zst" => BackupFormat::Zstandard,
            _ => return None,
        };
        let sha256 = parts.next()?;
        if parts.next().is_some()
            || !crate::cloud::valid_id(id)
            || id.bytes().any(|byte| byte.is_ascii_uppercase())
            || validate_digest(sha256).is_err()
        {
            return None;
        }
        Some(Self {
            made,
            id: id.to_owned(),
            format,
            sha256: sha256.to_owned(),
        })
    }

    /// For a person who opens the folder by hand.
    fn text(&self) -> String {
        format!(
            "Elzevir backup {} of {}.\nIts data is in the files whose names start with\n{}\n",
            self.id,
            self.made.strftime("%F %R UTC"),
            self.sha256
        )
    }
}

/// Writes the label of a copy that is already there and verified.
pub(super) async fn write(op: &Operator, label: &Label) -> Result<(), String> {
    let (name, text) = (label.name(), label.text().into_bytes());
    write_missing(op, &name, text.clone()).await?;
    let mut stored = Vec::new();
    read_object(
        op,
        &name,
        1024,
        &mut stored,
        &mut <Sha256 as sha2::Digest>::new(),
    )
    .await?;
    if stored == text {
        Ok(())
    } else {
        Err(CORRUPT.into())
    }
}

/// The newest copies that the folder declares, one for each backup.
async fn list(op: &Operator) -> Result<Vec<Label>, String> {
    // Only a bucket finds the start of a name by itself. In the others the whole folder is
    // read, and the names decide.
    let from = if op.info().scheme() == "s3" {
        PREFIX
    } else {
        "/"
    };
    let listed = tokio::time::timeout(Duration::from_mins(2), async {
        let mut found = BTreeMap::new();
        let mut entries = op.lister_with(from).await?;
        while let Some(entry) = entries.try_next().await? {
            if let Some(label) = Label::parse(entry.name()) {
                found.insert((label.made, label.id.clone()), label);
                if found.len() > NEWEST {
                    found.pop_first();
                }
            }
        }
        Ok::<_, opendal::Error>(found)
    })
    .await
    .map_err(|_| super::INTERRUPTED)?;
    match listed {
        Ok(found) => Ok(found.into_values().rev().collect()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(failure(&error)),
    }
}

/// Learns from the folder in use which backups it has, and keeps a receipt of each one that
/// this computer did not know. A receipt that is already here is never replaced.
pub(super) fn find(
    dir: &Path,
    t: &Target,
    progress: Option<&crate::process_runner::Progress>,
) -> Result<Vec<Label>, String> {
    let mut found = Vec::new();
    runtime()?.block_on(controlled(
        async {
            found = list(&operator(dir, t)?).await?;
            Ok(())
        },
        progress,
    ))?;
    let binding = t.binding();
    for label in &found {
        if recovery_receipt(dir, &label.id, &binding).is_err() {
            Receipt {
                format: label.format,
                binding: binding.clone(),
                sha256: label.sha256.clone(),
                made: Some(label.made),
                labelled: true,
            }
            .save(dir, &label.id)?;
        }
    }
    if found.is_empty() {
        return Err(NONE.into());
    }
    Ok(found)
}

/// Writes the labels of the copies that an earlier version sent to this folder without one.
pub(super) async fn complete(op: &Operator, dir: &Path, binding: &str) -> Result<(), String> {
    for (made, id) in super::receipts(dir, binding) {
        let mut receipt = recovery_receipt(dir, &id, binding)?;
        if receipt.labelled {
            continue;
        }
        let label = Label {
            made,
            id,
            format: receipt.format,
            sha256: receipt.sha256.clone(),
        };
        write(op, &label).await?;
        receipt.labelled = true;
        receipt.made = Some(made);
        receipt.save(dir, &label.id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(day: i8, id: char) -> Label {
        Label {
            made: jiff::civil::date(2026, 12, day)
                .at(10, 15, 0, 0)
                .to_zoned(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp(),
            id: id.to_string().repeat(32),
            format: BackupFormat::Zstandard,
            sha256: "0a".repeat(32),
        }
    }

    #[test]
    fn a_name_says_everything_and_nothing_else_is_taken_for_a_label() {
        let label = label(22, 'a');
        let name = label.name();
        assert!(name.starts_with("elzevir-copy-v1.20261222T101500Z.aaaa"));
        assert_eq!(Label::parse(&name).unwrap(), label);
        for other in [
            name.replace("20261222", "20261322"),
            name.replace(".zst.", ".exe."),
            name.replace(&label.id, "../escaped"),
            name.replace(&label.id, &"A".repeat(32)),
            name.replace(&label.sha256, "0a"),
            name.replace(".txt", ".more.txt"),
            name.replace("v1", "v2"),
            label.sha256.clone(),
            String::new(),
        ] {
            assert!(Label::parse(&other).is_none(), "{other}");
        }
    }

    #[tokio::test]
    async fn only_the_newest_labels_are_listed_newest_first() {
        let op = Operator::new(opendal::services::Memory::default()).unwrap();
        assert!(list(&op).await.unwrap().is_empty());
        let (old, new) = (label(21, 'a'), label(22, 'b'));
        for label in [&new, &old, &new] {
            write(&op, label).await.unwrap();
        }
        op.write(&new.sha256, "data").await.unwrap();
        op.write("elzevir-copy-v1.notes.txt", "of a person")
            .await
            .unwrap();
        assert_eq!(list(&op).await.unwrap(), [new.clone(), old]);
        for index in 0..NEWEST {
            let label = Label {
                id: format!("{index:032x}"),
                ..label(23, 'c')
            };
            write(&op, &label).await.unwrap();
        }
        let listed = list(&op).await.unwrap();
        assert_eq!(listed.len(), NEWEST);
        assert!(!listed.contains(&new));
    }

    #[tokio::test]
    async fn a_label_changed_by_someone_else_is_not_confirmed() {
        let op = Operator::new(opendal::services::Memory::default()).unwrap();
        let label = label(22, 'a');
        op.write(&label.name(), "other").await.unwrap();
        assert_eq!(write(&op, &label).await.unwrap_err(), CORRUPT);
    }

    #[tokio::test]
    async fn copies_sent_by_an_earlier_version_gain_a_label_once() {
        let dir = tempfile::tempdir().unwrap();
        let op = Operator::new(opendal::services::Memory::default()).unwrap();
        let id = "a".repeat(32);
        let old = format!(
            r#"{{"format":"zstandard","binding":"b","sha256":"{}"}}"#,
            "0a".repeat(32)
        );
        std::fs::write(dir.path().join(format!("webdav-copy-{id}.json")), old).unwrap();
        complete(&op, dir.path(), "another").await.unwrap();
        assert!(list(&op).await.unwrap().is_empty());
        for _ in 0..2 {
            complete(&op, dir.path(), "b").await.unwrap();
            assert_eq!(list(&op).await.unwrap().len(), 1);
        }
        assert!(recovery_receipt(dir.path(), &id, "b").unwrap().labelled);
    }

    #[tokio::test]
    async fn a_webdav_folder_lists_its_labels_among_other_files() {
        use axum::{Router, http::Method, routing::any};
        let label = label(22, 'a');
        let entry = |href: &str, kind: &str| {
            format!(
                "<response><href>{href}</href><propstat><prop>\
                 <getlastmodified>Tue, 22 Dec 2026 10:15:00 GMT</getlastmodified><resourcetype>{kind}</resourcetype>\
                 <getcontentlength>9</getcontentlength></prop><status>HTTP/1.1 200 OK</status>\
                 </propstat></response>"
            )
        };
        let xml = format!(
            r#"<multistatus xmlns="DAV:">{}{}{}{}</multistatus>"#,
            entry("/dav/", "<collection/>"),
            entry(&format!("/dav/{}", label.sha256), ""),
            entry(&format!("/dav/{}", label.name()), ""),
            entry("/dav/A%20person.txt", "")
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/dav", listener.local_addr().unwrap());
        let answer = any(move |method: Method, headers: axum::http::HeaderMap| {
            let xml = xml.clone();
            async move {
                assert_eq!(method.as_str(), "PROPFIND");
                assert_eq!(headers.get("depth").unwrap(), "1");
                (super::super::StatusCode::MULTI_STATUS, xml)
            }
        });
        let service = Router::new()
            .route("/dav/", answer.clone())
            .route("/dav", answer);
        let server = tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
        drop(rustls::crypto::ring::default_provider().install_default());
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let op = Operator::new(opendal::services::Webdav::default().endpoint(&endpoint)).unwrap();
        let transport =
            opendal::HttpTransporter::new(super::super::WebdavTransport(super::super::Paced::new(
                opendal_http_transport_reqwest::ReqwestTransport::new(client),
            )));
        let op = op
            .clone()
            .with_context(op.context().with_http_transport(transport));
        assert_eq!(list(&op).await.unwrap(), [label]);
        server.abort();
    }
}
