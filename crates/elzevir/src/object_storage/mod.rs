// SPDX-License-Identifier: GPL-3.0-or-later
//! Manual and scheduled copies in a remote folder, checked by SHA-256. The folder is in
//! `WebDAV`, in a bucket of an S3-compatible service or in a person's Google Drive; the
//! rest is the same for all.
mod bucket;
mod download;
mod google;
mod labels;
mod paced;
mod parts;
use axum::http::{Request, Response, StatusCode};
pub(crate) use bucket::Bucket;
use futures_util::io::AsyncReadExt as _;
pub(crate) use google::{
    EXPIRED, FULL, Key, REFUSED, WRONG_KEY, deliver, give_up, is_activation, is_link,
};
pub(crate) use labels::NONE;
use opendal::{
    Buffer, ErrorKind, HttpBody, HttpTransport, HttpTransporter, Operator, services::Webdav,
};
use paced::{Pace, Paced};
use parts::put_file;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::{
    fs::File,
    io::{Read, Seek as _, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const PART: u64 = 8 * 1024 * 1024;
const LIMIT: u64 = elzevir_panel::WEBDAV_LIMIT;
const PUBLIC: &str = "object-storage.json";
const CREDENTIALS: &str = "webdav-credentials";
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Target {
    endpoint: String,
    /// Account name in `WebDAV`, access key ID in S3, e-mail address in Google Drive.
    username: String,
    /// Present only for an S3-compatible service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bucket: Option<Bucket>,
    /// The person's Google Drive, whose address is always the same.
    /// Holds the ID of the code that the person generated: Google shows to one code only
    /// the files that the same code created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    google: Option<String>,
    #[serde(default)]
    copy_daily_backups: bool,
    // Older approvals explicitly covered only single-object backups.
    #[serde(default)]
    large_daily_backups: bool,
}
impl Target {
    fn daily_limit(&self) -> Option<u64> {
        self.copy_daily_backups
            .then_some(if self.large_daily_backups {
                LIMIT
            } else {
                PART
            })
    }

    fn validate(&self) -> Result<(), String> {
        let u = url::Url::parse(&self.endpoint).map_err(|_| "Enter an HTTPS folder address.")?;
        if u.scheme() != "https"
            || u.host().is_none()
            || !u.username().is_empty()
            || u.password().is_some()
            || u.query().is_some()
            || u.fragment().is_some()
            || self.endpoint.chars().any(char::is_whitespace)
            || self.endpoint.chars().any(char::is_control)
            || self.endpoint.len() > 1024
            || self.username.contains(':')
            || self.username.is_empty()
            || self.username.len() > 256
            || self.username.chars().any(char::is_control)
        {
            return Err("Use an HTTPS folder and a separate account name.".into());
        }
        if self.google.as_deref().is_some_and(|id| {
            !google::valid_id(id) || self.endpoint != google::ADDRESS || self.bucket.is_some()
        }) {
            return Err("Authorize Google Drive again.".into());
        }
        self.bucket.as_ref().map_or(Ok(()), |b| b.validate(&u))
    }
    fn binding(&self) -> String {
        // The first form identifies the receipts of every folder authorized so far.
        let identity = match (&self.bucket, &self.google) {
            (Some(bucket), _) => bucket.identity(&self.endpoint, &self.username),
            (None, Some(id)) => format!("{}\n{}\n{id}", self.endpoint, self.username),
            (None, None) => format!("{}\n{}", self.endpoint, self.username),
        };
        format!("{:x}", Sha256::digest(identity))
    }
    fn label(&self) -> String {
        if self.google.is_some() {
            return format!("Google Drive · {} · {}", self.username, google::FOLDER);
        }
        self.bucket.as_ref().map_or_else(
            || format!("{} · {}", self.username, self.endpoint),
            |b| b.label(&self.endpoint),
        )
    }
}
fn read_record(dir: &Path, name: &Path) -> Result<Vec<u8>, String> {
    let scope = cap_std::fs::Dir::open_ambient_dir(dir, cap_std::ambient_authority())
        .map_err(|_| "Institution unavailable.")?;
    let mut bytes = Vec::new();
    crate::backup_archive::scoped_file(&scope, name)?
        .into_std()
        .take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read storage settings.")?;
    if bytes.len() > 4096 {
        return Err("Storage settings exceed the size limit.".into());
    }
    Ok(bytes)
}
fn target(dir: &Path) -> Result<Target, String> {
    let bytes = read_record(dir, Path::new(PUBLIC))?;
    let t: Target =
        serde_json::from_slice(&bytes).map_err(|_| "Configure the storage folder first.")?;
    t.validate()?;
    Ok(t)
}
pub(crate) fn daily_binding(dir: &Path) -> Option<String> {
    // An unavailable destination must never prevent the local backup.
    let t = target(dir).ok()?;
    t.copy_daily_backups.then(|| t.binding())
}

pub(crate) fn descriptor(dir: &Path) -> Option<((String, String), Option<u64>)> {
    let t = target(dir).ok()?;
    Some(((t.label(), t.binding()), t.daily_limit()))
}

#[derive(clap::Args)]
pub(crate) struct Args {
    #[arg(long)]
    data_dir: PathBuf,
    #[command(subcommand)]
    action: Action,
}
#[derive(clap::Subcommand)]
enum Action {
    /// Authorize a `WebDAV` folder, or a bucket with --bucket. The password, or the secret
    /// access key, is requested privately.
    Configure {
        /// Also send daily scheduled local backups (up to 8 GiB) to this folder.
        #[arg(long)]
        copy_daily_backups: bool,
        #[arg(long)]
        endpoint: String,
        /// Account name, or the access key ID of a bucket.
        #[arg(long)]
        username: String,
        /// Bucket of an S3-compatible service, optionally with a folder: `name/folder`.
        #[arg(long)]
        bucket: Option<String>,
        /// Region of the bucket, for a service that asks for one.
        #[arg(long, requires = "bucket")]
        region: Option<String>,
    },
    /// Authorize the person's own Google Drive with a link opened in a browser.
    Google {
        /// File of the code generated in that account, for desktop apps. Without it, the
        /// code in use authorizes again.
        #[arg(long)]
        key_file: Option<PathBuf>,
        /// Also send daily scheduled local backups (up to 8 GiB) to it.
        #[arg(long)]
        copy_daily_backups: bool,
    },
    /// Send a file of up to 8 GiB and verify the stored bytes.
    Put { input: PathBuf },
    /// Retrieve an object by its SHA-256 into a new local file.
    Get { digest: String, output: PathBuf },
    /// List the backups in the authorized folder, also those that another computer sent.
    Find,
    /// Recover a panel copy using its backup ID and the original destination.
    Recover { id: String, output: PathBuf },
}
fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Cannot start storage transfer.".into())
}
pub(crate) fn run(args: Args) -> Result<(), String> {
    crate::cloud::require_limited_account()?;
    let dir = &args.data_dir;
    match args.action {
        Action::Configure {
            endpoint,
            username,
            copy_daily_backups,
            bucket,
            region,
        } => {
            let t = Target {
                bucket: bucket.map(|name| Bucket::new(&name, region.as_deref().unwrap_or(""))),
                google: None,
                endpoint: endpoint.trim().to_owned(),
                username,
                copy_daily_backups,
                large_daily_backups: copy_daily_backups,
            };
            t.validate()?;
            crate::backup_archive::regular(&dir.join("elzevir.db"))?;
            let password = zeroize::Zeroizing::new(
                rpassword::prompt_password(if t.bucket.is_some() {
                    "Secret access key: "
                } else {
                    "WebDAV password: "
                })
                .map_err(|_| "Cannot read password.")?,
            );
            if password.is_empty() || password.len() > 4096 {
                return Err("Enter a password of 1 to 4096 bytes.".into());
            }
            // As the panel does: a wrong key would only be found at the first copy.
            try_folder(&t, &password)?;
            save_target(dir, &t, password.as_bytes())
        }
        Action::Google {
            key_file,
            copy_daily_backups,
        } => google_from_terminal(dir, key_file.as_deref(), copy_daily_backups),
        Action::Put { input } => {
            crate::backup_archive::regular(&input)?;
            let source = File::open(input).map_err(|_| "Cannot open selected file.")?;
            let mut file = tempfile::tempfile().map_err(|_| "Cannot prepare a private copy.")?;
            let control: crate::cancellation::Control = std::sync::Arc::new(|| false);
            let digest = parts::stage(source, &mut file, LIMIT, &control)?;
            println!("SHA-256: {digest}");
            file.rewind().map_err(|_| "Cannot read the staged file.")?;
            runtime()?.block_on(async {
                put_file(&operator(dir, &target(dir)?)?, file, &digest).await
            })?;
            println!("Remote copy verified.");
            Ok(())
        }
        Action::Find => {
            for copy in labels::find(dir, &target(dir)?, None)? {
                println!("{}  {}", copy.made.strftime("%F %R UTC"), copy.id);
            }
            Ok(())
        }
        Action::Recover { id, output } => {
            let t = target(dir)?;
            let digest = recovery_receipt(dir, &id, &t.binding())?.sha256;
            runtime()?.block_on(async { get(&operator(dir, &t)?, &digest, &output).await })
        }
        Action::Get { digest, output } => {
            validate_digest(&digest)?;
            runtime()?
                .block_on(async { get(&operator(dir, &target(dir)?)?, &digest, &output).await })
        }
    }
}
fn save_target(dir: &Path, t: &Target, password: &[u8]) -> Result<(), String> {
    let _guard = settings_lock(dir)?;
    publish_credentials(dir, t, password)
}

/// Asks for the authorization in the terminal: shows the link and also takes the address of
/// a page that did not open, for a browser on another computer.
fn google_from_terminal(
    dir: &Path,
    key_file: Option<&Path>,
    copy_daily_backups: bool,
) -> Result<(), String> {
    crate::backup_archive::regular(&dir.join("elzevir.db"))?;
    let current = target(dir).ok();
    let key = match key_file {
        Some(path) => {
            let mut bytes = zeroize::Zeroizing::new(Vec::new());
            File::open(path)
                .and_then(|file| file.take(16_384).read_to_end(&mut bytes))
                .map_err(|_| "Cannot read the file of the code.")?;
            Some(Key::from_file(&bytes)?)
        }
        None if current.as_ref().is_some_and(|t| t.google.is_some()) => None,
        None => {
            return Err(format!(
                "Generate a code of your own at {} and give its file with --key-file.",
                elzevir_panel::GOOGLE_KEY_PAGE
            ));
        }
    };
    let asked = Drive {
        key,
        copy_daily_backups,
        replaces: current.map(|t| t.binding()),
    };
    let show = |link: &str| {
        if is_activation(link) {
            println!("Google Drive is still off for this code. Open this link and enable it:\n");
            println!("{link}\n\nElzevir goes on by itself afterwards.");
            return Ok(());
        }
        println!("Open this link in a browser and allow Elzevir to keep its files:\n\n{link}\n");
        println!("If the last page does not open, paste its address here and press Enter.");
        let link = link.to_owned();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                match deliver(&link, &line) {
                    Ok(()) => return,
                    Err(error) => eprintln!("{error}"),
                }
            }
        });
        Ok(())
    };
    authorize_google(dir, asked, show, None)?;
    println!("Google Drive authorized: {}", target(dir)?.label());
    Ok(())
}

