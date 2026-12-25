// SPDX-License-Identifier: GPL-3.0-or-later
//! The modules a library can switch off (docs/specs/operations/modules.md, ADR 0038).
//! The table comes from `data/elzevir/modules.json`.

pub use crate::generated::modules::{MODULES, Module};

/// What the registry declares of one module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModuleInfo {
    /// The module.
    pub module: Module,
    /// Its stable key.
    pub key: &'static str,
    /// Whether a library that never chose has it on.
    pub starts_on: bool,
    /// The hub of the staff interface that belongs to it alone.
    pub hub: &'static str,
    /// Its routes, as the router writes them.
    pub routes: &'static [&'static str],
    /// How the kinds of its commands in the audit log start.
    pub commands: &'static [&'static str],
}

impl Module {
    /// The module of the stable key `key`.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        MODULES
            .iter()
            .find(|info| info.key == key)
            .map(|info| info.module)
    }

    /// The module that `route`, as the router writes it, belongs to.
    #[must_use]
    pub fn of_route(route: &str) -> Option<Self> {
        MODULES
            .iter()
            .find(|info| info.routes.contains(&route))
            .map(|info| info.module)
    }

    /// The module that a command of the audit kind `kind` belongs to.
    #[must_use]
    pub fn of_command(kind: &str) -> Option<Self> {
        MODULES
            .iter()
            .find(|info| info.commands.iter().any(|start| kind.starts_with(start)))
            .map(|info| info.module)
    }

    /// The module that the hub `key` belongs to.
    #[must_use]
    pub fn of_hub(key: &str) -> Option<Self> {
        MODULES
            .iter()
            .find(|info| info.hub == key)
            .map(|info| info.module)
    }
}
