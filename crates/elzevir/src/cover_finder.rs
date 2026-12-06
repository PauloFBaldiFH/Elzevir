// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff member's "Look for covers": the searches of Open Library and the Internet
//! Archive asked at once, without the hourly run's wait (docs/specs/catalog/covers.md,
//! item 33).

use elzevir_app::cover_lookup::search::choices::{
    ChoiceKey, ChoiceSource, CoverChoice, CoverFinder, fetch_choice, find_choices,
};
use elzevir_app::cover_lookup::{FoundCover, OutsideSource, RunStop};

use crate::cover_run::Network;
use crate::covers_config::CoverSettings;

/// The searches the library's sources allow, with the requests named as in item 23.
pub(crate) struct NetworkFinder {
    agent: ureq::Agent,
    user_agent: String,
    sources: Vec<OutsideSource>,
}

impl NetworkFinder {
    /// The finder, or `None` when neither Open Library nor the Archive is a source, or
    /// the network cannot be set up; then the page offers no look.
    pub(crate) fn of(settings: &CoverSettings) -> Option<Self> {
        let sources: Vec<OutsideSource> = settings
            .sources
            .iter()
            .copied()
            .filter(|source| {
                matches!(
                    source,
                    OutsideSource::OpenLibrary | OutsideSource::InternetArchive
                )
            })
            .collect();
        if sources.is_empty() {
            return None;
        }
        // Without a client the page offers nothing; the hourly run logs the same failure.
        let agent = crate::http_client::secure_agent(5, crate::cover_run::TIMEOUT).ok()?;
        Some(Self {
            agent,
            user_agent: crate::cover_run::user_agent(settings.contact.as_deref()),
            sources,
        })
    }

    fn network(&self) -> Network {
        Network::for_look(self.agent.clone(), self.user_agent.clone())
    }
}

impl CoverFinder for NetworkFinder {
    fn find(&self, key: &ChoiceKey) -> Result<Vec<CoverChoice>, RunStop> {
        find_choices(&mut self.network(), &self.sources, key)
    }

    fn fetch(&self, source: &ChoiceSource) -> Result<Option<FoundCover>, RunStop> {
        fetch_choice(&mut self.network(), source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(sources: Vec<OutsideSource>) -> CoverSettings {
        CoverSettings {
            sources,
            contact: None,
        }
    }

    #[test]
    fn only_the_searchable_sources_make_a_finder() {
        assert!(NetworkFinder::of(&settings(vec![])).is_none());
        assert!(
            NetworkFinder::of(&settings(vec![
                OutsideSource::Google,
                OutsideSource::Amazon
            ]))
            .is_none()
        );
        let finder = NetworkFinder::of(&settings(OutsideSource::ALL.to_vec())).unwrap();
        assert_eq!(
            finder.sources,
            vec![OutsideSource::OpenLibrary, OutsideSource::InternetArchive]
        );
    }
}
