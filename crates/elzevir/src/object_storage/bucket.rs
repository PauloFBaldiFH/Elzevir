// SPDX-License-Identifier: GPL-3.0-or-later
//! A remote folder in a bucket of an S3-compatible service (Amazon S3, Cloudflare R2,
//! Backblaze B2, `MinIO` and others).
use super::{INTERRUPTED, failure};
use futures_util::TryStreamExt as _;
use opendal::{ErrorKind, Operator, services::S3};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Where the copies go inside the service. The address and the key are in the target.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bucket {
    name: String,
    /// Folder inside the bucket, without slashes at the ends. Empty for the bucket itself.
    #[serde(default)]
    folder: String,
    /// Empty when the address says it or the service ignores it.
    #[serde(default)]
    region: String,
}

impl Bucket {
    /// Reads `name` or `name/folder`, as an operator writes it.
    pub(crate) fn new(path: &str, region: &str) -> Self {
        let path = path.trim().trim_matches('/');
        let (name, folder) = path.split_once('/').unwrap_or((path, ""));
        Self {
            name: name.to_owned(),
            folder: folder.trim_matches('/').to_owned(),
            region: region.trim().to_owned(),
        }
    }

    pub(super) fn validate(&self, address: &url::Url) -> Result<(), String> {
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if !(3..=63).contains(&self.name.len()) || !self.name.bytes().all(|b| plain(b) || b == b'.')
        {
            return Err("Enter the bucket name as the service shows it.".into());
        }
        if self.folder.len() > 256
            || self.folder.contains('\\')
            || self.folder.chars().any(char::is_control)
            || (!self.folder.is_empty()
                && self
                    .folder
                    .split('/')
                    .any(|part| matches!(part, "" | "." | "..")))
        {
            return Err("Enter a plain folder name inside the bucket.".into());
        }
        if self.region.len() > 64 || !self.region.bytes().all(plain) {
            return Err("Enter the region as the service shows it.".into());
        }
        // Some services show the address with the bucket at the end.
        if !matches!(address.path().trim_matches('/'), path if path.is_empty() || path == self.name)
        {
            return Err("Enter the address of the service, without a folder.".into());
        }
        Ok(())
    }

    /// The address without the bucket that some services put at its end.
    fn address<'a>(&self, endpoint: &'a str) -> &'a str {
        let endpoint = endpoint.trim_end_matches('/');
        endpoint
            .strip_suffix(self.name.as_str())
            .and_then(|rest| rest.strip_suffix('/'))
            // The name can also be the end of the host: `https://backups`.
            .filter(|rest| !rest.ends_with('/'))
            .unwrap_or(endpoint)
    }

    /// What makes this the same folder and account. The region only locates it.
    pub(super) fn identity(&self, endpoint: &str, key: &str) -> String {
        format!(
            "s3\n{}\n{}\n{}\n{key}",
            self.address(endpoint),
            self.name,
            self.folder
        )
    }

    pub(super) fn label(&self, endpoint: &str) -> String {
        let folder = if self.folder.is_empty() { "" } else { "/" };
        format!(
            "{}{folder}{} · {}",
            self.name,
            self.folder,
            self.address(endpoint)
        )
    }

    /// The region that signs the requests. Most services name it in their address:
    /// `s3.<region>.<service>`. R2 always takes `auto`.
    fn signing_region<'a>(&'a self, endpoint: &'a str) -> &'a str {
        if !self.region.is_empty() {
            return &self.region;
        }
        let host = self.address(endpoint).trim_start_matches("https://");
        if host.ends_with(".r2.cloudflarestorage.com") {
            return "auto";
        }
        host.strip_prefix("s3.")
            .and_then(|rest| rest.split_once('.'))
            // `s3.library.example` is a library's own server, not a region.
            .filter(|(region, service)| region.contains('-') && service.contains('.'))
            // Amazon's first region, which services without regions also take.
            .map_or("us-east-1", |(region, _)| region)
    }

    pub(super) fn service(&self, endpoint: &str, key: &str, secret: &str) -> S3 {
        S3::default()
            .endpoint(self.address(endpoint))
            .bucket(&self.name)
            .root(&self.folder)
            .region(self.signing_region(endpoint))
            .access_key_id(key)
            .secret_access_key(secret)
            // Only the key the operator typed: never one from the environment, a file
            // of another program or the cloud machine this may run on.
            .disable_config_load()
            .disable_ec2_metadata()
    }
}

/// Reads the folder once. A bucket that does not exist and a key without permission to
/// list are refused here, instead of at the first copy.
pub(super) async fn check(op: &Operator) -> Result<(), String> {
    tokio::time::timeout(Duration::from_secs(12), async {
        op.lister_with("/").limit(1).await?.try_next().await
    })
    .await
    .map_err(|_| INTERRUPTED)?
    .map_err(|error| failure(&error))?;
    Ok(())
}

/// Whether the service itself can refuse to replace an object.
pub(super) fn conditional(op: &Operator) -> bool {
    op.info().capability().write_with_if_not_exists
}

/// Creates an object that was not there a moment ago, without replacing one that another
/// writer created meanwhile. The caller reads it back, whatever happens here.
pub(super) async fn write_new(op: &Operator, key: &str, data: Vec<u8>) -> Result<(), String> {
    let data = opendal::Buffer::from(data);
    let Err(error) = op.write_with(key, data.clone()).if_not_exists(true).await else {
        return Ok(());
    };
    match error.kind() {
        ErrorKind::ConditionNotMatch => return Ok(()),
        ErrorKind::Unexpected if error.message() == super::SLOW => return Err(failure(&error)),
        ErrorKind::Unexpected | ErrorKind::Conflict => {}
        _ => return Err(failure(&error)),
    }
    // Either the answer was lost or this service does not know the condition. Only a
    // second look at the name tells which, and only a missing object is sent again. Its
    // name is the digest of its content, so two writers can only send the same bytes.
    match op.stat(key).await {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => match op.write(key, data).await {
            Ok(_) => Ok(()),
            Err(error) if super::may_be_there(&error) => Ok(()),
            Err(error) => Err(failure(&error)),
        },
        Err(error) => Err(failure(&error)),
    }
}
