// SPDX-License-Identifier: GPL-3.0-or-later
//! The providers of the institution's sign-in of `switch-from-koha`
//! (docs/specs/operations/institutional-login.md, section 8).

use std::fmt::Write as _;

use elzevir_app::koha_migration::{KohaPlan, ProviderLeftOut, ProviderNote, SignInProvidersRead};
use elzevir_app::sign_in_providers::{
    ProviderCommand, ProviderError, ProviderRefusal, SignInProviders as _,
};
use elzevir_store::ElzevirStore;

/// What became of the providers.
#[derive(Default)]
struct Brought {
    entered: usize,
    /// Those not registered again, with why.
    refused: Vec<(String, ProviderRefusal)>,
}

/// Registers each provider, offered to nobody, and says what became of them.
pub(crate) fn run(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, ProviderError> {
    let brought = migrate(store, plan)?;
    Ok(report(&plan.sign_in_providers, &brought))
}

fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<Brought, ProviderError> {
    let mut brought = Brought::default();
    for entry in &plan.sign_in_providers.providers {
        let command = ProviderCommand::BringFromKoha(Box::new(entry.clone()));
        match store.change_provider(None, command, None) {
            Ok(_) => brought.entered += 1,
            Err(ProviderError::Refused(refusal)) => {
                brought.refused.push((entry.name.clone(), refusal));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(brought)
}

const fn left_out(why: ProviderLeftOut) -> &'static str {
    match why {
        ProviderLeftOut::Unreadable => "its configuration cannot be read",
        ProviderLeftOut::NoDocument => {
            "it has no address of an OpenID Connect configuration, and without one nothing proves who somebody is: ask the institution for that address"
        }
        ProviderLeftOut::Address => {
            "the address of its configuration is not an https one that ends in /.well-known/openid-configuration"
        }
        ProviderLeftOut::ManyInstitutions => {
            "its address serves more than one institution: ask for the one with the institution's own number"
        }
        ProviderLeftOut::Domains => {
            "it needs the domains of the institution, at most 10: every account of Google would enter"
        }
        ProviderLeftOut::Client => "it has no client identifier that can be used",
        ProviderLeftOut::TooMany => "there are more than 5",
    }
}

const fn note(note: ProviderNote) -> &'static str {
    match note {
        ProviderNote::Name => "had no name, one too long or one of another: check it",
        ProviderNote::Unused => "let nobody in",
        ProviderNote::PatronsByEmail => {
            "found the patron by the e-mail: offer it to the patrons and choose how it finds them"
        }
        ProviderNote::PatronsByCardNumber => {
            "found the patron by the card number: offer it to the patrons and choose how it finds them"
        }
        ProviderNote::PatronsByUserName => {
            "found the patron by the user name, which is no way here: choose another when offering it to the patrons"
        }
        ProviderNote::Staff => {
            "let the staff in: offer it to them, and each one links their account once"
        }
        ProviderNote::MadePatrons => {
            "made the record of who had none: choose it again, with the branch and the category"
        }
        ProviderNote::MadeStaff => {
            "made the record of the staff too, which none does here: make each account"
        }
        ProviderNote::Updated => {
            "changed the record at each sign-in: choose again what it brings, the names or the e-mail"
        }
        ProviderNote::SomeDomains => {
            "let in only the e-mail addresses of some domains: here whoever the institution confirms and has a record enters"
        }
        ProviderNote::DomainsBelow => {
            "let in the domains below one, which here are written one by one: check them"
        }
    }
}

/// The report: counts and names, which are the library's settings. A secret is never in it,
/// because none is read.
fn report(read: &SignInProvidersRead, done: &Brought) -> String {
    let mut text = format!(
        "institution's logins: {} brought, offered to nobody yet\n",
        done.entered
    );
    // Writing to a String cannot fail.
    if done.entered > 0 {
        text.push_str(
            "the secret of each does not come: type it on its page, register there the new address of return, and test it\n",
        );
    }
    for (why, names) in &read.notes {
        writeln!(text, "logins that {}: {}", note(*why), names.join("; ")).unwrap_or_default();
    }
    for (name, why) in &done.refused {
        writeln!(text, "login not brought, {why}: {name}").unwrap_or_default();
    }
    for (name, why) in &read.left {
        writeln!(text, "login left out because {}: {name}", left_out(*why)).unwrap_or_default();
    }
    text
}