/// The account and the secret of a remote folder, as the operator typed them.
pub(crate) struct Folder<'a> {
    pub(crate) endpoint: &'a str,
    pub(crate) username: &'a str,
    pub(crate) password: &'a str,
    pub(crate) bucket: Option<Bucket>,
    /// The folder in use that this one takes the place of.
    pub(crate) replaces: Option<&'a str>,
}

pub(crate) fn configure(dir: &Path, asked: &Folder<'_>) -> Result<(), String> {
    let folder = Target {
        endpoint: asked.endpoint.to_owned(),
        username: asked.username.to_owned(),
        bucket: asked.bucket.clone(),
        google: None,
        copy_daily_backups: false,
        large_daily_backups: false,
    };
    folder.validate()?;
    if asked.password.is_empty() || asked.password.len() > 4096 {
        return Err(DENIED.into());
    }
    let _guard = settings_lock(dir)?;
    unchanged(dir, asked.replaces)?;
    try_folder(&folder, asked.password)?;
    replace(dir, &folder, asked.password.as_bytes(), asked.replaces)
}

/// Asks the service whether the account and the folder answer, before they are saved.
fn try_folder(folder: &Target, password: &str) -> Result<(), String> {
    runtime()?.block_on(async {
        match &folder.bucket {
            Some(bucket) => bucket::check(&connect(folder, bucket, password)?).await,
            None => check_folder(webdav(folder, password), secure_transport()?).await,
        }
    })
}

