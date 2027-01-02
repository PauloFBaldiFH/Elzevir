// SPDX-License-Identifier: GPL-3.0-or-later
//! Invented servers of a vendor: an SFTP one with its files in memory, on this computer alone.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::{Algorithm, HashAlg, PrivateKey, PublicKey};
use russh::server::{Auth, ChannelOpenHandle, Msg, Response, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, MethodKind, MethodSet};
use russh_sftp::protocol::{
    Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, SftpString, Status, StatusCode,
};

pub(crate) mod ftp;

/// The files by their whole path, and what the server lets be done.
#[derive(Default)]
pub(crate) struct Shelf {
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    pub(crate) directories: Vec<String>,
    /// No file changes its name, as with a user who only reads.
    pub(crate) fixed: bool,
    /// Users that came, before they said the password.
    pub(crate) came: Vec<String>,
}

/// How the server asks who it is.
#[derive(Clone)]
pub(crate) enum Asks {
    Password,
    /// The password too, as the answer to a question.
    Question,
    Key(Box<PublicKey>),
}

pub(crate) const USER: &str = "biblioteca";
pub(crate) const PASSWORD: &str = "senha-inventada";

/// A server that runs until it is dropped.
pub(crate) struct VendorServer {
    pub(crate) port: u16,
    pub(crate) host_key: String,
    pub(crate) shelf: Arc<Mutex<Shelf>>,
    running: tokio::task::JoinHandle<()>,
}

impl Drop for VendorServer {
    fn drop(&mut self) {
        self.running.abort();
    }
}

impl VendorServer {
    pub(crate) async fn start(asks: Asks, algorithm: Algorithm) -> Self {
        let key = PrivateKey::random(&mut rand::rng(), algorithm).unwrap();
        let host_key = key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let mut config = russh::server::Config::default();
        config.auth_rejection_time = Duration::ZERO;
        config.keys = vec![key];
        let config = Arc::new(config);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let shelf = Arc::new(Mutex::new(Shelf {
            directories: vec!["/entrada".into(), "/saida".into()],
            ..Shelf::default()
        }));
        let kept = Arc::clone(&shelf);
        let running = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let visit = Visit {
                    asks: asks.clone(),
                    shelf: Arc::clone(&kept),
                    channel: None,
                };
                let config = Arc::clone(&config);
                tokio::spawn(async move {
                    if let Ok(session) = russh::server::run_stream(config, stream, visit).await {
                        session.await.unwrap_or_default();
                    }
                });
            }
        });
        Self {
            port,
            host_key,
            shelf,
            running,
        }
    }

    pub(crate) fn put(&self, path: &str, bytes: &[u8]) {
        self.shelf
            .lock()
            .unwrap()
            .files
            .insert(path.into(), bytes.into());
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.shelf.lock().unwrap().files.keys().cloned().collect()
    }
}

struct Visit {
    asks: Asks,
    shelf: Arc<Mutex<Shelf>>,
    channel: Option<Channel<Msg>>,
}

fn whether(good: bool) -> Auth {
    if good { Auth::Accept } else { Auth::reject() }
}

impl russh::server::Handler for Visit {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.shelf.lock().unwrap().came.push(user.to_owned());
        Ok(match self.asks {
            Asks::Password => whether(user == USER && password == PASSWORD),
            Asks::Question => Auth::Reject {
                proceed_with_methods: Some(MethodSet::from(&[MethodKind::KeyboardInteractive][..])),
                partial_success: false,
            },
            Asks::Key(_) => Auth::reject(),
        })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        if !matches!(self.asks, Asks::Question) {
            return Ok(Auth::reject());
        }
        let Some(mut said) = response else {
            return Ok(Auth::Partial {
                name: "".into(),
                instructions: "".into(),
                prompts: vec![("Password: ".into(), false)].into(),
            });
        };
        let good = said
            .next()
            .is_some_and(|one| one.as_ref() == PASSWORD.as_bytes());
        Ok(whether(user == USER && good))
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let good = matches!(&self.asks, Asks::Key(kept)
            if kept.key_data() == key.public_key.key_data());
        Ok(whether(user == USER && good))
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channel = Some(channel);
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        assert_eq!(name, "sftp");
        session.channel_success(id)?;
        let visit = FilesVisit {
            shelf: Arc::clone(&self.shelf),
            listed: BTreeSet::new(),
        };
        let channel = self.channel.take().unwrap();
        russh_sftp::server::run(channel.into_stream(), visit).await;
        Ok(())
    }
}

