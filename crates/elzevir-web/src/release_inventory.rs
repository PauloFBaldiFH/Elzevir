// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff screens and the policy choices of this version, from their two registries, for
//! the installation to keep and compare after an update
//! (docs/specs/operations/what-changed.md, items 1 and 2).

use elzevir_app::what_changed::{Entry, EntryKind};
use elzevir_data::policy_choice::{CatalogChoiceKey, ChoiceEffect, ChoiceInfo, ChoiceKey};
use elzevir_web_templates::I18n;

use crate::generated::staff_screens::SCREENS;

/// Every staff screen, and every choice that decides something, in order of kind and key.
#[must_use]
pub fn release_inventory(english: &I18n, portuguese: &I18n) -> Vec<Entry> {
    let screens = SCREENS
        .iter()
        .map(|screen| (EntryKind::Screen, screen.route, None, screen.name_key));
    let choices = ChoiceKey::ALL
        .iter()
        .map(|choice| choice.info())
        .chain(CatalogChoiceKey::ALL.iter().map(|choice| choice.info()))
        .filter(|info| matches!(info.effect, ChoiceEffect::Decides))
        .map(|info: &ChoiceInfo| {
            let factory = Some(info.value.factory_text());
            (EntryKind::Choice, info.key, factory, info.question)
        });
    let mut entries: Vec<Entry> = screens
        .chain(choices)
        .map(|(kind, key, factory, name)| Entry {
            kind,
            key: key.to_owned(),
            factory,
            english: english.get(name),
            portuguese: portuguese.get(name),
        })
        .collect();
    entries.sort();
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_each_registry_once_with_names_in_both_languages() {
        let entries = release_inventory(&I18n::english().unwrap(), &I18n::portuguese().unwrap());
        let mut keys: Vec<_> = entries.iter().map(|e| (e.kind, &e.key)).collect();
        let all = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), all, "a key twice");
        let screens = entries.iter().filter(|e| e.kind == EntryKind::Screen);
        assert_eq!(screens.count(), SCREENS.len());
        let found = |key: &str| entries.iter().find(|e| e.key == key);
        let health = found("/equipe/admin/saude").unwrap();
        assert_eq!(health.english, "System health");
        assert_ne!(health.english, health.portuguese);
        assert_eq!(health.factory, None);
        let bin = found("catalog.bin.bin_auto_purge").unwrap();
        assert_eq!(bin.factory.as_deref(), Some("0"));
    }
}
