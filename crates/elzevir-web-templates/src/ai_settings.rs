// SPDX-License-Identifier: GPL-3.0-or-later
//! Public labels for the administrator's selection. No connection details.
use crate::I18n;
use askama::Template;

/// One approved provider and model combination.
pub struct CaptureOption {
    /// Fingerprint of the host configuration.
    pub id: String,
    /// Public name.
    pub provider: String,
    /// API format.
    pub protocol: String,
    /// Photograph reader.
    pub vision: String,
    /// Optional missing-field reader.
    pub text: Option<String>,
    /// Total timeout in seconds.
    pub seconds: u64,
}

/// The profile in service and the selection for the next start.
#[derive(Template)]
#[template(path = "staff_ai_settings.html")]
pub struct StaffCaptureSettings<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token.
    pub csrf: &'a str,
    /// Committed revision.
    pub revision: i64,
    /// Current reader.
    pub active: Option<&'a CaptureOption>,
    /// Offered profiles.
    pub profiles: &'a [CaptureOption],
    /// Selected fingerprint or off.
    pub selected: &'a str,
    /// The saved profile is no longer available.
    pub missing: bool,
    /// A selection was saved.
    pub saved: bool,
}