/// Refuses to take the place of a folder that the operator did not review.
fn unchanged(dir: &Path, reviewed: Option<&str>) -> Result<(), String> {
    let absent = matches!(dir.join(PUBLIC).symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
    let same = match reviewed {
        None => absent,
        Some(binding) => target(dir)?.binding() == binding,
    };
    if same {
        Ok(())
    } else {
        Err("The storage settings changed. Review the folder again.".into())
    }
}

/// Publishes the new folder and then forgets the secret of the previous one.
fn replace(dir: &Path, t: &Target, secret: &[u8], previous: Option<&str>) -> Result<(), String> {
    publish_credentials(dir, t, secret)?;
    if let Some(previous) = previous.filter(|binding| *binding != t.binding()) {
        let old = dir.join(CREDENTIALS).join(format!("webdav-{previous}"));
        if let Err(error) = std::fs::remove_file(old)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(target: "elzevir::ops", event = "storage.old_secret_kept", %error);
        }
    }
    Ok(())
}

/// The Google Drive that a person wants as the remote folder.
pub(crate) struct Drive {
    /// The code of their account. Without it, the one in use authorizes again.
    pub(crate) key: Option<Key>,
    pub(crate) copy_daily_backups: bool,
    /// The folder in use that this one takes the place of.
    pub(crate) replaces: Option<String>,
}

/// Waits for the person to allow Elzevir in their Google Drive, and makes it the remote
/// folder. `show` receives each link to open.
pub(crate) fn authorize_google(
    dir: &Path,
    asked: Drive,
    show: impl Fn(&str) -> Result<(), String>,
    progress: Option<&crate::process_runner::Progress>,
) -> Result<(), String> {
    let copy_daily_backups = asked.copy_daily_backups;
    let replaces = asked.replaces.as_deref();
    unchanged(dir, replaces)?;
    let key = match asked.key {
        Some(key) => key,
        None => google_permission(dir, &target(dir)?)?.key,
    };
    let id = key.id().to_owned();
    let service = google::Service::official()?;
    let mut granted = None;
    runtime()?.block_on(controlled(
        async {
            let waiting = google::Authorization::open(key).await?;
            show(&waiting.link())?;
            let (account, permission) = waiting.finish(&service, &show).await?;
            // The folder shows the person, in their Drive, where the copies will be.
            tokio::time::timeout(
                Duration::from_secs(30),
                service.operator(&permission)?.create_dir("/"),
            )
            .await
            .map_err(|_| INTERRUPTED)?
            .map_err(|error| failure(&error))?;
            granted = Some((account, permission));
            Ok(())
        },
        progress,
    ))?;
    let (account, permission) = granted.ok_or(REFUSED)?;
    let folder = Target {
        endpoint: google::ADDRESS.to_owned(),
        username: account,
        bucket: None,
        google: Some(id),
        copy_daily_backups,
        large_daily_backups: copy_daily_backups,
    };
    folder.validate()?;
    let secret = zeroize::Zeroizing::new(
        serde_json::to_vec(&permission).map_err(|_| "Cannot save the authorization.")?,
    );
    let _guard = settings_lock(dir)?;
    unchanged(dir, replaces)?;
    replace(dir, &folder, &secret, replaces)
}

async fn check_folder(builder: Webdav, transport: HttpTransporter) -> Result<(), String> {
    use opendal::{
        Builder, OperationContext,
        raw::{OpStat, Service},
    };
    // Operator::stat("/") synthesizes a directory. Ask the WebDAV service for a real PROPFIND.
    let service = builder
        .build()
        .map_err(|_| "Check the WebDAV folder settings.")?;
    let ctx = OperationContext::default().with_http_transport(transport);
    let metadata = tokio::time::timeout(
        Duration::from_secs(12),
        service.stat(&ctx, "/", OpStat::default()),
    )
    .await
    .map_err(|_| INTERRUPTED)?
    .map_err(|e| failure(&e))?;
    if !metadata.into_metadata().is_dir() {
        return Err(MISSING.to_owned());
    }
    Ok(())
}

fn publish_credentials(dir: &Path, t: &Target, password: &[u8]) -> Result<(), String> {
    let secret_dir = dir.join(CREDENTIALS);
    crate::backup_cli::make_directory(&secret_dir)?;
    crate::private_record::publish(
        dir,
        &secret_dir.join(format!("webdav-{}", t.binding())),
        password,
    )?;
    publish_target(dir, t)
}

