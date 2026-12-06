// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's public uploaded files for the switch: the `uploaded_files` rows that records link
//! to through `opac-retrieve-file.pl` become published deposits
//! (docs/specs/repository/deposit.md, item 28).

use std::collections::BTreeMap;
use std::path::PathBuf;

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{Statement, Value};

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};

/// A row of `uploaded_files` as the dump has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaUpload {
    /// `id`, Koha's key.
    pub id: u64,
    /// `hashvalue`, which `opac-retrieve-file.pl?id=` names.
    pub hash: String,
    /// `filename`, which Koha cleaned to letters, digits, `-` and `.`.
    pub filename: String,
    /// `dir`, the upload category's directory under `upload_path`.
    pub dir: String,
    /// `filesize`, when Koha recorded it.
    pub filesize: Option<u64>,
    /// `public = 1`: the OPAC serves it.
    pub public: bool,
    /// `permanent = 1`: kept under `upload_path`; otherwise under Koha's temporary
    /// directory, where Koha still serves it until a purge removes it.
    pub permanent: bool,
}

impl KohaUpload {
    /// Where Koha keeps the file under `upload_path` (or its temporary directory, for a
    /// temporary upload); `None` when `dir` or `filename` would leave that directory.
    ///
    /// Koha: `Koha::UploadedFile::full_path`.
    #[must_use]
    pub fn relative_path(&self) -> Option<PathBuf> {
        let name = format!("{}_{}", self.hash, self.filename);
        let safe = |part: &str| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.contains(['/', '\\', '\0'])
                && !part.chars().any(char::is_control)
        };
        (safe(&self.dir) && safe(&name)).then(|| PathBuf::from(&self.dir).join(name))
    }
}

/// Why a linked upload does not come (item 28).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UploadLeftover {
    /// `public` is not 1: `opac-retrieve-file.pl` refuses it.
    NotPublic,
    /// A temporary upload, and the switch was not given Koha's temporary directory.
    Temporary,
    /// No row of `uploaded_files` has the hash the address names.
    NoSuchUpload,
    /// `dir` or `filename` would leave the directory.
    UnsafePath,
    /// A permanent upload, and the switch was not given Koha's `upload_path`.
    NoDirectory,
    /// No file at its path.
    Missing,
    /// The file's size is not Koha's `filesize`.
    SizeDiffers,
    /// Larger than the repository takes.
    TooBig,
    /// The repository refused it.
    NotStored,
}

/// One file to bring, with the address that named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedUpload {
    /// The address in the Instance's statements, removed once the file is stored.
    pub address: String,
    /// Its row.
    pub upload: KohaUpload,
    /// Where it is under Koha's `upload_path`, or under its temporary directory when
    /// `upload.permanent` is false.
    pub path: PathBuf,
}

/// The files of one Instance, in record order: the first stored is the primary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedDeposit {
    /// The Instance.
    pub instance: InstanceId,
    /// Its files.
    pub files: Vec<PlannedUpload>,
}

/// What the switch brings, and what it leaves out before reading any file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UploadsPlan {
    /// One deposit per Instance, in Instance order.
    pub deposits: Vec<PlannedDeposit>,
    /// Links left out, by why.
    pub left: BTreeMap<UploadLeftover, usize>,
}

/// Reads `uploaded_files` into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables
        .get(&Table::UploadedFiles)
        .map_or(&[][..], Vec::as_slice);
    for row in rows {
        let (Some(id), Some(hash), Some(filename)) = (
            number(text(row, "id").as_deref()),
            text(row, "hashvalue"),
            text(row, "filename"),
        ) else {
            continue;
        };
        let flag = |column| text(row, column).as_deref() == Some("1");
        plan.uploads.push(KohaUpload {
            id,
            hash,
            filename,
            dir: text(row, "dir").unwrap_or_default(),
            filesize: text(row, "filesize").and_then(|size| size.parse().ok()),
            public: flag("public"),
            permanent: flag("permanent"),
        });
    }
}

