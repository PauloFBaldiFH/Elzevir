// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of a vendor at its SFTP server
//! (docs/specs/acquisitions/edifact.md, items 91 to 98).
//!
//! Koha: `Koha/File/Transport/SFTP.pm`.

use std::sync::{Arc, Mutex, PoisonError};

use elzevir_app::edi::{SecretKind, ServerTrouble as Trouble};
use russh::client::{self, AuthResult, KeyboardInteractiveAuthResponse};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, decode_secret_key};
use russh::{ChannelMsg, Disconnect, MethodKind};
use russh_sftp::client::RawSftpSession;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::protocol::{FileAttributes, OpenFlags, SftpHandle, StatusCode};

use super::{Entrance, Listed, MAX_LISTED, SILENCE};

/// How much is asked for or sent at once: what every server takes.
const CHUNK: u32 = 32 * 1024;
/// How many times a server may ask something else for the password.
const MAX_ASKED: usize = 3;

/// Somebody at a server who looks at its key before anything else is said.
struct Door {
    /// The key a person confirmed.
    confirmed: Option<String>,
    /// The key that answered.
    answered: Arc<Mutex<Option<String>>>,
}

impl client::Handler for Door {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        // No certificate is asked for, so none comes.
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            return Ok(false);
        };
        let found = key.fingerprint(HashAlg::Sha256).to_string();
        let same = self.confirmed.as_ref() == Some(&found);
        *self.answered.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
        Ok(same)
    }
}

/// An SFTP server that let the library in.
pub(super) struct Sftp {
    ssh: client::Handle<Door>,
    files: RawSftpSession,
}

impl Sftp {
    /// Goes in at `server`, whose key has to be the one a person confirmed.
    pub(super) async fn open(server: &Entrance) -> Result<Self, Trouble> {
        let mut config = client::Config::default();
        config.inactivity_timeout = Some(SILENCE);
        config.nodelay = true;
        let answered = Arc::new(Mutex::new(None));
        let door = Door {
            confirmed: server.host_key.clone(),
            answered: Arc::clone(&answered),
        };
        let address = (server.details.host.as_str(), server.details.port);
        let going = client::connect(Arc::new(config), address, door);
        let went = tokio::time::timeout(SILENCE, going).await;
        let Ok(Ok(mut ssh)) = went else {
            let key = answered
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            return Err(match key {
                Some(key) if server.host_key.as_ref() != Some(&key) => Trouble::Key(key),
                _ => Trouble::Silent,
            });
        };
        tokio::time::timeout(SILENCE, enter(&mut ssh, server))
            .await
            .unwrap_or(Err(Trouble::Silent))?;
        let files = tokio::time::timeout(SILENCE, files(&ssh))
            .await
            .unwrap_or(Err(Trouble::Silent))?;
        Ok(Self { ssh, files })
    }

    /// Opens a directory.
    async fn directory(&self, directory: &str) -> Result<SftpHandle, Trouble> {
        let at = if directory.is_empty() { "." } else { directory };
        Ok(self.files.opendir(at).await.map_err(trouble)?.handle)
    }

    /// Whether the directory is there.
    pub(super) async fn there(&self, directory: &str) -> Result<(), Trouble> {
        let handle = self.directory(directory).await?;
        self.files.close(handle).await.map_err(trouble)?;
        Ok(())
    }

    /// The files of a directory, without what is inside its directories.
    pub(super) async fn list(&self, directory: &str) -> Result<Vec<Listed>, Trouble> {
        let handle = self.directory(directory).await?;
        let mut found = Vec::new();
        let read = loop {
            match self.files.readdir(handle.clone()).await {
                Ok(some) => found.extend(some.files),
                Err(SftpError::Status(end)) if end.status_code == StatusCode::Eof => break Ok(()),
                Err(error) => break Err(trouble(error)),
            }
            if found.len() > MAX_LISTED {
                break Err(Trouble::TooMany);
            }
        };
        self.files.close(handle).await.map_err(trouble)?;
        read?;
        Ok((found.into_iter())
            // A server that does not say what an entry is has it tried as a file.
            .filter(|one| one.attrs.permissions.is_none() || one.attrs.file_type().is_file())
            .filter_map(|one| {
                let name = std::str::from_utf8(one.filename.as_bytes()).ok()?;
                Some(Listed {
                    name: name.to_owned(),
                    changed: one.attrs.mtime.map(i64::from),
                })
            })
            .collect())
    }