fn settings_lock(dir: &Path) -> Result<File, String> {
    let path = dir.join("object-storage.lock");
    if path
        .try_exists()
        .map_err(|_| "Cannot inspect the storage lock.")?
    {
        crate::backup_archive::regular(&path)?;
    }
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| "Cannot open the storage lock.")?;
    file.try_lock()
        .map_err(|_| "Storage settings are being edited.")?;
    Ok(file)
}

pub(crate) fn set_daily(dir: &Path, binding: &str, enabled: bool) -> Result<(), String> {
    let _guard = settings_lock(dir)?;
    let mut current = target(dir)?;
    if current.binding() != binding || current.copy_daily_backups == enabled {
        return Err("Review the updated folder settings.".into());
    }
    current.copy_daily_backups = enabled;
    current.large_daily_backups = enabled;
    publish_target(dir, &current)
}

fn publish_target(dir: &Path, t: &Target) -> Result<(), String> {
    crate::private_record::publish(
        dir,
        &dir.join(PUBLIC),
        &serde_json::to_vec(t).map_err(|_| "Cannot save folder.")?,
    )
}
fn stored_secret(dir: &Path, t: &Target) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
    let path = dir
        .join(CREDENTIALS)
        .join(format!("webdav-{}", t.binding()));
    // A restore leaves the folder without its secret on purpose, until somebody
    // authorizes it again. That is a refused access, not a connection to try later.
    if matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Err(DENIED.into());
    }
    crate::installation::read_private(&path, 4096).map(zeroize::Zeroizing::new)
}

fn google_permission(dir: &Path, t: &Target) -> Result<google::Permission, String> {
    if t.google.is_none() {
        return Err(WRONG_KEY.into());
    }
    serde_json::from_slice(&stored_secret(dir, t)?)
        .map_err(|_| "Authorize Google Drive again.".into())
}

fn operator(dir: &Path, t: &Target) -> Result<Operator, String> {
    if t.google.is_some() {
        return google::Service::official()?.operator(&google_permission(dir, t)?);
    }
    let password = stored_secret(dir, t)?;
    let password = std::str::from_utf8(&password).map_err(|_| "Authorize the folder again.")?;
    if let Some(bucket) = &t.bucket {
        return connect(t, bucket, password);
    }
    let op = Operator::new(webdav(t, password)).map_err(|_| "Check the WebDAV folder settings.")?;
    let ctx = op.context().with_http_transport(secure_transport()?);
    Ok(op.with_context(ctx))
}

fn connect(t: &Target, bucket: &Bucket, secret: &str) -> Result<Operator, String> {
    let service = bucket.service(&t.endpoint, &t.username, secret);
    let op = Operator::new(service).map_err(|_| "Check the bucket settings.")?;
    let ctx = op
        .context()
        .with_http_transport(HttpTransporter::new(secure_client()?));
    Ok(op.with_context(ctx))
}

fn webdav(t: &Target, password: &str) -> Webdav {
    Webdav::default()
        .endpoint(t.endpoint.trim_end_matches('/'))
        .disable_create_dir(true)
        .username(&t.username)
        .password(password)
}

fn secure_transport() -> Result<HttpTransporter, String> {
    Ok(HttpTransporter::new(WebdavTransport(secure_client()?)))
}

fn secure_client() -> Result<Paced, String> {
    https_client().map(|client| {
        Paced::new(opendal_http_transport_reqwest::ReqwestTransport::new(
            client,
        ))
    })
}

fn https_client() -> Result<reqwest::Client, String> {
    drop(rustls::crypto::ring::default_provider().install_default());
    reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(30))
        // The most that any answer may take to come whole; each request has its own time.
        .timeout(Pace::USUAL.allows(PART).saturating_add(Pace::USUAL.grace))
        .build()
        .map_err(|_| {
            if crate::http_client::has_certificates() {
                "Cannot initialize secure storage.".to_owned()
            } else {
                crate::http_client::NO_CERTIFICATES.to_owned()
            }
        })
}
// OpenDAL WebDAV 0.59.5 classifies HTTP 401 as Unexpected. Preserve the
// access refusal before the backend converts the response into a generic error.
#[derive(Debug)]
struct WebdavTransport(Paced);

impl HttpTransport for WebdavTransport {
    async fn fetch(&self, mut request: Request<Buffer>) -> opendal::Result<Response<HttpBody>> {
        use axum::http::{HeaderValue, Method, header};

        // OpenDAL WebDAV 0.59.5 exposes conditional reads only. Protect each
        // object at creation, even if two writers both saw a missing name.
        if request.method() == Method::PUT {
            request
                .headers_mut()
                .insert(header::IF_NONE_MATCH, HeaderValue::from_static("*"));
        }
        let response = self.0.fetch(request).await?;
        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(opendal::Error::new(ErrorKind::PermissionDenied, DENIED));
        }
        Ok(response)
    }
}

fn validate_digest(s: &str) -> Result<(), String> {
    if s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(())
    } else {
        Err("Enter the 64-character SHA-256 from the upload.".into())
    }
}
#[cfg(test)]
fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn bounded(file: File) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    file.take(PART + 1)
        .read_to_end(&mut data)
        .map_err(|_| "Cannot read selected file.")?;
    if data.len() as u64 > PART {
        return Err("The file exceeds the single object limit.".into());
    }
    Ok(data)
}
fn failure(error: &opendal::Error) -> String {
    // The kinds have no word for an account that is full, nor for a line that is slow. An S3
    // service may refuse the object with a code of its own.
    if error.message() == FULL || error.message().contains("QuotaExceeded") {
        return FULL.into();
    }
    if error.message() == SLOW {
        return SLOW.into();
    }
    match error.kind() {
        ErrorKind::PermissionDenied => DENIED,
        // S3 reports a missing bucket as a configuration error.
        ErrorKind::NotFound | ErrorKind::ConfigInvalid => MISSING,
        _ => UNCONFIRMED,
    }
    .into()
}
async fn read_object(
    op: &Operator,
    key: &str,
    limit: u64,
    mut output: impl Write,
    sum: &mut Sha256,
) -> Result<u64, String> {
    let mut reader = op
        .reader(key)
        .await
        .map_err(|e| failure(&e))?
        .into_futures_async_read(..)
        .await
        .map_err(|e| failure(&e))?;
    let mut buf = vec![0; 65536];
    let mut total = 0u64;
    loop {
        let n = tokio::time::timeout(Pace::USUAL.grace, reader.read(&mut buf))
            .await
            .map_err(|_| INTERRUPTED)?
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => MISSING,
                std::io::ErrorKind::PermissionDenied => DENIED,
                _ => INTERRUPTED,
            })?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > limit {
            return Err(CORRUPT.into());
        }
        let bytes = buf.get(..n).ok_or("Invalid remote read length.")?;
        sum.update(bytes);
        output.write_all(bytes).map_err(|e| destination_error(&e))?;
    }
    Ok(total)
}