struct FilesVisit {
    shelf: Arc<Mutex<Shelf>>,
    /// The directories already read to the end.
    listed: BTreeSet<String>,
}

/// The whole path of what was asked for from where the user is let in.
fn whole(path: &[u8]) -> String {
    let path = std::str::from_utf8(path).unwrap();
    match path {
        "." => "/".to_owned(),
        _ if path.starts_with('/') => path.to_owned(),
        _ => format!("/{path}"),
    }
}

fn fine(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    }
}

impl russh_sftp::server::Handler for FilesVisit {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn open(
        &mut self,
        id: u32,
        path: SftpString,
        flags: OpenFlags,
        _attrs: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        let path = whole(path.as_bytes());
        let mut kept = self.shelf.lock().unwrap();
        if flags.contains(OpenFlags::CREATE) {
            let (directory, _) = path.rsplit_once('/').unwrap();
            if !directory.is_empty() && !kept.directories.iter().any(|one| one == directory) {
                return Err(StatusCode::NoSuchFile);
            }
            kept.files.insert(path.clone(), Vec::new());
        } else if !kept.files.contains_key(&path) {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(Handle {
            id,
            handle: SftpString::from(path).into(),
        })
    }

    async fn close(&mut self, id: u32, _handle: SftpHandle) -> Result<Status, Self::Error> {
        Ok(fine(id))
    }

    async fn read(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<Data, Self::Error> {
        let kept = self.shelf.lock().unwrap();
        let bytes = kept.files.get(&whole(handle.as_bytes())).unwrap();
        let from = usize::try_from(offset).unwrap();
        let some: Vec<u8> = (bytes.iter().copied().skip(from))
            .take(usize::try_from(len).unwrap())
            .collect();
        if some.is_empty() {
            return Err(StatusCode::Eof);
        }
        Ok(Data { id, data: some })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, Self::Error> {
        let mut kept = self.shelf.lock().unwrap();
        let bytes = kept.files.get_mut(&whole(handle.as_bytes())).unwrap();
        bytes.truncate(usize::try_from(offset).unwrap());
        bytes.extend(data);
        Ok(fine(id))
    }

    async fn opendir(&mut self, id: u32, path: SftpString) -> Result<Handle, Self::Error> {
        let path = whole(path.as_bytes());
        let there = self.shelf.lock().unwrap().directories.contains(&path);
        if path != "/" && !there {
            return Err(StatusCode::NoSuchFile);
        }
        self.listed.remove(&path);
        Ok(Handle {
            id,
            handle: SftpString::from(path).into(),
        })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, Self::Error> {
        let path = whole(handle.as_bytes());
        if !self.listed.insert(path.clone()) {
            return Err(StatusCode::Eof);
        }
        let inside = if path == "/" {
            path
        } else {
            format!("{path}/")
        };
        let kept = self.shelf.lock().unwrap();
        let name = |one: &String| {
            one.strip_prefix(&inside)
                .filter(|name| !name.is_empty() && !name.contains('/'))
                .map(str::to_owned)
        };
        let entry = |mode: u32| {
            let mut attrs = FileAttributes::empty();
            attrs.permissions = Some(mode);
            attrs.mtime = Some(1_767_000_000);
            attrs
        };
        let files = (kept.files.keys().filter_map(name)).map(|one| (one, entry(0o100_644)));
        let inner = (kept.directories.iter().filter_map(name)).map(|one| (one, entry(0o040_755)));
        Ok(Name {
            id,
            files: files
                .chain(inner)
                .map(|(one, attrs)| File::new(one, attrs))
                .collect(),
        })
    }

    async fn remove(&mut self, id: u32, path: SftpString) -> Result<Status, Self::Error> {
        let removed = (self.shelf.lock().unwrap().files).remove(&whole(path.as_bytes()));
        removed.map(|_| fine(id)).ok_or(StatusCode::NoSuchFile)
    }

    async fn rename(
        &mut self,
        id: u32,
        from: SftpString,
        to: SftpString,
    ) -> Result<Status, Self::Error> {
        let mut kept = self.shelf.lock().unwrap();
        let to = whole(to.as_bytes());
        if kept.fixed {
            return Err(StatusCode::PermissionDenied);
        }
        // As version 3 of the protocol says.
        if kept.files.contains_key(&to) {
            return Err(StatusCode::Failure);
        }
        let bytes = (kept.files.remove(&whole(from.as_bytes()))).ok_or(StatusCode::NoSuchFile)?;
        kept.files.insert(to, bytes);
        Ok(fine(id))
    }
}
