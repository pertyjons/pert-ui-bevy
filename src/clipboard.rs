//! Desktop clipboard service for `pert-ui` text controls.
//!
//! `bevy_clipboard` delivers text asynchronously, while
//! [`pert_ui::Clipboard::read_text`] must answer at once, so this adapter uses
//! the desktop clipboard directly.

use pert_ui::{Clipboard, ClipboardError};

/// Plain-text desktop clipboard, connected on first use.
///
/// The connection is kept, because on Linux the application that copied text
/// must keep serving it to others.
#[derive(Default)]
pub(crate) struct DesktopClipboard(Option<arboard::Clipboard>);

impl DesktopClipboard {
    fn service(&mut self) -> Result<&mut arboard::Clipboard, ClipboardError> {
        // A failed connection is not kept, so the next use tries again.
        let service = match self.0.take() {
            Some(service) => service,
            None => arboard::Clipboard::new().map_err(|error| classify(&error))?,
        };
        Ok(self.0.insert(service))
    }
}

impl Clipboard for DesktopClipboard {
    fn read_text(&mut self) -> Result<String, ClipboardError> {
        self.service()?.get_text().map_err(|error| match error {
            // Content that does not convert to UTF-8 is not text.
            arboard::Error::ConversionFailure => ClipboardError::NoText,
            error => classify(&error),
        })
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.service()?
            .set_text(text)
            .map_err(|error| classify(&error))
    }
}

/// Keeps every class that `arboard` distinguishes, and the description of the
/// rest.
pub(crate) fn classify(error: &arboard::Error) -> ClipboardError {
    match error {
        arboard::Error::ContentNotAvailable => ClipboardError::NoText,
        arboard::Error::ClipboardNotSupported => ClipboardError::Unavailable,
        arboard::Error::ClipboardOccupied => ClipboardError::Busy,
        arboard::Error::Unknown { description } => ClipboardError::Failed(description.clone()),
        error => ClipboardError::Failed(error.to_string()),
    }
}
