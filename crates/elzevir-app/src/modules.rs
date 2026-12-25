// SPDX-License-Identifier: GPL-3.0-or-later
//! Which modules this server has on (docs/specs/operations/modules.md, items 7 and 8).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use elzevir_data::module::{MODULES, Module};

/// The switches of one server, in memory. Every copy reads the same ones, so a change
/// applies everywhere from the next question.
#[derive(Debug, Clone)]
pub struct ModuleSwitches(Arc<[(Module, AtomicBool)]>);

impl Default for ModuleSwitches {
    /// What a library that never chose has.
    fn default() -> Self {
        Self(
            MODULES
                .iter()
                .map(|info| (info.module, AtomicBool::new(info.starts_on)))
                .collect(),
        )
    }
}

impl ModuleSwitches {
    /// Whether `module` is on.
    #[must_use]
    pub fn is_on(&self, module: Module) -> bool {
        self.0
            .iter()
            .any(|(each, on)| *each == module && on.load(Ordering::Acquire))
    }

    /// Switches `module` on or off, from the next question on.
    pub fn set(&self, module: Module, on: bool) {
        for (each, switch) in self.0.iter() {
            if *each == module {
                switch.store(on, Ordering::Release);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_copy_reads_the_same_switch() {
        let switches = ModuleSwitches::default();
        let copy = switches.clone();
        assert!(copy.is_on(Module::Repository));
        switches.set(Module::Repository, false);
        assert!(!copy.is_on(Module::Repository));
        assert!(ModuleSwitches::default().is_on(Module::Repository));
    }
}
