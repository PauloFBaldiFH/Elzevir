// SPDX-License-Identifier: GPL-3.0-or-later
//! The author table sections generation sees: managed sections shadow the startup file
//! (ADR 0025). A preview pins what it used so a later switch makes it stale.
use super::Profile;
use elzevir_domain::call_number::AuthorTable;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A managed section whose selected content failed verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the selected author table version failed verification")]
pub struct Unverified;

/// The latest committed selection of one managed section.
#[derive(Clone, Debug)]
pub struct Managed {
    /// Latest event of the section.
    pub revision: i64,
    /// Creation revision of the selected content, zero for a file baseline.
    pub version: i64,
    /// Digest recorded with the selected content.
    pub sha256: String,
    /// Library-supplied source label of the selected content.
    pub source: String,
    /// Edition or local revision label of the selected content.
    pub edition: String,
    /// Declared notation system of the selected content.
    pub system: Option<super::System>,
    /// The verified content, or why it cannot be used.
    pub table: Result<Arc<AuthorTable>, Unverified>,
}

/// Where generation reads a section from, for the settings inspection.
#[derive(Clone, Copy, Debug)]
pub enum Origin<'a> {
    /// The startup file.
    File,
    /// A managed selection, which may replace a file section with the same ID.
    Managed {
        /// The selection and its provenance.
        managed: &'a Managed,
        /// Whether the startup file also has this section.
        shadows: bool,
    },
    /// Neither source has the section.
    Absent,
}

/// One consistent view for a request: the startup file and every managed selection
/// read from a single committed snapshot.
#[derive(Clone, Debug, Default)]
pub struct Tables {
    file: Option<Arc<AuthorTable>>,
    managed: BTreeMap<String, Managed>,
}

impl Tables {
    /// The startup file alone, as before any takeover.
    #[must_use]
    pub fn file(file: Option<Arc<AuthorTable>>) -> Self {
        Self {
            file,
            managed: BTreeMap::new(),
        }
    }

    /// Add the selection of a managed section, read with the others.
    #[must_use]
    pub fn with_managed(mut self, section: String, managed: Managed) -> Self {
        self.managed.insert(section, managed);
        self
    }