    /// A file; `None` when it has more than `most` bytes.
    pub(super) async fn read(
        &self,
        (directory, name): (&str, &str),
        most: usize,
    ) -> Result<Option<Vec<u8>>, Trouble> {
        let path = joined(directory, name);
        let opening = self
            .files
            .open(path, OpenFlags::READ, FileAttributes::empty());
        let handle = opening.await.map_err(trouble)?.handle;
        let mut bytes = Vec::new();
        let read = loop {
            let from = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
            match self.files.read(handle.clone(), from, CHUNK).await {
                // Nothing more without saying that it is the end would go on for ever.
                Ok(some) if some.data.is_empty() => break Err(Trouble::File),
                Ok(some) => bytes.extend(some.data),
                Err(SftpError::Status(end)) if end.status_code == StatusCode::Eof => break Ok(()),
                Err(error) => break Err(trouble(error)),
            }
            if bytes.len() > most {
                break Ok(());
            }
        };
        self.files.close(handle).await.map_err(trouble)?;
        read?;
        Ok((bytes.len() <= most).then_some(bytes))
    }

    /// Gives a file another name in its directory.
    pub(super) async fn rename(
        &self,
        directory: &str,
        (from, to): (&str, &str),
    ) -> Result<(), Trouble> {
        let (from, to) = (joined(directory, from), joined(directory, to));
        self.files.rename(from, to).await.map_err(trouble)?;
        Ok(())
    }

    /// Puts a file whole, over one of the same name.
    pub(super) async fn put(
        &self,
        (directory, name): (&str, &str),
        bytes: &[u8],
    ) -> Result<(), Trouble> {
        let writing = format!("{name}.tmp");
        let path = joined(directory, &writing);
        let flags = OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE;
        let opening = self.files.open(path, flags, FileAttributes::empty());
        let handle = opening.await.map_err(trouble)?.handle;
        let mut wrote = Ok(());
        let mut from = 0;
        for some in bytes.chunks(usize::try_from(CHUNK).unwrap_or(usize::MAX)) {
            let sent = self.files.write(handle.clone(), from, some.to_vec()).await;
            if let Err(error) = sent {
                wrote = Err(trouble(error));
                break;
            }
            from += u64::try_from(some.len()).unwrap_or_default();
        }
        // The server may only say here that it had no room.
        self.files.close(handle).await.map_err(trouble)?;
        wrote?;
        match self.rename(directory, (&writing, name)).await {
            // The protocol has no rename over a file that is there.
            Err(Trouble::File) => {
                let there = self.files.remove(joined(directory, name)).await;
                there.map_err(trouble)?;
                self.rename(directory, (&writing, name)).await
            }
            done => done,
        }
    }

    /// Goes out.
    pub(super) async fn leave(&mut self) {
        // The server is left either way.
        let leaving = self.ssh.disconnect(Disconnect::ByApplication, "", "en");
        let left = tokio::time::timeout(SILENCE, leaving).await;
        left.unwrap_or(Ok(())).unwrap_or_default();
    }
}

/// Says who the library is.
async fn enter(ssh: &mut client::Handle<Door>, server: &Entrance) -> Result<(), Trouble> {
    let user = server.details.user.as_str();
    let secret = server.secret.expose();
    let answer = match server.details.by {
        SecretKind::Password => {
            let answer = ssh.authenticate_password(user, secret).await;
            match answer.map_err(|_| Trouble::Silent)? {
                AuthResult::Failure {
                    remaining_methods, ..
                } if remaining_methods.contains(&MethodKind::KeyboardInteractive) => {
                    return asked(ssh, user, secret).await;
                }
                answer => answer,
            }
        }
        SecretKind::Key => {
            let key = decode_secret_key(secret, None).map_err(|_| Trouble::User)?;
            let hash = if key.algorithm().is_rsa() {
                let best = ssh.best_supported_rsa_hash().await;
                // A server that does not say takes the one that every other does.
                let best = best.map_err(|_| Trouble::Silent)?;
                best.flatten().or(Some(HashAlg::Sha256))
            } else {
                None
            };
            let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
            let answer = ssh.authenticate_publickey(user, key).await;
            answer.map_err(|_| Trouble::Silent)?
        }
    };
    if answer.success() {
        Ok(())
    } else {
        Err(Trouble::User)
    }
}

