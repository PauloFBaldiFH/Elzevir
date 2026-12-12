// SPDX-License-Identifier: GPL-3.0-or-later
//! The librarian who made the library's catalog cards, named under each card
//! (docs/specs/catalog/catalog-card.md, items 19 and 20; CFB Resolution 184/2017).

/// The most characters of the name and of the registration.
pub const MAX_CATALOGUER_TEXT: usize = 120;

/// The librarian named under the catalog card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cataloguer {
    name: String,
    registration: Option<String>,
}

/// Which setting a [`CataloguerError`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CataloguerSetting {
    /// `cataloguer`, the name.
    Name,
    /// `cataloguer_registration`, the CRB number.
    Registration,
}

impl CataloguerSetting {
    /// The setting's name in `[printing]`.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "cataloguer",
            Self::Registration => "cataloguer_registration",
        }
    }
}

/// Why the cataloguer's settings were refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CataloguerError {
    /// A registration was set without a name.
    #[error("cataloguer_registration needs cataloguer, the name it belongs to")]
    RegistrationWithoutName,
    /// The setting is empty once trimmed.
    #[error("{} is empty", .0.key())]
    Empty(CataloguerSetting),
    /// The setting has more characters than allowed.
    #[error("{} has more than {MAX_CATALOGUER_TEXT} characters", .0.key())]
    TooLong(CataloguerSetting),
    /// The setting has a control character, such as a line break.
    #[error("{} has a control character", .0.key())]
    Control(CataloguerSetting),
}

impl Cataloguer {
    /// The cataloguer `[printing]` names, if any (item 19).
    ///
    /// # Errors
    ///
    /// A registration without a name, or a value that is empty, too long or has a control
    /// character.
    pub fn of(
        name: Option<&str>,
        registration: Option<&str>,
    ) -> Result<Option<Self>, CataloguerError> {
        let Some(name) = name else {
            return match registration {
                Some(_) => Err(CataloguerError::RegistrationWithoutName),
                None => Ok(None),
            };
        };
        Ok(Some(Self {
            name: checked(name, CataloguerSetting::Name)?,
            registration: registration
                .map(|number| checked(number, CataloguerSetting::Registration))
                .transpose()?,
        }))
    }

    /// The librarian's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The registration number in the Regional Council of Librarianship, if set.
    #[must_use]
    pub fn registration(&self) -> Option<&str> {
        self.registration.as_deref()
    }
}

/// `value` trimmed, if the setting accepts it.
fn checked(value: &str, setting: CataloguerSetting) -> Result<String, CataloguerError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(CataloguerError::Empty(setting));
    }
    if value.chars().count() > MAX_CATALOGUER_TEXT {
        return Err(CataloguerError::TooLong(setting));
    }
    if value.chars().any(char::is_control) {
        return Err(CataloguerError::Control(setting));
    }
    Ok(value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cataloguer_is_read_from_its_two_settings() {
        assert_eq!(Cataloguer::of(None, None), Ok(None));
        let both = Cataloguer::of(Some("  Maria Fictícia "), Some("CRB-9/0000"))
            .unwrap()
            .unwrap();
        assert_eq!(both.name(), "Maria Fictícia");
        assert_eq!(both.registration(), Some("CRB-9/0000"));
        let name_only = Cataloguer::of(Some("Maria Fictícia"), None)
            .unwrap()
            .unwrap();
        assert_eq!(name_only.registration(), None);
    }

    #[test]
    fn a_setting_outside_its_limits_is_refused_with_its_name() {
        assert_eq!(
            Cataloguer::of(None, Some("CRB-9/0000")),
            Err(CataloguerError::RegistrationWithoutName)
        );
        assert_eq!(
            Cataloguer::of(Some("  "), None),
            Err(CataloguerError::Empty(CataloguerSetting::Name))
        );
        let long = "a".repeat(MAX_CATALOGUER_TEXT + 1);
        assert_eq!(
            Cataloguer::of(Some("Maria"), Some(&long)),
            Err(CataloguerError::TooLong(CataloguerSetting::Registration))
        );
        assert!(Cataloguer::of(Some(&"á".repeat(MAX_CATALOGUER_TEXT)), None).is_ok());
        let refused = Cataloguer::of(Some("Maria\nFictícia"), None).unwrap_err();
        assert_eq!(refused, CataloguerError::Control(CataloguerSetting::Name));
        assert_eq!(refused.to_string(), "cataloguer has a control character");
    }
}
