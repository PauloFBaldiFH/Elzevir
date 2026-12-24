// SPDX-License-Identifier: GPL-3.0-or-later
//! The texts the notices go out with, in each language of the interface
//! (docs/specs/circulation/notice-language.md, items 2 and 3).

use elzevir_app::notices::PendingNotice;
use elzevir_domain::language::Language;
use elzevir_web_templates::I18n;

/// The interface texts of the library's language and of the others.
pub(crate) struct NoticeLanguages {
    own: I18n,
    others: Vec<I18n>,
}

impl NoticeLanguages {
    /// Every language, the library's being `own`, all under its forms of dates and amounts.
    pub(crate) fn of(own: I18n) -> Result<Self, String> {
        let others = Language::ALL
            .into_iter()
            .filter(|language| *language != own.language())
            .map(|language| match I18n::of(language) {
                Ok(texts) => Ok(texts.beside(&own)),
                Err(error) => Err(error.to_string()),
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { own, others })
    }

    /// The library's own, for what does not go to a patron.
    pub(crate) const fn own(&self) -> &I18n {
        &self.own
    }

    /// The texts `notice` goes out with; its own text becomes the one in that language.
    pub(crate) fn choose(&self, notice: &mut PendingNotice) -> &I18n {
        let language = notice.choose_language(self.own.language());
        self.others
            .iter()
            .find(|texts| texts.language() == language)
            .unwrap_or(&self.own)
    }
}
