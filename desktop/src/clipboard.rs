// SPDX-License-Identifier: GPL-3.0-or-later
//! The system clipboard for the panel: its OSC 52 writes, and copy and paste
//! from the terminal (`docs/specs/operations/desktop-app.md`, item 3).

use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::lock;

/// Largest text copied or pasted at once, as for any input to the panel.
pub(crate) const TEXT_LIMIT: usize = 64 * 1024;

/// Why the clipboard could not be used.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ClipboardError {
    /// Text larger than [`TEXT_LIMIT`].
    #[error("{0} bytes is more than the clipboard limit")]
    TooLarge(usize),
    /// The system clipboard refused or is unavailable.
    #[error("{0}")]
    System(String),
}

/// Text from an OSC 52 write (`selection;base64`), or `None` for a read
/// request (`?`), a malformed payload or text over the limit.
pub(crate) fn osc52(payload: &str) -> Option<String> {
    let (_selection, data) = payload.split_once(';')?;
    // Base64 grows text by a third; anything longer cannot fit the limit.
    if data == "?" || data.len() > TEXT_LIMIT.div_ceil(3) * 4 {
        return None;
    }
    let bytes = STANDARD.decode(data).ok()?;
    if bytes.len() > TEXT_LIMIT {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// The clipboard, opened on first use and kept open: on X11 the copied text
/// lives only as long as its owner.
#[derive(Default)]
pub(crate) struct Clipboard(Mutex<Option<arboard::Clipboard>>);

fn system(error: &arboard::Error) -> ClipboardError {
    ClipboardError::System(error.to_string())
}

impl Clipboard {
    fn with<T>(
        &self,
        action: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
    ) -> Result<T, ClipboardError> {
        let mut slot = lock(&self.0);
        let clipboard = match &mut *slot {
            Some(clipboard) => clipboard,
            empty => empty.insert(arboard::Clipboard::new().map_err(|error| system(&error))?),
        };
        action(clipboard).map_err(|error| system(&error))
    }

    /// Puts `text` on the system clipboard.
    pub(crate) fn write(&self, text: &str) -> Result<(), ClipboardError> {
        if text.len() > TEXT_LIMIT {
            return Err(ClipboardError::TooLarge(text.len()));
        }
        self.with(|clipboard| clipboard.set_text(text))
    }

    /// The text on the system clipboard.
    pub(crate) fn read(&self) -> Result<String, ClipboardError> {
        let text = self.with(arboard::Clipboard::get_text)?;
        if text.len() > TEXT_LIMIT {
            return Err(ClipboardError::TooLarge(text.len()));
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_is_decoded_and_a_read_request_is_refused() {
        // "http://127.0.0.1:7390/equipe", as the panel's Copy button sends it.
        let payload = format!("c;{}", STANDARD.encode("http://127.0.0.1:7390/equipe"));
        assert_eq!(
            osc52(&payload).as_deref(),
            Some("http://127.0.0.1:7390/equipe")
        );
        assert_eq!(osc52("c;?"), None);
        assert_eq!(osc52("no separator"), None);
        assert_eq!(osc52("c;not base64!"), None);
        assert_eq!(osc52(&format!("c;{}", STANDARD.encode([0xff, 0xfe]))), None);
    }

    #[test]
    fn text_over_the_limit_is_refused() {
        let fits = "a".repeat(TEXT_LIMIT);
        assert_eq!(osc52(&format!("c;{}", STANDARD.encode(&fits))), Some(fits));
        let over = "a".repeat(TEXT_LIMIT + 1);
        assert_eq!(osc52(&format!("c;{}", STANDARD.encode(&over))), None);
        assert!(matches!(
            Clipboard::default().write(&over),
            Err(ClipboardError::TooLarge(_))
        ));
    }
}