fn check_hash(sum: Sha256, digest: &str) -> Result<(), String> {
    if format!("{:x}", sum.finalize()) != digest {
        return Err(CORRUPT.into());
    }
    Ok(())
}
async fn put(op: &Operator, data: Vec<u8>, digest: &str) -> Result<(), String> {
    write_missing(op, digest, data).await?;
    let mut sum = Sha256::new();
    read_back(op, digest, PART, &mut sum).await?;
    check_hash(sum, digest).map_err(|_| damaged(digest))
}

/// Reads what was just sent, or was there already. Not there, it did not arrive: the folder
/// is not what is missing. With more in it than was sent, it is not the same.
async fn read_back(op: &Operator, key: &str, limit: u64, sum: &mut Sha256) -> Result<u64, String> {
    read_object(op, key, limit, std::io::sink(), sum)
        .await
        .map_err(|error| match error.as_str() {
            MISSING => UNCONFIRMED.to_owned(),
            CORRUPT => damaged(key),
            _ => error,
        })
}

/// What to say of an object that is in the folder with other contents. Nothing is written
/// over it, so a person deletes it, and has to know which one.
fn damaged(key: &str) -> String {
    format!("{DAMAGED}{key}")
}

/// The object that `error` says to delete.
pub(crate) fn damaged_object(error: &str) -> Option<&str> {
    error.strip_prefix(DAMAGED)
}

async fn write_missing(op: &Operator, key: &str, data: Vec<u8>) -> Result<(), String> {
    match op.stat(key).await {
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if bucket::conditional(op) {
                return bucket::write_new(op, key, data).await;
            }
            // A lost acknowledgement or another writer winning the race
            // both require the caller's read-back check before confirmation.
            if let Err(error) = op.write(key, data).await
                && !may_be_there(&error)
            {
                return Err(failure(&error));
            }
        }
        Err(e) => return Err(failure(&e)),
    }
    Ok(())
}
/// Whether an object may be in the folder although sending it failed: its answer was lost,
/// or another writer sent it first. One that took too long is not sent a second time now.
fn may_be_there(error: &opendal::Error) -> bool {
    error.kind() == ErrorKind::ConditionNotMatch
        || (error.kind() == ErrorKind::Unexpected && error.message() != SLOW)
}

pub(crate) const UPLOAD_LIMIT: &str = "The file exceeds the authorized size limit of the folder.";
pub(crate) const OCCUPIED: &str =
    "A file or folder already uses this name. Choose another destination.";

pub(crate) const CORRUPT: &str = "The remote contents differ from the selected file.";
pub(crate) const DENIED: &str = "The remote folder refused the access. Check the account, the password, the folder \
     permissions, and the date and time of this computer.";
pub(crate) const FOLDER_MISSING: &str = "Choose an existing destination folder.";
pub(crate) const PUBLICATION_UNCERTAIN: &str =
    "File may exist. Check the folder before downloading again.";
pub(crate) const FOLDER_FULL: &str = "Not enough local space. Free space or choose another folder.";
pub(crate) const FOLDER_UNWRITABLE: &str =
    "Cannot save here. Check folder permissions and free space.";
pub(crate) const MISSING: &str = "The object or folder was not found.";
const UNCONFIRMED: &str =
    "Cannot confirm the remote copy. Check the connection and try the same file again.";
/// The line is slower than [`Pace::USUAL`] takes, or stopped.
pub(crate) const SLOW: &str = "The connection is too slow or stopped. The parts already sent stay in the folder: send the same file again.";
/// Goes before the name of the object.
const DAMAGED: &str =
    "A file in the remote folder is incomplete or damaged. Delete it there and send again: ";
pub(crate) const INTERRUPTED: &str = "Reading the remote file was interrupted.";

fn destination_error(error: &std::io::Error) -> &'static str {
    use std::io::ErrorKind as IoError;
    match error.kind() {
        IoError::StorageFull | IoError::QuotaExceeded => FOLDER_FULL,
        // Windows may report ERROR_HANDLE_DISK_FULL or ERROR_DISK_QUOTA_EXCEEDED
        // without a specific Rust error kind.
        #[cfg(windows)]
        _ if matches!(error.raw_os_error(), Some(39 | 112 | 1295)) => FOLDER_FULL,
        // Invalid drive, device not ready, disconnected share or device,
        // dismounted volume, missing media and device disconnected.
        #[cfg(windows)]
        _ if matches!(
            error.raw_os_error(),
            Some(15 | 21 | 53 | 55 | 67 | 1005 | 1006 | 1112 | 1167)
        ) =>
        {
            FOLDER_MISSING
        }
        IoError::AlreadyExists => OCCUPIED,
        IoError::NotFound | IoError::NotADirectory => FOLDER_MISSING,
        _ => FOLDER_UNWRITABLE,
    }
}