    /// The baseline a reviewed upload to `section` replaces, chosen from this view:
    /// the selected managed version, the startup file section at first takeover, or none
    /// for a new section.
    ///
    /// # Errors
    /// [`Unverified`] when the managed selection failed verification; it must be rolled
    /// back to a verified version before anything is published over it.
    pub fn baseline<'a>(
        &'a self,
        section: &'a str,
    ) -> Result<super::preview::Baseline<'a>, Unverified> {
        use super::preview::Baseline;
        Ok(match self.managed.get(section) {
            Some(managed) => Baseline::Managed {
                section,
                revision: managed.revision,
                table: managed.table.as_deref().map_err(|e| *e)?,
            },
            None => match self.file.as_deref() {
                Some(file) if file.select(section).is_some() => Baseline::File(file),
                file => Baseline::New(file),
            },
        })
    }

    /// Whether any section can be selected at all.
    #[must_use]
    pub fn available(&self) -> bool {
        self.file.is_some() || !self.managed.is_empty()
    }

    /// The section a profile names. A managed section never falls back to the file.
    ///
    /// # Errors
    /// [`Unverified`] when the managed selection failed verification.
    pub fn section(&self, name: &str) -> Result<Option<&AuthorTable>, Unverified> {
        match self.managed.get(name) {
            Some(managed) => managed.table.as_deref().map(Some).map_err(|e| *e),
            None => Ok(self.file.as_deref().and_then(|file| file.select(name))),
        }
    }

    /// The source generation reads for `name`.
    #[must_use]
    pub fn origin(&self, name: &str) -> Origin<'_> {
        let file = self.file.as_deref().and_then(|file| file.select(name));
        match (self.managed.get(name), file) {
            (Some(managed), file) => Origin::Managed {
                managed,
                shadows: file.is_some(),
            },
            (None, Some(_)) => Origin::File,
            (None, None) => Origin::Absent,
        }
    }

    /// The declared system of the section `profile` reads, when its number rule was made
    /// for another one. A section without a declaration, such as the startup file, has
    /// nothing to compare.
    #[must_use]
    pub fn misfit(&self, profile: &Profile) -> Option<super::System> {
        let system = self.managed.get(&profile.table_name)?.system;
        system.filter(|_| profile.misfits(&profile.table_name, system))
    }

    /// Named sections from either source, in identifier order, without the default.
    #[must_use]
    pub fn names(&self) -> BTreeSet<&str> {
        let file = self.file.iter().flat_map(|file| file.names());
        file.chain(self.managed.keys().map(String::as_str))
            .filter(|name| !name.is_empty())
            .collect()
    }

    /// Fingerprint the named profiles and the state of each section they consult.
    /// `None` when a name no longer exists, which makes any preview using it stale.
    #[must_use]
    pub fn pin(
        &self,
        profiles: &BTreeMap<String, Profile>,
        names: &BTreeSet<&str>,
    ) -> Option<String> {
        let mut used = Vec::with_capacity(names.len());
        for &name in names {
            let profile = profiles.get(name)?;
            let section = profile
                .uses_section(&profile.table_name)
                .then(|| self.state(&profile.table_name));
            used.push((name, profile, section));
        }
        let bytes = serde_json::to_vec(&used).ok()?;
        Some(format!("{:x}", Sha256::digest(bytes)))
    }

    /// Managed content by its event, file content by its rows, or absent.
    fn state(&self, name: &str) -> String {
        if let Some(m) = self.managed.get(name) {
            return format!("managed {} {} {}", m.revision, m.version, m.sha256);
        }
        let Some(table) = self.file.as_deref().and_then(|file| file.select(name)) else {
            return "absent".into();
        };
        // A file only changes across a restart; its rows identify what generation read.
        let mut digest = Sha256::new();
        for row in table.rows(0) {
            for part in [&row.key, &row.number, &row.text] {
                digest.update(part.as_bytes());
                digest.update([0]);
            }
        }
        format!("file {:x}", digest.finalize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Arc<AuthorTable> {
        Arc::new(AuthorTable::parse(text).unwrap().0)
    }

    fn managed(revision: i64, text: &str) -> Managed {
        Managed {
            revision,
            version: revision,
            sha256: format!("{revision:064}"),
            source: "Synthetic".into(),
            edition: "1".into(),
            system: None,
            table: Ok(parsed(text)),
        }
    }

    fn profiles() -> BTreeMap<String, Profile> {
        let kids = Profile {
            table_name: "kids".into(),
            layout: "{notation}".into(),
            ..Profile::default()
        };
        let plain = Profile {
            layout: "{class}".into(),
            ..Profile::default()
        };
        [("Kids".to_owned(), kids), ("Plain".to_owned(), plain)].into()
    }

    #[test]
    fn a_managed_section_shadows_the_file_and_never_falls_back() {
        let file = Tables::file(Some(parsed("Ab 101\n@table kids\nAb 202\n")));
        let lookup = |t: &Tables, s| {
            t.section(s)
                .unwrap()
                .unwrap()
                .rows(0)
                .next()
                .unwrap()
                .number
                .clone()
        };
        assert_eq!(lookup(&file, "kids"), "202");
        let view = file
            .clone()
            .with_managed("kids".into(), managed(1, "Ab 303"));
        assert_eq!(lookup(&view, "kids"), "303");
        assert_eq!(lookup(&view, ""), "101");
        let broken = file.with_managed(
            "kids".into(),
            Managed {
                table: Err(Unverified),
                ..managed(2, "Ab 1")
            },
        );
        assert_eq!(broken.section("kids").err(), Some(Unverified));
        assert_eq!(lookup(&broken, ""), "101");
        assert!(broken.section("other").unwrap().is_none());
    }

    #[test]
    fn the_origin_names_the_source_and_a_shadowed_file_section() {
        let file = Tables::file(Some(parsed("Ab 101\n@table kids\nAb 202\n")));
        let view = file
            .with_managed("kids".into(), managed(1, "Ab 303"))
            .with_managed("junior".into(), managed(1, "Ab 404"));
        assert!(matches!(view.origin(""), Origin::File));
        assert!(matches!(
            view.origin("kids"),
            Origin::Managed { shadows: true, .. }
        ));
        assert!(matches!(
            view.origin("junior"),
            Origin::Managed { shadows: false, .. }
        ));
        assert!(matches!(view.origin("other"), Origin::Absent));
    }

    #[test]
    fn the_baseline_follows_ownership() {
        use crate::call_number::preview::Baseline;
        let file = Tables::file(Some(parsed("Ab 101\n@table kids\nAb 202\n")));
        assert!(matches!(file.baseline("kids"), Ok(Baseline::File(_))));
        assert!(matches!(
            file.baseline("junior"),
            Ok(Baseline::New(Some(_)))
        ));
        let view = file.with_managed("kids".into(), managed(4, "Ab 303"));
        assert!(matches!(
            view.baseline("kids"),
            Ok(Baseline::Managed { revision: 4, .. })
        ));
        let broken = view.with_managed(
            String::new(),
            Managed {
                table: Err(Unverified),
                ..managed(2, "Ab 1")
            },
        );
        assert_eq!(broken.baseline("").err(), Some(Unverified));
        assert!(matches!(
            Tables::default().baseline("x"),
            Ok(Baseline::New(None))
        ));
    }

    #[test]
    fn only_a_pha_rule_on_a_table_declared_otherwise_is_a_misfit() {
        use crate::call_number::{Method, System, TableDigits};
        let view = |system| {
            Tables::file(Some(parsed("Ab 101\n"))).with_managed(
                "kids".into(),
                Managed {
                    system,
                    ..managed(1, "Ab 303")
                },
            )
        };
        let with = |digits| Profile {
            table_name: "kids".into(),
            digits,
            ..Profile::default()
        };
        let cutter = Some(System::CutterSanborn);
        for (digits, system, expected) in [
            (TableDigits::PhaTwo, cutter, cutter),
            (TableDigits::PhaThree, cutter, cutter),
            (TableDigits::Original, cutter, None),
            (TableDigits::PhaTwo, Some(System::Pha), None),
            (TableDigits::PhaThree, Some(System::Pha), None),
            (TableDigits::Original, Some(System::Pha), None),
            (TableDigits::PhaTwo, None, None),
        ] {
            assert_eq!(view(system).misfit(&with(digits)), expected, "{digits:?}");
        }
        // A layout that reads no table, or another section, has nothing to compare.
        let letters = Profile {
            method: Method::Letters,
            ..with(TableDigits::PhaTwo)
        };
        let file = Profile {
            table_name: String::new(),
            ..with(TableDigits::PhaTwo)
        };
        assert_eq!(view(cutter).misfit(&letters), None);
        assert_eq!(view(cutter).misfit(&file), None);
    }

    #[test]
    fn a_new_managed_section_is_listed_without_a_file() {
        let view = Tables::file(None).with_managed("junior".into(), managed(1, "Ab 1"));
        assert!(view.available());
        assert_eq!(view.names().into_iter().collect::<Vec<_>>(), ["junior"]);
        assert!(!Tables::file(None).available());
    }

    #[test]
    fn the_pin_changes_with_the_used_section_or_profile_only() {
        let profiles = profiles();
        let kids = BTreeSet::from(["Kids"]);
        let plain = BTreeSet::from(["Plain"]);
        let file = Tables::file(Some(parsed("Ab 101\n@table kids\nAb 202\n")));
        let first = file.pin(&profiles, &kids).unwrap();
        assert_eq!(file.pin(&profiles, &kids).unwrap(), first);
        let switched = file
            .clone()
            .with_managed("kids".into(), managed(1, "Ab 202"));
        let second = switched.pin(&profiles, &kids).unwrap();
        assert_ne!(
            first, second,
            "same rows under managed ownership is a switch"
        );
        let rolled = file
            .clone()
            .with_managed("kids".into(), managed(2, "Ab 202"));
        assert_ne!(rolled.pin(&profiles, &kids).unwrap(), second);
        // A profile that consults no table ignores every table switch.
        assert_eq!(file.pin(&profiles, &plain), switched.pin(&profiles, &plain));
        let other = file.with_managed("other".into(), managed(1, "Ab 9"));
        assert_eq!(other.pin(&profiles, &kids).unwrap(), first);
        let mut edited = profiles.clone();
        edited.get_mut("Kids").unwrap().separator = "/".into();
        assert_ne!(other.pin(&edited, &kids).unwrap(), first);
        assert!(other.pin(&profiles, &BTreeSet::from(["Gone"])).is_none());
    }

    #[test]
    fn edited_file_rows_change_the_pin() {
        let profiles = profiles();
        let kids = BTreeSet::from(["Kids"]);
        let before = Tables::file(Some(parsed("Ab 101\n@table kids\nAb 202\n")));
        let after = Tables::file(Some(parsed("Ab 101\n@table kids\nAb 203\n")));
        assert_ne!(before.pin(&profiles, &kids), after.pin(&profiles, &kids));
        let gone = Tables::file(Some(parsed("Ab 101\n")));
        assert_ne!(before.pin(&profiles, &kids), gone.pin(&profiles, &kids));
    }
}
