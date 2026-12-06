// SPDX-License-Identifier: GPL-3.0-or-later
//! The terminal panel in a pseudo-terminal: the existing `elzevir panel`,
//! unchanged, with xterm.js in the bar webview as its terminal (ADR 0010).

use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// The spike opens the demonstration, which never opens institution data.
const ARGUMENTS: [&str; 2] = ["panel", "--demo"];

/// Bytes read from the pseudo-terminal at a time.
const READ_BUFFER: usize = 16 * 1024;

/// Largest input accepted at once: typed keys, mouse reports or a paste.
const INPUT_LIMIT: usize = 64 * 1024;

/// Largest terminal side accepted, in cells.
const MAX_CELLS: u16 = 1000;

/// Why the panel could not be opened or reached.
#[derive(Debug, thiserror::Error)]
pub(crate) enum PanelError {
    /// No `elzevir` program was found.
    #[error("the elzevir program was not found; set ELZEVIR_BIN or put it next to this program")]
    MissingProgram,
    /// A panel is already running in this window.
    #[error("the panel is already open")]
    AlreadyOpen,
    /// There is no panel to write to or resize.
    #[error("the panel is not open")]
    NotOpen,
    /// A size outside 1 to 1000 cells.
    #[error("terminal size {columns}x{rows} is out of range")]
    Size {
        /// Requested columns.
        columns: u16,
        /// Requested rows.
        rows: u16,
    },
    /// Input larger than [`INPUT_LIMIT`].
    #[error("input of {0} bytes is too large")]
    InputTooLarge(usize),
    /// The pseudo-terminal could not be created, resized or started.
    #[error("pseudo-terminal: {0}")]
    Terminal(String),
    /// Writing to the panel or starting a thread failed.
    #[error("panel: {0}")]
    Io(#[from] std::io::Error),
}

impl serde::Serialize for PanelError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

/// `portable-pty` reports `anyhow` errors; the window only shows their text.
#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(terminal)`, which passes the error by value"
)]
fn terminal(error: impl ToString) -> PanelError {
    PanelError::Terminal(error.to_string())
}

/// Terminal size in cells, checked against [`MAX_CELLS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Size(PtySize);

impl Size {
    /// A size of `columns` by `rows`, each from 1 to 1000.
    pub(crate) fn new(columns: u16, rows: u16) -> Result<Self, PanelError> {
        let valid = 1..=MAX_CELLS;
        if !valid.contains(&columns) || !valid.contains(&rows) {
            return Err(PanelError::Size { columns, rows });
        }
        Ok(Self(PtySize {
            rows,
            cols: columns,
            pixel_width: 0,
            pixel_height: 0,
        }))
    }
}

struct Session {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
}

/// The one panel session of the window, if open.
#[derive(Default)]
pub(crate) struct Panel {
    session: Arc<Mutex<Option<Session>>>,
}

impl Panel {
    fn lock(&self) -> MutexGuard<'_, Option<Session>> {
        // A panicked holder leaves at most a closed session behind.
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts `program panel --demo` in a new pseudo-terminal. `output`
    /// receives what the panel draws; `closed` runs once after it exits.
    pub(crate) fn open(
        &self,
        program: &Path,
        size: Size,
        mut output: impl FnMut(&[u8]) + Send + 'static,
        closed: impl FnOnce() + Send + 'static,
    ) -> Result<(), PanelError> {
        // Held until the session is stored, so the waiting thread below cannot
        // look for it earlier, even when the panel exits at once.
        let mut slot = self.lock();
        if slot.is_some() {
            return Err(PanelError::AlreadyOpen);
        }
        let pair = native_pty_system().openpty(size.0).map_err(terminal)?;
        let mut command = CommandBuilder::new(program);
        command.args(ARGUMENTS);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        let mut child = pair.slave.spawn_command(command).map_err(terminal)?;
        // The child keeps its own handle; ours would keep the terminal open
        // after the panel exits.
        drop(pair.slave);
        let mut killer = child.clone_killer();
        let started = (|| {
            let mut reader = pair.master.try_clone_reader().map_err(terminal)?;
            let writer = pair.master.take_writer().map_err(terminal)?;
            thread::Builder::new()
                .name("elzevir-panel-output".into())
                .spawn(move || {
                    let mut buffer = vec![0; READ_BUFFER];
                    // Ends when the pseudo-terminal closes; an error means the same.
                    while let Ok(read @ 1..) = reader.read(&mut buffer) {
                        if let Some(bytes) = buffer.get(..read) {
                            output(bytes);
                        }
                    }
                })?;
            let session = Arc::clone(&self.session);
            thread::Builder::new()
                .name("elzevir-panel-wait".into())
                .spawn(move || {
                    // The exit status does not matter: the window only needs
                    // to know that the panel closed.
                    drop(child.wait());
                    // Dropping the master closes the pseudo-console, which also
                    // ends the reader on Windows versions before 24H2.
                    drop(
                        session
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .take(),
                    );
                    closed();
                })?;
            Ok::<_, PanelError>(writer)
        })();
        match started {
            Ok(writer) => {
                *slot = Some(Session {
                    master: pair.master,
                    writer,
                    killer,
                });
                Ok(())
            }
            Err(error) => {
                // Best effort: the panel has no terminal to draw on anyway.
                drop(killer.kill());
                Err(error)
            }
        }
    }

    /// Sends keys, mouse reports or pasted text to the panel.
    pub(crate) fn write(&self, data: &str) -> Result<(), PanelError> {
        if data.len() > INPUT_LIMIT {
            return Err(PanelError::InputTooLarge(data.len()));
        }
        let mut slot = self.lock();
        let session = slot.as_mut().ok_or(PanelError::NotOpen)?;
        session.writer.write_all(data.as_bytes())?;
        session.writer.flush()?;
        Ok(())
    }

    /// Tells the panel the terminal changed size.
    pub(crate) fn resize(&self, size: Size) -> Result<(), PanelError> {
        let slot = self.lock();
        let session = slot.as_ref().ok_or(PanelError::NotOpen)?;
        session.master.resize(size.0).map_err(terminal)
    }

    /// Ends the panel when the window closes. The server is not affected.
    pub(crate) fn close(&self) {
        if let Some(mut session) = self.lock().take() {
            // Best effort: the panel may already have exited.
            drop(session.killer.kill());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_outside_one_to_a_thousand_cells_are_refused() {
        assert!(Size::new(80, 24).is_ok());
        assert!(Size::new(1, 1).is_ok());
        assert!(Size::new(1000, 1000).is_ok());
        assert!(matches!(Size::new(0, 24), Err(PanelError::Size { .. })));
        assert!(matches!(Size::new(80, 1001), Err(PanelError::Size { .. })));
    }

    #[test]
    fn a_closed_panel_refuses_input_and_oversized_input_is_refused_first() {
        let panel = Panel::default();
        assert!(matches!(panel.write("q"), Err(PanelError::NotOpen)));
        let paste = "x".repeat(INPUT_LIMIT + 1);
        assert!(matches!(
            panel.write(&paste),
            Err(PanelError::InputTooLarge(_))
        ));
        assert!(matches!(
            panel.resize(Size::new(80, 24).unwrap()),
            Err(PanelError::NotOpen)
        ));
        panel.close();
    }
}