/// The hash an address of `opac-retrieve-file.pl` names in its `id`; `None` for any other
/// address. The host is not compared: Koha writes its `OPACBaseURL`, which may have
/// changed.
#[must_use]
pub fn upload_hash(address: &str) -> Option<&str> {
    let address = address.trim();
    let address = address
        .split_once('#')
        .map_or(address, |(before, _)| before);
    let (path, query) = address.split_once('?')?;
    if !path.ends_with("/opac-retrieve-file.pl") {
        return None;
    }
    query
        .split(['&', ';'])
        .find_map(|pair| pair.strip_prefix("id="))
        .filter(|hash| {
            !hash.is_empty() && hash.len() <= 40 && hash.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

/// The addresses of `opac-retrieve-file.pl` among an Instance's statements, in order: its
/// `bf:electronicLocator`s and the locators of its `bf:SupplementaryContent`s.
#[must_use]
pub fn upload_addresses(statements: &[Statement]) -> Vec<String> {
    let mut addresses = Vec::new();
    for statement in statements {
        match (statement.property.as_str(), &statement.value) {
            ("electronicLocator", Value::Iri(address)) => addresses.push(address.clone()),
            ("supplementaryContent", Value::Resource(content)) => {
                addresses.extend(content.statements.iter().filter_map(|inner| {
                    match (inner.property.as_str(), &inner.value) {
                        ("electronicLocator", Value::Iri(address)) => Some(address.clone()),
                        _ => None,
                    }
                }));
            }
            _ => {}
        }
    }
    addresses.retain(|address| upload_hash(address).is_some());
    addresses
}

/// `statements` without the locators at `migrated`: a `bf:SupplementaryContent` goes with
/// its locator.
#[must_use]
pub fn without_addresses(statements: &[Statement], migrated: &[String]) -> Vec<Statement> {
    let gone = |address: &String| migrated.contains(address);
    statements
        .iter()
        .filter(
            |statement| match (statement.property.as_str(), &statement.value) {
                ("electronicLocator", Value::Iri(address)) => !gone(address),
                ("supplementaryContent", Value::Resource(content)) => {
                    !content.statements.iter().any(|inner| {
                        inner.property == "electronicLocator"
                            && matches!(&inner.value, Value::Iri(address) if gone(address))
                    })
                }
                _ => true,
            },
        )
        .cloned()
        .collect()
}

/// The media type of a file Koha kept, by its first bytes: PDF, PNG, JPEG, GIF and WebP;
/// anything else is `application/octet-stream`, as Koha serves it.
///
/// Koha: `Koha::UploadedFile::httpheaders`, which knows only `.pdf`.
#[must_use]
pub fn media_type(head: &[u8]) -> &'static str {
    if head.starts_with(b"%PDF-") {
        "application/pdf"
    } else if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if head.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        "image/gif"
    } else if head.len() >= 12 && head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        "application/octet-stream"
    }
}

impl KohaPlan {
    /// The uploads that `links` (each Instance's addresses of `opac-retrieve-file.pl`, in
    /// record order) name and that may come, and the links left out by their row. A hash
    /// with several rows takes the first by `id`, as `opac-retrieve-file.pl` takes the
    /// first row it finds.
    #[must_use]
    pub fn uploads_plan(&self, links: Vec<(InstanceId, Vec<String>)>) -> UploadsPlan {
        let mut by_hash: BTreeMap<&str, &KohaUpload> = BTreeMap::new();
        for upload in &self.uploads {
            by_hash
                .entry(upload.hash.as_str())
                .and_modify(|first| {
                    if upload.id < first.id {
                        *first = upload;
                    }
                })
                .or_insert(upload);
        }
        let mut plan = UploadsPlan::default();
        for (instance, addresses) in links {
            let mut files = Vec::new();
            for address in addresses {
                match planned(&by_hash, address) {
                    Ok(file) => files.push(file),
                    Err(why) => *plan.left.entry(why).or_default() += 1,
                }
            }
            if !files.is_empty() {
                plan.deposits.push(PlannedDeposit { instance, files });
            }
        }
        plan
    }
}

fn planned(
    by_hash: &BTreeMap<&str, &KohaUpload>,
    address: String,
) -> Result<PlannedUpload, UploadLeftover> {
    let upload = upload_hash(&address)
        .and_then(|hash| by_hash.get(hash))
        .ok_or(UploadLeftover::NoSuchUpload)?;
    if !upload.public {
        return Err(UploadLeftover::NotPublic);
    }
    let path = upload.relative_path().ok_or(UploadLeftover::UnsafePath)?;
    Ok(PlannedUpload {
        address,
        upload: (*upload).clone(),
        path,
    })
}

#[cfg(test)]
mod tests {
    use elzevir_domain::statement::Resource;

    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef";

