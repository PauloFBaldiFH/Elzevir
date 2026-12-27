// SPDX-License-Identifier: GPL-3.0-or-later
//! Telling the library of each new suggestion by e-mail (docs/specs/acquisitions/suggestions.md,
//! item 24b).

use elzevir_app::purchase_suggestions::{SuggestionId, SuggestionToTell, SuggestionsUnavailable};
use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
use elzevir_domain::suggestion::SuggestionMail;
use rusqlite::Connection;

use crate::ElzevirStore;
use crate::hold_placed_notices::given;
use crate::purchase_suggestions::suggestion_of;

/// How many messages one run of the sender takes.
const BATCH: i64 = 50;

/// The policy of the OPAC; these choices have no key in the file.
fn policy(connection: &Connection) -> rusqlite::Result<OpacPolicy> {
    let row = crate::policy::opac_row(connection)?;
    Ok(OpacPolicy::resolve(&OpacFile::default(), &row))
}

/// Notes that the library is to be told of the new suggestion `id`, when it asks to be. What
/// was decided before the message went is news to nobody and leaves the list.
///
/// Koha: `Koha::Suggestion::store` with `EmailPurchaseSuggestions`, which also tells of each
/// change of a suggestion still pending.
pub(crate) fn queue(connection: &Connection, id: SuggestionId) -> rusqlite::Result<()> {
    if policy(connection)?.new_suggestion_mail().value == SuggestionMail::Nobody {
        return Ok(());
    }
    connection.execute(
        "DELETE FROM suggestion_mails WHERE suggestion_id IN
             (SELECT id FROM suggestions WHERE status <> 'pending')",
        [],
    )?;
    connection
        .execute(
            "INSERT OR IGNORE INTO suggestion_mails (suggestion_id) VALUES (?1)",
            [id.0],
        )
        .map(drop)
}

/// The library is not told of `id` again.
pub(crate) fn told(connection: &Connection, id: SuggestionId) -> rusqlite::Result<()> {
    connection
        .execute(
            "DELETE FROM suggestion_mails WHERE suggestion_id = ?1",
            [id.0],
        )
        .map(drop)
}

impl ElzevirStore {
    /// The oldest suggestions still pending that the library is to be told of, with where to.
    /// None once it asks not to be told.
    ///
    /// # Errors
    ///
    /// [`SuggestionsUnavailable`] when storage fails.
    pub fn suggestions_to_tell(&self) -> Result<Vec<SuggestionToTell>, SuggestionsUnavailable> {
        self.readers()
            .read(to_tell)
            .map_err(|error: rusqlite::Error| SuggestionsUnavailable(error.to_string()))
    }
}

fn to_tell(connection: &Connection) -> rusqlite::Result<Vec<SuggestionToTell>> {
    let policy = policy(connection)?;
    let mail = policy.new_suggestion_mail().value;
    if mail == SuggestionMail::Nobody {
        return Ok(Vec::new());
    }
    let chosen = given(Some(&policy.suggestion_mail_address().value)).map(ToOwned::to_owned);
    let mut waiting = connection.prepare_cached(&format!(
        "SELECT {} WHERE status = 'pending'
             AND id IN (SELECT suggestion_id FROM suggestion_mails)
         ORDER BY id LIMIT ?1",
        crate::purchase_suggestions::COLUMNS
    ))?;
    let waiting = waiting
        .query_map([BATCH], suggestion_of)?
        .collect::<Result<Vec<_>, _>>()?;
    waiting
        .into_iter()
        .map(|suggestion| {
            let branch: Option<(String, Option<String>)> = match suggestion.fields.branch {
                Some(branch) => Some(connection.query_row(
                    "SELECT name, email FROM branches WHERE id = ?1",
                    [branch.0],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?),
                None => None,
            };
            let (library, email) = branch.unzip();
            let to = match mail {
                SuggestionMail::Branch => given(email.flatten().as_deref()).map(ToOwned::to_owned),
                SuggestionMail::Address => chosen.clone(),
                SuggestionMail::Library | SuggestionMail::Nobody => None,
            };
            Ok(SuggestionToTell {
                id: suggestion.id,
                fields: suggestion.fields,
                library,
                to,
            })
        })
        .collect()
}
