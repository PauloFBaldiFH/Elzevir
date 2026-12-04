// SPDX-License-Identifier: GPL-3.0-or-later
//! Native fields shared by bibliographic capture and catalog review.

use crate::catalog::AgentKind;

/// Descriptive evidence about one Work and Instance, without local identifiers or commands.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct CaptureFields {
    /// Preferred Work title, if observed.
    pub work_title: Option<String>,
    /// Work contributors in evidence order, with their native agent classes.
    pub contributions: Vec<(AgentKind, String)>,
    /// Instance ISBNs as supplied by this stage.
    pub isbns: Vec<String>,
}