/// Gives the password to a server that asks for it as a question.
async fn asked(ssh: &mut client::Handle<Door>, user: &str, password: &str) -> Result<(), Trouble> {
    let mut answer = ssh
        .authenticate_keyboard_interactive_start(user, None)
        .await
        .map_err(|_| Trouble::Silent)?;
    for _ in 0..MAX_ASKED {
        let prompts = match answer {
            KeyboardInteractiveAuthResponse::Success => return Ok(()),
            KeyboardInteractiveAuthResponse::Failure { .. } => return Err(Trouble::User),
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => prompts,
        };
        // What is asked to be seen while it is typed is not a password.
        let said = (prompts.iter())
            .map(|one| {
                if one.echo {
                    String::new()
                } else {
                    password.to_owned()
                }
            })
            .collect();
        answer = ssh
            .authenticate_keyboard_interactive_respond(said)
            .await
            .map_err(|_| Trouble::Silent)?;
    }
    Err(Trouble::User)
}

/// Opens the files of a server that let the library in.
async fn files(ssh: &client::Handle<Door>) -> Result<RawSftpSession, Trouble> {
    let no_files = |_| Trouble::NoFiles;
    let mut channel = ssh.channel_open_session().await.map_err(no_files)?;
    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(no_files)?;
    loop {
        match channel.wait().await {
            Some(ChannelMsg::Success) => break,
            Some(ChannelMsg::WindowAdjusted { .. }) => {}
            _ => return Err(Trouble::NoFiles),
        }
    }
    let files = RawSftpSession::new(channel.into_stream());
    files.set_timeout(SILENCE.as_secs());
    files.init().await.map_err(|_| Trouble::NoFiles)?;
    Ok(files)
}

/// The path of a file of a directory.
fn joined(directory: &str, name: &str) -> String {
    match directory {
        "" => name.to_owned(),
        _ if directory.ends_with('/') => format!("{directory}{name}"),
        _ => format!("{directory}/{name}"),
    }
}