    fn upload(id: u64, hash: &str, public: bool, permanent: bool) -> KohaUpload {
        KohaUpload {
            id,
            hash: hash.to_owned(),
            filename: "thesis.pdf".to_owned(),
            dir: "theses".to_owned(),
            filesize: Some(6),
            public,
            permanent,
        }
    }

    fn address(hash: &str) -> String {
        format!("https://old.example/cgi-bin/koha/opac-retrieve-file.pl?id={hash}")
    }

    fn locator(address: &str) -> Statement {
        Statement {
            property: "electronicLocator".to_owned(),
            value: Value::Iri(address.to_owned()),
        }
    }

    #[test]
    fn only_an_address_of_the_retrieve_script_names_an_upload() {
        assert_eq!(upload_hash(&address(HASH)), Some(HASH));
        assert_eq!(
            upload_hash(&format!("http://x/opac-retrieve-file.pl?a=1&id={HASH}#top")),
            Some(HASH)
        );
        for other in [
            "https://x/opac-detail.pl?id=1".to_owned(),
            format!("https://x/opac-retrieve-file.pl?hash={HASH}"),
            "https://x/opac-retrieve-file.pl?id=".to_owned(),
            "https://x/opac-retrieve-file.pl?id=../a".to_owned(),
            "https://x/opac-retrieve-file.pl".to_owned(),
        ] {
            assert_eq!(upload_hash(&other), None, "{other}");
        }
    }

    #[test]
    fn addresses_come_in_record_order_from_locators_and_supplements() {
        let other = "f".repeat(32);
        let statements = vec![
            locator("https://elsewhere.example/a.pdf"),
            locator(&address(HASH)),
            Statement {
                property: "supplementaryContent".to_owned(),
                value: Value::Resource(Resource {
                    class: "SupplementaryContent".to_owned(),
                    label: None,
                    statements: vec![locator(&address(&other))],
                }),
            },
        ];
        let found = upload_addresses(&statements);
        assert_eq!(found, [address(HASH), address(&other)]);
        let kept = without_addresses(&statements, &found);
        assert_eq!(kept, [locator("https://elsewhere.example/a.pdf")]);
    }

    #[test]
    fn the_plan_keeps_public_uploads_and_counts_the_rest() {
        let plan = KohaPlan {
            uploads: vec![
                upload(7, HASH, true, true),
                upload(3, HASH, true, true),
                upload(4, &"a".repeat(32), false, true),
                upload(5, &"b".repeat(32), true, false),
                KohaUpload {
                    dir: "..".to_owned(),
                    ..upload(6, &"c".repeat(32), true, true)
                },
            ],
            ..KohaPlan::default()
        };
        let links = vec![
            (InstanceId(1), vec![address(HASH), address(&"a".repeat(32))]),
            (
                InstanceId(2),
                vec![
                    address(&"b".repeat(32)),
                    address(&"c".repeat(32)),
                    address(&"d".repeat(32)),
                ],
            ),
        ];
        let planned = plan.uploads_plan(links);
        assert_eq!(planned.deposits.len(), 2);
        // Koha serves a public temporary upload too, from its temporary directory.
        assert!(!planned.deposits[1].files[0].upload.permanent);
        let file = &planned.deposits[0].files[0];
        assert_eq!(file.upload.id, 3, "the first row by id");
        assert_eq!(
            file.path,
            PathBuf::from(format!("theses/{HASH}_thesis.pdf"))
        );
        assert_eq!(
            planned.left,
            BTreeMap::from([
                (UploadLeftover::NotPublic, 1),
                (UploadLeftover::NoSuchUpload, 1),
                (UploadLeftover::UnsafePath, 1),
            ])
        );
    }

    #[test]
    fn known_formats_are_told_by_their_first_bytes() {
        assert_eq!(media_type(b"%PDF-1.7"), "application/pdf");
        assert_eq!(media_type(b"\x89PNG\r\n\x1a\n...."), "image/png");
        assert_eq!(media_type(b"\xff\xd8\xff\xe0"), "image/jpeg");
        assert_eq!(media_type(b"GIF89a"), "image/gif");
        assert_eq!(media_type(b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
        assert_eq!(media_type(b"PK\x03\x04"), "application/octet-stream");
        assert_eq!(media_type(b""), "application/octet-stream");
    }
}