fn download_parent(output: &Path) -> &Path {
    output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

async fn get(op: &Operator, digest: &str, output: &Path) -> Result<(), String> {
    let parent = download_parent(output);
    if !parent
        .metadata()
        .map_err(|e| destination_error(&e))?
        .is_dir()
    {
        return Err(FOLDER_MISSING.into());
    }
    match output.symlink_metadata() {
        Ok(_) => return Err(OCCUPIED.into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(destination_error(&error).into()),
    }
    download::verified(op, digest, parent, output).await
}

#[derive(Serialize, Deserialize)]
pub(super) struct Receipt {
    #[serde(default)]
    pub(super) format: elzevir_panel::BackupFormat,
    binding: String,
    sha256: String,
    /// When the backup was made. An earlier version kept only the time of the sending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    made: Option<jiff::Timestamp>,
    /// Whether the folder itself says which backup this is.
    #[serde(default)]
    labelled: bool,
}

impl Receipt {
    fn save(&self, dir: &Path, id: &str) -> Result<(), String> {
        crate::private_record::publish(
            dir,
            &dir.join(format!("webdav-copy-{id}.json")),
            &serde_json::to_vec(self).map_err(|_| "Cannot encode transfer receipt.")?,
        )
    }
}

pub(super) fn recovery_receipt(dir: &Path, id: &str, binding: &str) -> Result<Receipt, String> {
    if !crate::cloud::valid_id(id) {
        return Err("Enter a valid backup ID.".into());
    }
    let bytes = read_record(dir, Path::new(&format!("webdav-copy-{id}.json")))?;
    let receipt: Receipt =
        serde_json::from_slice(&bytes).map_err(|_| "Cannot read the backup receipt.")?;
    if receipt.binding != binding {
        return Err("Select the original account and folder to recover this backup.".into());
    }
    validate_digest(&receipt.sha256)?;
    Ok(receipt)
}

/// The backups that this computer knows to be in a folder, newest first.
fn receipts(dir: &Path, binding: &str) -> Vec<(jiff::Timestamp, String)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut copies = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let id = name
                .to_str()?
                .strip_prefix("webdav-copy-")?
                .strip_suffix(".json")?;
            let made = match recovery_receipt(dir, id, binding).ok()?.made {
                Some(made) => made,
                None => jiff::Timestamp::try_from(entry.metadata().ok()?.modified().ok()?).ok()?,
            };
            Some((made, id.to_owned()))
        })
        .collect::<Vec<_>>();
    copies.sort_unstable_by(|a, b| b.cmp(a));
    copies
}

pub(crate) fn copies(dir: &Path, binding: &str) -> Vec<(String, String)> {
    receipts(dir, binding)
        .into_iter()
        .map(|(made, id)| (id, made.strftime("%F %R UTC").to_string()))
        .collect()
}

/// Looks in the folder in use for backups that this computer does not know yet.
pub(crate) fn find_copies(
    dir: &Path,
    binding: &str,
    progress: Option<&crate::process_runner::Progress>,
) -> Result<(), String> {
    let t = target(dir)?;
    if t.binding() != binding {
        return Err("Select the original storage account and folder.".into());
    }
    labels::find(dir, &t, progress).map(drop)
}

/// The first look in a folder that was just authorized: on a new computer it shows at once
/// the backups to recover. The folder is already accepted, so nothing here refuses it.
pub(crate) fn first_look(dir: &Path, progress: Option<&crate::process_runner::Progress>) {
    if let Err(error) = target(dir).and_then(|t| labels::find(dir, &t, progress))
        && error != NONE
    {
        tracing::warn!(target: "elzevir::ops", event = "storage.first_look_failed", %error);
    }
}

pub(crate) fn recover_copy(
    dir: &Path,
    id: &str,
    binding: &str,
    folder: &Path,
    progress: Option<&crate::process_runner::Progress>,
) -> Result<(), String> {
    if !folder.is_absolute() {
        return Err(FOLDER_MISSING.into());
    }
    let t = target(dir)?;
    if t.binding() != binding {
        return Err("Select the original storage account and folder.".into());
    }
    let receipt = recovery_receipt(dir, id, binding)?;
    let digest = receipt.sha256;
    let output = folder.join(receipt.format.filename(id));
    runtime()?
        .block_on(async { controlled(get(&operator(dir, &t)?, &digest, &output), progress).await })
}

// Dropping an interrupted transfer also drops its uncommitted local download.
async fn controlled(
    transfer: impl Future<Output = Result<(), String>>,
    progress: Option<&crate::process_runner::Progress>,
) -> Result<(), String> {
    let Some(progress) = progress else {
        return transfer.await;
    };
    progress(&[])?;
    tokio::pin!(transfer);
    let mut timer = tokio::time::interval(Duration::from_millis(250));
    timer.reset();
    loop {
        tokio::select! {
            result = &mut transfer => return result,
            _ = timer.tick() => progress(&[])?,
        }
    }
}

pub(crate) fn send_backup(
    dir: &Path,
    id: &str,
    binding: &str,
    progress: Option<&crate::process_runner::Progress>,
) -> Result<(), String> {
    let t = target(dir)?;
    send_to_target(dir, id, binding, progress, &t, LIMIT)
}

pub(crate) fn send_daily(
    dir: &Path,
    id: &str,
    binding: &str,
    progress: Option<&crate::process_runner::Progress>,
) -> Result<(), String> {
    let t = target(dir)?;
    let limit = t
        .daily_limit()
        .ok_or("Daily copy authorization was withdrawn.")?;
    crate::cloud::require_limited_account()?;
    send_to_target(dir, id, binding, progress, &t, limit)
}