/// What `error` is: of the one file, or of everything.
fn trouble(error: SftpError) -> Trouble {
    match error {
        SftpError::Status(status)
            if !matches!(
                status.status_code,
                StatusCode::NoConnection | StatusCode::ConnectionLost
            ) =>
        {
            Trouble::File
        }
        _ => Trouble::Silent,
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::edi::{ServerDetails, ServerSecret};
    use russh::keys::{Algorithm, EcdsaCurve, PrivateKey};

    use super::super::vendor_server::{Asks, PASSWORD, USER, VendorServer};
    use super::*;

    fn at(server: &VendorServer) -> Entrance {
        Entrance {
            details: ServerDetails {
                host: "127.0.0.1".into(),
                port: server.port,
                user: USER.into(),
                ..ServerDetails::default()
            },
            secret: ServerSecret::new(SecretKind::Password, PASSWORD).unwrap(),
            host_key: Some(server.host_key.clone()),
        }
    }

    fn with_key(server: &VendorServer, key: &PrivateKey) -> Entrance {
        let text = key.to_openssh(russh::keys::ssh_key::LineEnding::LF);
        let mut entrance = at(server);
        entrance.details.by = SecretKind::Key;
        entrance.secret = ServerSecret::new(SecretKind::Key, &text.unwrap()).unwrap();
        entrance
    }

    async fn refused(server: &Entrance) -> Trouble {
        Sftp::open(server).await.err().unwrap()
    }

    #[tokio::test]
    async fn a_key_nobody_confirmed_is_shown_and_the_user_is_not_said() {
        let vendor = VendorServer::start(Asks::Password, Algorithm::Ed25519).await;
        let mut server = at(&vendor);
        for confirmed in [None, Some("SHA256:outra".to_owned())] {
            server.host_key = confirmed;
            assert_eq!(
                refused(&server).await,
                Trouble::Key(vendor.host_key.clone())
            );
        }
        assert!(vendor.shelf.lock().unwrap().came.is_empty());
    }

    #[tokio::test]
    async fn each_kind_of_key_and_each_way_to_say_the_password_goes_in() {
        for algorithm in [
            Algorithm::Ed25519,
            Algorithm::Ecdsa {
                curve: EcdsaCurve::NistP256,
            },
            Algorithm::Rsa { hash: None },
        ] {
            let vendor = VendorServer::start(Asks::Password, algorithm).await;
            Sftp::open(&at(&vendor)).await.unwrap().leave().await;
        }
        let vendor = VendorServer::start(Asks::Question, Algorithm::Ed25519).await;
        Sftp::open(&at(&vendor)).await.unwrap().leave().await;
        let mut wrong = at(&vendor);
        wrong.secret = ServerSecret::new(SecretKind::Password, "outra").unwrap();
        assert_eq!(refused(&wrong).await, Trouble::User);
    }

    #[tokio::test]
    async fn a_private_key_goes_in_and_another_does_not() {
        for algorithm in [Algorithm::Ed25519, Algorithm::Rsa { hash: None }] {
            let key = PrivateKey::random(&mut rand::rng(), algorithm).unwrap();
            let asks = Asks::Key(Box::new(key.public_key().clone()));
            let vendor = VendorServer::start(asks, Algorithm::Ed25519).await;
            assert_eq!(refused(&at(&vendor)).await, Trouble::User);
            let good = with_key(&vendor, &key);
            Sftp::open(&good).await.unwrap().leave().await;
            let other = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
            assert_eq!(refused(&with_key(&vendor, &other)).await, Trouble::User);
        }
    }

    #[tokio::test]
    async fn files_are_listed_read_renamed_and_put_over_themselves() {
        let vendor = VendorServer::start(Asks::Password, Algorithm::Ed25519).await;
        let large = vec![7; 100_000];
        vendor.put("/entrada/a.CEQ", &large);
        vendor.put("/fora.CEQ", b"x");
        let mut sftp = Sftp::open(&at(&vendor)).await.unwrap();
        let listed = sftp.list("/entrada").await.unwrap();
        let names: Vec<_> = listed.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["a.CEQ"]);
        // No directory among the files of where the user is let in.
        assert_eq!(sftp.list("").await.unwrap().len(), 1);
        assert_eq!(sftp.list("nada").await, Err(Trouble::File));
        assert_eq!(sftp.there("nada").await, Err(Trouble::File));
        assert_eq!(sftp.there("/saida").await, Ok(()));
        let read = sftp.read(("/entrada", "a.CEQ"), 100_000).await.unwrap();
        assert_eq!(read, Some(large));
        assert_eq!(sftp.read(("/entrada", "a.CEQ"), 99_999).await, Ok(None));
        sftp.rename("/entrada", ("a.CEQ", "a.EEQ")).await.unwrap();
        for bytes in [&b"first"[..], b"again"] {
            sftp.put(("saida", "ordr1-1.CEP"), bytes).await.unwrap();
        }
        assert_eq!(
            vendor.names(),
            ["/entrada/a.EEQ", "/fora.CEQ", "/saida/ordr1-1.CEP"]
        );
        assert_eq!(
            vendor.shelf.lock().unwrap().files["/saida/ordr1-1.CEP"],
            b"again"
        );
        sftp.leave().await;
    }

    #[tokio::test]
    async fn nobody_at_the_address_is_told() {
        let vendor = VendorServer::start(Asks::Password, Algorithm::Ed25519).await;
        let server = at(&vendor);
        drop(vendor);
        tokio::task::yield_now().await;
        assert_eq!(refused(&server).await, Trouble::Silent);
    }
}
