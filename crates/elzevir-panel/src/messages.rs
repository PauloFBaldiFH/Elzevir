// SPDX-License-Identifier: GPL-3.0-or-later
//! Embedded panel translations, independent of the web templates.

use crate::PanelError;
use fluent_bundle::{FluentBundle, FluentResource};
use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use unic_langid::langid;

/// Fluent messages for the selected panel language, with the library's time zone.
pub struct Messages {
    bundle: FluentBundle<FluentResource>,
    zone: TimeZone,
    date_format: &'static str,
}

impl Messages {
    /// Loads an embedded English or Brazilian Portuguese translation. Times read as UTC
    /// until [`Self::in_zone`] says otherwise.
    ///
    /// # Errors
    /// Returns an error for unsupported languages or invalid Fluent resources.
    pub fn new(language: &str) -> Result<Self, PanelError> {
        let (id, source, date_format) = match language {
            "en" => (langid!("en"), include_str!("../locales/en.ftl"), "%Y-%m-%d"),
            "pt-BR" => (
                langid!("pt-BR"),
                include_str!("../locales/pt-BR.ftl"),
                "%d/%m/%Y",
            ),
            _ => {
                return Err(PanelError::Messages(format!(
                    "unsupported language: {language}"
                )));
            }
        };
        let resource = FluentResource::try_new(source.to_owned())
            .map_err(|(_, errors)| PanelError::Messages(format!("{errors:?}")))?;
        let mut bundle = FluentBundle::new(vec![id]);
        bundle.set_use_isolating(false);
        bundle
            .add_resource(resource)
            .map_err(|errors| PanelError::Messages(format!("{errors:?}")))?;
        Ok(Self {
            bundle,
            zone: TimeZone::UTC,
            date_format,
        })
    }

    /// Shows times in this zone, which the application supplies.
    #[must_use]
    pub fn in_zone(mut self, zone: TimeZone) -> Self {
        self.zone = zone;
        self
    }

    /// Shows times in the zone of the library on the screen, which may have just changed.
    pub(crate) fn follow(&mut self, panel: &crate::Panel) {
        if let crate::Mode::Live(live) = &panel.mode
            && let Some(zone) = &live.institution.time_zone
        {
            self.zone.clone_from(zone);
        }
    }

    /// A recorded UTC moment as the library reads it on the wall. Text that is not a
    /// moment comes back sanitized, never as an invented time.
    #[must_use]
    pub fn time(&self, recorded: &str) -> String {
        let moment = recorded.parse::<Timestamp>().ok().or_else(|| {
            let civil = recorded.strip_suffix(" UTC")?;
            let civil = DateTime::strptime("%Y-%m-%d %H:%M", civil).ok()?;
            Some(civil.to_zoned(TimeZone::UTC).ok()?.timestamp())
        });
        moment.map_or_else(
            || crate::dashboard::text(recorded),
            |at| self.wall(at.to_zoned(self.zone.clone()).datetime()),
        )
    }

    /// A wall clock time that already belongs to its zone.
    #[must_use]
    pub fn wall(&self, at: DateTime) -> String {
        at.strftime(&format!("{} %H:%M", self.date_format))
            .to_string()
    }

    /// Resolves an interface message from the selected language.
    #[must_use]
    pub fn get(&self, key: &str) -> String {
        let Some(pattern) = self
            .bundle
            .get_message(key)
            .and_then(|message| message.value())
        else {
            return key.to_owned();
        };
        self.bundle
            .format_pattern(pattern, None, &mut Vec::new())
            .into_owned()
    }

    /// Resolves an interface message with named Fluent arguments.
    #[must_use]
    pub fn values(&self, key: &str, values: &[(&str, String)]) -> String {
        let Some(pattern) = self
            .bundle
            .get_message(key)
            .and_then(|message| message.value())
        else {
            return key.to_owned();
        };
        let mut args = fluent_bundle::FluentArgs::new();
        for (name, value) in values {
            // Fluent picks singular or plural only when it receives a number.
            match value.parse::<u32>() {
                Ok(number) if *name == "count" => args.set(*name, number),
                _ => args.set(*name, value.as_str()),
            }
        }
        self.bundle
            .format_pattern(pattern, Some(&args), &mut Vec::new())
            .into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_moments_read_in_the_library_zone_and_language() {
        let zone = TimeZone::fixed(jiff::tz::offset(-3));
        let pt = Messages::new("pt-BR").unwrap().in_zone(zone.clone());
        let en = Messages::new("en").unwrap().in_zone(zone);
        for recorded in [
            "2026-12-22 02:30 UTC",
            "2026-12-22T02:30:15.123456789Z",
            "2026-12-22T02:30:15Z",
        ] {
            assert_eq!(pt.time(recorded), "21/12/2026 23:30");
            assert_eq!(en.time(recorded), "2026-12-21 23:30");
        }
        for other in ["", "soon", "2026-13-40 99:99 UTC"] {
            assert_eq!(pt.time(other), other);
        }
        assert_eq!(pt.time("x\u{1b}[2J"), "x[2J");
    }
}