fn send_to_target(
    dir: &Path,
    id: &str,
    binding: &str,
    progress: Option<&crate::process_runner::Progress>,
    t: &Target,
    limit: u64,
) -> Result<(), String> {
    if t.binding() != binding {
        return Err("The destination changed. Select the backup and folder again.".into());
    }
    if !crate::local_artifacts::ids(dir)?.iter().any(|v| v == id) {
        return Err("The selected backup is no longer available.".into());
    }
    let artifact = crate::backup_cli::artifact(dir, id)?;
    let format = elzevir_panel::BackupFormat::from_path(&artifact);
    let relative = artifact
        .strip_prefix(dir)
        .map_err(|_| "invalid backup path")?;
    let scope = cap_std::fs::Dir::open_ambient_dir(dir, cap_std::ambient_authority())
        .map_err(|_| "Institution unavailable.")?;
    let source = crate::backup_archive::scoped_file(&scope, relative)?.into_std();
    // Verify the same bytes that will be uploaded even if the source is replaced.
    let mut file =
        tempfile::tempfile_in(dir).map_err(|_| "Cannot prepare a private backup check.")?;
    let cancelled = progress.cloned();
    let control: crate::cancellation::Control =
        std::sync::Arc::new(move || cancelled.as_ref().is_some_and(|p| p(&[]).is_err()));
    let digest = parts::stage(source, &mut file, limit, &control)?;
    let manifest = crate::backup_archive::verify_staged(&mut file, format, dir, control)?;
    if manifest.id != id {
        return Err("The selected backup no longer matches its record.".into());
    }
    let made = manifest
        .created_at
        .parse()
        .map_err(|_| "The selected backup has no valid date.")?;
    runtime()?.block_on(async {
        let op = operator(dir, t)?;
        controlled(put_file(&op, file, &digest), progress).await?;
        Receipt {
            format,
            binding: binding.to_owned(),
            sha256: digest,
            made: Some(made),
            labelled: false,
        }
        .save(dir, id)?;
        // The backup is there and has its receipt. A label that fails now is written by
        // the next copy, and until then only this computer knows what the file is.
        if let Err(error) = controlled(labels::complete(&op, dir, binding), progress).await {
            tracing::warn!(target: "elzevir::ops", event = "storage.label_pending", %error);
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_distinguishes_exhausted_storage_from_local_permissions() {
        use std::io::ErrorKind as IoError;
        for kind in [IoError::StorageFull, IoError::QuotaExceeded] {
            assert_eq!(
                destination_error(&kind.into()),
                "Not enough local space. Free space or choose another folder."
            );
        }
        #[cfg(windows)]
        for code in [39, 112, 1295] {
            assert_eq!(
                destination_error(&std::io::Error::from_raw_os_error(code)),
                FOLDER_FULL
            );
        }
        #[cfg(windows)]
        for code in [15, 21, 53, 55, 67, 1005, 1006, 1112, 1167] {
            assert_eq!(
                destination_error(&std::io::Error::from_raw_os_error(code)),
                FOLDER_MISSING
            );
        }
        for kind in [IoError::ReadOnlyFilesystem, IoError::PermissionDenied] {
            assert_eq!(destination_error(&kind.into()), FOLDER_UNWRITABLE);
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn full_destination_during_a_remote_read_reports_local_storage_failure() {
        let op = Operator::new(opendal::services::Memory::default()).unwrap();
        let digest = hash(b"checked");
        op.write(&digest, b"checked".to_vec()).await.unwrap();
        let mut full = File::options().write(true).open("/dev/full").unwrap();
        assert_eq!(
            parts::download(&op, &digest, &mut full, || Ok(None))
                .await
                .unwrap_err(),
            FOLDER_FULL
        );
    }

    #[tokio::test]
    async fn copy_retry_download_and_corruption_are_checked() {
        let op = Operator::new(opendal::services::Memory::default()).unwrap();
        let data = b"institution archive".to_vec();
        let digest = hash(&data);
        put(&op, data.clone(), &digest).await.unwrap();
        put(&op, data.clone(), &digest).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Bibliothèque São José");
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("Cópia recuperada.age");
        get(&op, &digest, &path).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), data);
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        let original_permissions = permissions.clone();
        permissions.set_readonly(true);
        std::fs::set_permissions(&path, permissions).unwrap();
        // An occupied path can be reported even if the remote object is unavailable.
        assert!(
            get(&op, &"0".repeat(64), &path)
                .await
                .unwrap_err()
                .contains("already uses this name")
        );
        assert_eq!(std::fs::read(&path).unwrap(), data);
        std::fs::set_permissions(&path, original_permissions).unwrap();
        op.write(&digest, "different contents").await.unwrap();
        let second = dir.path().join("second.age");
        assert!(get(&op, &digest, &second).await.is_err());
        assert!(!second.exists());
        assert!(put(&op, data, &digest).await.is_err());
    }

    #[tokio::test]
    async fn recovery_reports_local_folder_failures_before_reading_remote_data() {
        let op = Operator::new(opendal::services::Memory::default()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Biblioteca São José");
        let output = folder.join("backup.elzevir.zst");
        let digest = hash(b"missing");
        assert_eq!(
            get(&op, &digest, &output).await.unwrap_err(),
            FOLDER_MISSING
        );
        std::fs::write(&folder, "keep me").unwrap();
        assert_eq!(
            get(&op, &digest, &output).await.unwrap_err(),
            FOLDER_MISSING
        );
        assert_eq!(std::fs::read_to_string(folder).unwrap(), "keep me");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn recovery_distinguishes_a_private_local_folder_from_webdav_access_denied() {
        use std::os::unix::fs::PermissionsExt as _;
        let op = Operator::new(opendal::services::Memory::default()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("private");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o000)).unwrap();
        let output = folder.join("copy.elzevir.zst");
        // A privileged test runner may bypass the mode bits.
        if output.symlink_metadata().unwrap_err().kind() == std::io::ErrorKind::PermissionDenied {
            assert_eq!(
                get(&op, &hash(b"missing"), &output).await.unwrap_err(),
                FOLDER_UNWRITABLE
            );
        }
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn initial_setup_requires_a_real_folder_response() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let route = axum::routing::any(|method: axum::http::Method| async move {
            assert_eq!(method.as_str(), "PROPFIND");
            StatusCode::UNAUTHORIZED
        });
        let service = axum::Router::new().route("/", route);
        let server = tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
        drop(rustls::crypto::ring::default_provider().install_default());
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let transport = HttpTransporter::new(WebdavTransport(Paced::new(
            opendal_http_transport_reqwest::ReqwestTransport::new(client),
        )));
        let folder = Webdav::default().endpoint(&endpoint);
        assert_eq!(check_folder(folder, transport).await.unwrap_err(), DENIED);
        server.abort();
    }

    fn folder<'a>(endpoint: &'a str, password: &'a str) -> Folder<'a> {
        Folder {
            endpoint,
            username: "user",
            password,
            bucket: None,
            replaces: None,
        }
    }

    #[test]
    fn initial_setup_refuses_plain_http_and_existing_settings() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(configure(root, &folder("http://example.org", "fixture")).is_err());
        assert!(!root.join(CREDENTIALS).exists());
        let existing = Target {
            endpoint: "https://example.org".into(),
            username: "user".into(),
            bucket: None,
            google: None,
            copy_daily_backups: true,
            large_daily_backups: false,
        };
        save_target(root, &existing, b"original").unwrap();
        assert!(configure(root, &folder(&existing.endpoint, "replacement")).is_err());
        assert_eq!(daily_binding(root), Some(existing.binding()));
        let credential = root
            .join(CREDENTIALS)
            .join(format!("webdav-{}", existing.binding()));
        assert_eq!(std::fs::read(credential).unwrap(), b"original");
    }

    #[test]
    fn daily_changes_preserve_credentials_and_reject_a_replaced_destination() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut folder = Target {
            endpoint: "https://example.org/first".into(),
            username: "library".into(),
            bucket: None,
            google: None,
            copy_daily_backups: false,
            large_daily_backups: false,
        };
        save_target(root, &folder, b"fixture").unwrap();
        let binding = folder.binding();
        set_daily(root, &binding, true).unwrap();
        assert_eq!(daily_binding(root).as_ref(), Some(&binding));
        assert!(set_daily(root, &binding, true).is_err());
        set_daily(root, &binding, false).unwrap();
        assert!(daily_binding(root).is_none());
        assert_eq!(
            std::fs::read(root.join(CREDENTIALS).join(format!("webdav-{binding}"))).unwrap(),
            b"fixture"
        );
        folder.endpoint.push_str("/other");
        save_target(root, &folder, b"second").unwrap();
        assert!(set_daily(root, &binding, true).is_err());
        assert!(daily_binding(root).is_none());
        assert_eq!(target(root).unwrap().binding(), folder.binding());
    }

    #[test]
    fn authorizing_a_folder_preserves_full_backup_creation() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::open_store(dir.path()).unwrap();
        let target = Target {
            endpoint: "https://example.org/dav".into(),
            username: "library".into(),
            bucket: None,
            google: None,
            copy_daily_backups: false,
            large_daily_backups: false,
        };
        save_target(dir.path(), &target, b"local-only").unwrap();
        let manifest = crate::backup_archive::create(
            dir.path(),
            "",
            &dir.path().join("snapshot.age"),
            Some(store.store.readers()),
        )
        .unwrap();
        assert!(manifest.entries.iter().all(|e| !e.name.contains("webdav")));
        let source = File::open(dir.path().join("snapshot.age")).unwrap();
        let mut file = tempfile::tempfile_in(dir.path()).unwrap();
        let control: crate::cancellation::Control = std::sync::Arc::new(|| false);
        let digest = parts::stage(source, &mut file, LIMIT, &control).unwrap();
        let verified = crate::backup_archive::verify_staged(
            &mut file,
            elzevir_panel::BackupFormat::Age,
            dir.path(),
            control,
        )
        .unwrap();
        assert_eq!(manifest.id, verified.id);
        assert_eq!(hash(&bounded(file).unwrap()), digest);
    }

    #[test]
    fn recovery_uses_the_reviewed_account_and_folder() {
        let dir = tempfile::tempdir().unwrap();
        let id = "f".repeat(32);
        let digest = hash(b"backup");
        let receipt = Receipt {
            format: elzevir_panel::BackupFormat::Age,
            binding: "first".into(),
            sha256: digest.clone(),
            made: None,
            labelled: false,
        };
        std::fs::write(
            dir.path().join(format!("webdav-copy-{id}.json")),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();
        assert_eq!(copies(dir.path(), "first").first().unwrap().0, id);
        assert!(copies(dir.path(), "second").is_empty());
        assert_eq!(
            recovery_receipt(dir.path(), &id, "first").unwrap().sha256,
            digest
        );
        assert!(recovery_receipt(dir.path(), &id, "second").is_err());
        assert!(recovery_receipt(dir.path(), "../escaped", "first").is_err());
    }

    #[test]
    fn folder_and_size_limits_are_checked_before_transfer() {
        let t = Target {
            endpoint: "https://user:secret@example.org/files".into(),
            username: "library".into(),
            bucket: None,
            google: None,
            copy_daily_backups: false,
            large_daily_backups: false,
        };
        assert!(t.validate().is_err());
        let f = tempfile::tempfile().unwrap();
        f.set_len(PART + 1).unwrap();
        assert!(bounded(f).is_err());
        assert!(validate_digest("../backup").is_err());
    }
}

#[cfg(test)]
mod interrupted_download;

#[cfg(test)]
mod interrupted_upload;

#[cfg(test)]
mod large_tests;

#[cfg(test)]
mod bucket_tests;
