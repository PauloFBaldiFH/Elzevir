// SPDX-License-Identifier: GPL-3.0-or-later
//! Whose card a typed e-mail address or ID number stands for at the sign-in of the OPAC
//! (docs/specs/opac/patron-account.md, item 5a).

use elzevir_app::circulation_settings::Impact;
use elzevir_domain::opac_policy::SignInWith;
use elzevir_domain::patron::Cpf;
use rusqlite::Connection;

/// The addresses of the patrons, both of each, without case as the password recovery reads
/// them.
const ADDRESSES: &str = "WITH addresses (patron, address) AS (
         SELECT id, lower(trim(email)) FROM patrons
          WHERE anonymized_at IS NULL AND trim(coalesce(email, '')) <> ''
         UNION
         SELECT id, lower(trim(second_email)) FROM patrons
          WHERE anonymized_at IS NULL AND trim(coalesce(second_email, '')) <> ''
     )";

/// The only card number of the rows `query` finds for `text`.
fn only_card(connection: &Connection, query: &str, text: &str) -> rusqlite::Result<Option<String>> {
    let mut statement = connection.prepare_cached(query)?;
    let cards = statement
        .query_map([text], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(<[String; 1]>::try_from(cards).ok().map(|[card]| card))
}

/// The card number `typed` stands for, when it is an e-mail address or an ID number that
/// `with` takes and that only one patron has. Every way is looked up whether or not another
/// found someone, so the time says nothing.
pub(crate) fn card_behind(
    connection: &Connection,
    typed: &str,
    with: SignInWith,
) -> rusqlite::Result<Option<String>> {
    let by_email = if with.email() {
        let query = format!(
            "{ADDRESSES} SELECT p.cardnumber FROM addresses a JOIN patrons p ON p.id = a.patron
              WHERE a.address = ?1 LIMIT 2"
        );
        only_card(connection, &query, &typed.trim().to_lowercase())?
    } else {
        None
    };
    let by_id_number = match Cpf::parse(typed) {
        Ok(cpf) if with.id_number() => only_card(
            connection,
            "SELECT cardnumber FROM patrons WHERE cpf = ?1 AND anonymized_at IS NULL LIMIT 2",
            cpf.digits(),
        )?,
        _ => None,
    };
    let is_card: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM patrons WHERE cardnumber = ?1 AND anonymized_at IS NULL)",
        [typed.trim()],
        |row| row.get(0),
    )?;
    // A card number is always that card's, even when it reads as someone's ID number.
    Ok(if is_card {
        None
    } else {
        by_email.or(by_id_number)
    })
}

/// Whom `with` would serve beyond the card number; `None` for the card number alone.
pub(crate) fn impact(
    connection: &Connection,
    with: SignInWith,
) -> rusqlite::Result<Option<Impact>> {
    if with == SignInWith::CardNumber {
        return Ok(None);
    }
    let count = |query: &str| {
        connection.query_row(query, [], |row| {
            row.get::<_, i64>(0)
                .map(|n| u64::try_from(n).unwrap_or_default())
        })
    };
    let emails = if with.email() {
        let own = count(&format!(
            "{ADDRESSES} SELECT count(DISTINCT patron) FROM addresses
              WHERE address IN (SELECT address FROM addresses GROUP BY address HAVING count(*) = 1)"
        ))?;
        let all = count(&format!(
            "{ADDRESSES} SELECT count(DISTINCT patron) FROM addresses"
        ))?;
        Some((own, all.saturating_sub(own)))
    } else {
        None
    };
    let id_numbers = if with.id_number() {
        Some(count(
            "SELECT count(*) FROM patrons WHERE cpf IS NOT NULL AND anonymized_at IS NULL",
        )?)
    } else {
        None
    };
    Ok(Some(Impact::MoreWaysToSignIn { emails, id_numbers }))
}
