// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of a vendor at its FTP server, where everything goes in the open
//! (docs/specs/acquisitions/edifact.md, items 91 and 94 to 98).
//!
//! Koha: `Koha/File/Transport/FTP.pm`.

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs as _};

use elzevir_app::edi::{ServerKind, ServerTrouble as Trouble};
use suppaftp::list::ListParser;
use suppaftp::types::FileType;
use suppaftp::{FtpError, FtpStream, Status};

use super::{Entrance, Listed, MAX_LISTED, SILENCE};

/// Most bytes of the list of a directory.
const MAX_LIST: u64 = 2 * 1024 * 1024;

/// An FTP server that let the library in.
pub(super) struct Ftp {
    stream: FtpStream,
    /// Where the user is let in.
    home: String,
}

/// A line to `address` that does not wait for ever.
fn line(address: SocketAddr) -> std::io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(&address, SILENCE)?;
    stream.set_read_timeout(Some(SILENCE))?;
    stream.set_write_timeout(Some(SILENCE))?;
    Ok(stream)
}

impl Ftp {
    /// Goes in at `server`.
    pub(super) fn open(server: &Entrance) -> Result<Self, Trouble> {
        let details = &server.details;
        let addresses = (details.host.as_str(), details.port).to_socket_addrs();
        let addresses = addresses.map_err(|_| Trouble::Silent)?;
        let stream = (addresses.into_iter())
            .find_map(|address| line(address).ok())
            .ok_or(Trouble::Silent)?;
        let stream = FtpStream::connect_with_stream(stream).map_err(|_| Trouble::Silent)?;
        let mut stream = if details.kind == ServerKind::FtpActive {
            stream.active_mode(SILENCE)
        } else {
            stream
                .passive_stream_builder(|address| line(address).map_err(FtpError::ConnectionError))
        };
        // The files are at the server itself, whatever address it says for them.
        stream.set_passive_nat_workaround(true);
        stream
            .login(details.user.as_str(), server.secret.expose())
            .map_err(|error| match trouble(&error) {
                Trouble::File => Trouble::User,
                other => other,
            })?;
        stream
            .transfer_type(FileType::Binary)
            .map_err(|error| trouble(&error))?;
        let home = stream.pwd().map_err(|error| trouble(&error))?;
        Ok(Self { stream, home })
    }

    /// Goes to a directory, from where the user is let in.
    pub(super) fn there(&mut self, directory: &str) -> Result<(), Trouble> {
        self.stream
            .cwd(&self.home)
            .and_then(|()| match directory {
                "" => Ok(()),
                _ => self.stream.cwd(directory),
            })
            .map_err(|error| trouble(&error))
    }

    /// The files of a directory. When they changed is not said: the day comes with no year,
    /// or in the hours of who knows where.
    pub(super) fn list(&mut self, directory: &str) -> Result<Vec<Listed>, Trouble> {
        self.there(directory)?;
        let lines = self.lines("LIST")?;
        let read: Option<Vec<_>> = (lines.iter())
            .filter(|line| !line.starts_with("total "))
            .map(|line| {
                ListParser::parse_posix(line)
                    .or_else(|_| ListParser::parse_dos(line))
                    .ok()
            })
            .collect();
        let names = match read {
            Some(files) => (files.iter())
                .filter(|file| file.is_file())
                .map(|file| file.name().to_owned())
                .collect(),
            // A list written in a way of its own: the names alone, directories too.
            None => self.lines("NLST")?,
        };
        if names.len() > MAX_LISTED {
            return Err(Trouble::TooMany);
        }
        Ok((names.into_iter())
            .map(|name| Listed {
                name,
                changed: None,
            })
            .collect())
    }

    /// What the server answers to `command` by the channel of the files, line by line.
    fn lines(&mut self, command: &str) -> Result<Vec<String>, Trouble> {
        let open = [Status::AboutToSend, Status::AlreadyOpen];
        let asked = self.stream.custom_data_command(command, &open);
        let (_, stream) = match asked {
            Ok(asked) => asked,
            // How some servers say that the directory is empty.
            Err(FtpError::UnexpectedResponse(said)) if said.status == Status::FileUnavailable => {
                return Ok(Vec::new());
            }
            Err(error) => return Err(trouble(&error)),
        };
        let bytes = received(stream, MAX_LIST)?.ok_or(Trouble::TooMany)?;
        Ok((String::from_utf8_lossy(&bytes).lines())
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect())
    }

    /// A file; `None` when it has more than `most` bytes.
    pub(super) fn read(
        &mut self,
        (directory, name): (&str, &str),
        most: usize,
    ) -> Result<Option<Vec<u8>>, Trouble> {
        self.there(directory)?;
        let stream = self.stream.retr_as_stream(name);
        let stream = stream.map_err(|error| trouble(&error))?;
        received(stream, u64::try_from(most).unwrap_or(u64::MAX))
    }

    /// Gives a file another name in its directory.
    pub(super) fn rename(
        &mut self,
        directory: &str,
        (from, to): (&str, &str),
    ) -> Result<(), Trouble> {
        self.there(directory)?;
        self.stream
            .rename(from, to)
            .map_err(|error| trouble(&error))
    }

    /// Puts a file whole, over one of the same name.
    pub(super) fn put(
        &mut self,
        (directory, name): (&str, &str),
        bytes: &[u8],
    ) -> Result<(), Trouble> {
        self.there(directory)?;
        let writing = format!("{name}.tmp");
        let stream = self.stream.put_with_stream(&writing);
        let mut stream = stream.map_err(|error| trouble(&error))?;
        stream.write_all(bytes).map_err(|_| Trouble::Silent)?;
        stream.finish().map_err(|error| trouble(&error))?;
        if self.stream.rename(writing.as_str(), name).is_ok() {
            return Ok(());
        }
        // Not every server renames over a file that is there.
        let over = self.stream.rm(name);
        over.and_then(|()| self.stream.rename(writing.as_str(), name))
            .map_err(|error| trouble(&error))
    }

    /// Goes out.
    pub(super) fn leave(&mut self) {
        // The server is left either way.
        self.stream.quit().unwrap_or_default();
    }
}

/// What comes by the channel of the files; `None` when it has more than `most` bytes.
fn received<T: suppaftp::TlsStream>(
    mut stream: suppaftp::TransferStream<T>,
    most: u64,
) -> Result<Option<Vec<u8>>, Trouble> {
    let mut bytes = Vec::new();
    let read = (&mut stream)
        .take(most.saturating_add(1))
        .read_to_end(&mut bytes);
    read.map_err(|_| Trouble::Silent)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > most {
        // Dropping the channel stops the server, which answers that it was stopped.
        return Ok(None);
    }
    // A file that did not come whole is told here.
    stream.finish().map_err(|error| trouble(&error))?;
    Ok(Some(bytes))
}

/// What `error` is: of the one file, or of everything.
fn trouble(error: &FtpError) -> Trouble {
    match error {
        FtpError::UnexpectedResponse(said) if said.status != Status::NotAvailable => Trouble::File,
        _ => Trouble::Silent,
    }
}
