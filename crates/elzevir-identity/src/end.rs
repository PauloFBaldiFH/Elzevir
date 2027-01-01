// SPDX-License-Identifier: GPL-3.0-or-later
//! The end of an attempt: the code is changed for the answer, and the answer is checked whole
//! (docs/specs/operations/institutional-login.md, items 8 to 10).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use elzevir_app::sign_in_providers::{
    Answer, Attempt, ClientSecret, Email, Family, FlowFailure, Person, ProviderOffers, Returned,
    SignInProvider, Unfit,
};
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;
use url::form_urlencoded::{Serializer, byte_serialize};
use zeroize::Zeroizing;

use crate::signed::{self, Rejected};
use crate::{KNOWN_FOR, Metadata, OpenIdConnect, Request, SecretGoes, no_answer, short, text};

/// A key that is not among those read less than this ago is not looked for again.
const KEYS_ASKED_AGAIN_AFTER: SignedDuration = SignedDuration::from_mins(1);
/// How far apart the two clocks may be.
const CLOCKS_APART: SignedDuration = SignedDuration::from_mins(2);
/// The longest subject (`OpenID` Connect Core 1.0, section 2).
const MAX_SUBJECT: usize = 255;

const fn unfit(why: Unfit) -> FlowFailure {
    FlowFailure::Unfit(why)
}

impl OpenIdConnect {
    pub(super) fn end(
        &self,
        attempt: &Attempt,
        secret: &ClientSecret,
        returned: &Returned,
        now: Timestamp,
    ) -> Result<Answer, FlowFailure> {
        let provider = &attempt.provider;
        let known = self.known(provider, KNOWN_FOR, now)?;
        // An answer that says it is of another issuer is of a provider that took this one's
        // place, even when it is an error (RFC 9207, section 2.4).
        match returned.issuer.as_deref() {
            Some(issuer) if issuer != provider.entry.issuer => {
                return Err(unfit(Unfit::Issuer));
            }
            None if known.metadata.names_itself => return Err(unfit(Unfit::Issuer)),
            _ => {}
        }
        if let Some(error) = &returned.error {
            return Err(FlowFailure::Ended(code_of(error)));
        }
        let code = returned.code.as_deref().ok_or(unfit(Unfit::Unreadable))?;
        let tokens = self.change(&known.metadata, attempt, secret, code)?;
        let token = text(&tokens, "id_token").ok_or(unfit(Unfit::Unreadable))?;
        let mut read = signed::read(token, &known.metadata.keys);
        if read == Err(Rejected::UnknownKey) {
            // A provider changes its keys from time to time, and the new one may be younger
            // than what is known.
            let again = self.known(provider, KEYS_ASKED_AGAIN_AFTER, now)?;
            read = signed::read(token, &again.metadata.keys);
        }
        let claims = read.map_err(|rejected| match rejected {
            Rejected::UnknownKey => unfit(Unfit::Signature),
            Rejected::Unfit(why) => unfit(why),
        })?;
        let subject = check(&claims, attempt, now)?;
        of_the_institution(provider, &claims)?;
        let more = self.more_about(&known.metadata, provider, &tokens, subject);
        let proved_at = moment(&claims, "auth_time");
        Ok(Answer {
            person: person(provider, subject, &claims, more.as_ref()),
            fields: fields(&claims, more.as_ref()),
            proved_at,
            offers: ProviderOffers {
                says_when: proved_at.is_some(),
                leaves_at: known.metadata.leaves_at.clone(),
            },
        })
    }

    /// Changes `code` for the answer (Core 1.0, section 3.1.3).
    fn change(
        &self,
        metadata: &Metadata,
        attempt: &Attempt,
        secret: &ClientSecret,
        code: &str,
    ) -> Result<Value, FlowFailure> {
        let client = &attempt.provider.entry.client_id;
        let mut form = Serializer::new(String::new());
        form.append_pair("grant_type", "authorization_code")
            .append_pair("code", code)
            .append_pair("redirect_uri", &attempt.return_address)
            .append_pair("code_verifier", &attempt.verifier);
        let mut authorization = None;
        match metadata.secret_goes {
            SecretGoes::Form => {
                form.append_pair("client_id", client)
                    .append_pair("client_secret", secret.expose());
            }
            // Each part is written as in a form before they are joined (RFC 6749, 2.3.1).
            SecretGoes::Header => {
                let part = |text: &str| byte_serialize(text.as_bytes()).collect::<String>();
                let joined = Zeroizing::new(format!("{}:{}", part(client), part(secret.expose())));
                let written = Zeroizing::new(STANDARD.encode(joined.as_bytes()));
                authorization = Some(Zeroizing::new(format!("Basic {}", *written)));
            }
        }
        let request = Request {
            address: metadata.token.clone(),
            authorization,
            form: Some(Zeroizing::new(form.finish())),
        };
        let own_network = attempt.provider.entry.own_network;
        let answer = self.line.send(&request, own_network).map_err(no_answer)?;
        if answer.status == 200 {
            return answer.json().ok_or(unfit(Unfit::Unreadable));
        }
        let said: Option<Value> = serde_json::from_slice(&answer.body).ok();
        Err(match said.as_ref().and_then(|said| text(said, "error")) {
            Some("invalid_client" | "unauthorized_client") => FlowFailure::ClientRefused,
            Some(other) => FlowFailure::Ended(code_of(other)),
            None => unfit(Unfit::Unreadable),
        })
    }

    /// What the provider tells about the person outside the signed answer. Many tell the
    /// e-mail, the name and the fields of the institution only there (Core 1.0, section 5.4).
    /// Without it, the person is proved all the same, and what is missing is missing.
    fn more_about(
        &self,
        metadata: &Metadata,
        provider: &SignInProvider,
        tokens: &Value,
        subject: &str,
    ) -> Option<Value> {
        let bearer = text(tokens, "token_type")?.eq_ignore_ascii_case("bearer");
        let access = text(tokens, "access_token").filter(|_| bearer)?;
        let request = Request {
            authorization: Some(Zeroizing::new(format!("Bearer {access}"))),
            ..Request::get(metadata.person.clone()?)
        };
        let own_network = provider.entry.own_network;
        let more = self.line.send(&request, own_network).ok()?.json()?;
        // It answers about whoever the access is of: another subject is refused (5.3.2).
        (text(&more, "sub") == Some(subject)).then_some(more)
    }
}

/// The moment `name` of `claims`, to the second.
fn moment(claims: &Value, name: &str) -> Option<Timestamp> {
    // The standard lets it have a fraction, which says nothing here.
    let written = claims.get(name)?.as_number()?.to_string();
    let seconds = written.split('.').next()?.parse().ok()?;
    Timestamp::from_second(seconds).ok()
}

/// The subject of `claims`, once every check of item 9 but the signature and the institution
/// passed (Core 1.0, section 3.1.3.7).
fn check<'a>(claims: &'a Value, attempt: &Attempt, now: Timestamp) -> Result<&'a str, FlowFailure> {
    let entry = &attempt.provider.entry;
    if text(claims, "iss") != Some(&entry.issuer) {
        return Err(unfit(Unfit::Issuer));
    }
    // An answer also made for others could be brought here by one of them.
    let of_this_client = match claims.get("aud") {
        Some(Value::String(one)) => *one == entry.client_id,
        Some(Value::Array(all)) => {
            let ours = |one: &Value| one.as_str() == Some(&entry.client_id);
            !all.is_empty() && all.iter().all(ours)
        }
        _ => false,
    };
    let asked_by = claims.get("azp");
    if !of_this_client || asked_by.is_some_and(|by| by.as_str() != Some(&entry.client_id)) {
        return Err(unfit(Unfit::Audience));
    }
    let ends = moment(claims, "exp").ok_or(unfit(Unfit::Time))?;
    let made = moment(claims, "iat").ok_or(unfit(Unfit::Time))?;
    let latest = now + CLOCKS_APART;
    if ends <= now - CLOCKS_APART
        || made > latest
        || moment(claims, "nbf").is_some_and(|begins| begins > latest)
    {
        return Err(unfit(Unfit::Time));
    }
    if text(claims, "nonce") != Some(&attempt.nonce) {
        return Err(unfit(Unfit::Nonce));
    }
    text(claims, "sub")
        .filter(|subject| !subject.trim().is_empty() && subject.len() <= MAX_SUBJECT)
        .ok_or(unfit(Unfit::Unreadable))
}

/// Refuses a person of another institution, at a provider that serves several (item 4).
pub(super) fn of_the_institution(
    provider: &SignInProvider,
    claims: &Value,
) -> Result<(), FlowFailure> {
    let family = Family::of(&provider.entry.issuer).map_err(|_| unfit(Unfit::Organization))?;
    let belongs = match family {
        Family::Own => true,
        Family::Google => text(claims, "hd").is_some_and(|domain| {
            let domain = domain.to_ascii_lowercase();
            provider.entry.domains.contains(&domain)
        }),
        Family::Microsoft { tenant } => {
            text(claims, "tid").is_some_and(|said| said.eq_ignore_ascii_case(&tenant))
        }
    };
    if belongs {
        Ok(())
    } else {
        Err(unfit(Unfit::Organization))
    }
}

/// Whether `said` says that its e-mail is of the person. Some providers write it as text.
fn is_verified(said: &Value) -> bool {
    match said.get("email_verified") {
        Some(Value::Bool(verified)) => *verified,
        Some(Value::String(written)) => written == "true",
        _ => false,
    }
}

/// The fields that say how the answer was made, and nothing about the person.
const ABOUT_THE_ANSWER: [&str; 19] = [
    "iss",
    "sub",
    "aud",
    "exp",
    "iat",
    "nbf",
    "nonce",
    "jti",
    "azp",
    "sid",
    "auth_time",
    "acr",
    "amr",
    "at_hash",
    "c_hash",
    "s_hash",
    "typ",
    "ver",
    "email_verified",
];
/// Most fields named, and the longest name of one.
const MOST_FIELDS: usize = 40;
const LONGEST_FIELD: usize = 100;

/// The names of the fields that came with a text or a number, in order.
fn fields(claims: &Value, more: Option<&Value>) -> Vec<String> {
    let named = |said: &Value| -> Vec<String> {
        let all = said.as_object().into_iter().flatten();
        all.filter(|(name, value)| {
            (value.is_string() || value.is_number())
                && name.chars().count() <= LONGEST_FIELD
                && !name.chars().any(char::is_control)
                && !ABOUT_THE_ANSWER.contains(&name.as_str())
        })
        .map(|(name, _)| name.clone())
        .collect()
    };
    let mut fields = named(claims);
    fields.extend(more.map(named).unwrap_or_default());
    fields.sort_unstable();
    fields.dedup();
    fields.truncate(MOST_FIELDS);
    fields
}

/// What came in the field with the number of a patron, whole: a number cut short could be of
/// somebody else.
fn number(field: &str, claims: &Value, more: Option<&Value>) -> Option<String> {
    let of = |said: &Value| {
        let number = match said.get(field)? {
            Value::String(text) => text.trim().to_owned(),
            Value::Number(number) => number.to_string(),
            _ => return None,
        };
        (!number.is_empty() && number.len() <= MAX_SUBJECT).then_some(number)
    };
    of(claims).or_else(|| of(more?))
}

fn person(
    provider: &SignInProvider,
    subject: &str,
    claims: &Value,
    more: Option<&Value>,
) -> Person {
    let of = |said: &Value, name: &str| {
        let text = text(said, name)?.trim();
        (!text.is_empty()).then(|| short(text))
    };
    let told = |name| of(claims, name).or_else(|| of(more?, name));
    let email = told("email").map(|address| {
        // That another address is verified says nothing about this one.
        let same = |said: &&Value| of(said, "email").as_ref() == Some(&address);
        let verified = match claims.get("email_verified") {
            Some(_) if same(&claims) => is_verified(claims),
            _ => more.filter(same).is_some_and(is_verified),
        };
        Email { address, verified }
    });
    Person {
        issuer: provider.entry.issuer.clone(),
        subject: subject.to_owned(),
        name: told("name"),
        family_name: told("family_name"),
        given_name: told("given_name"),
        email,
        username: told("preferred_username"),
        number: provider
            .for_patrons
            .as_ref()
            .and_then(|offer| offer.field.as_deref())
            .and_then(|field| number(field, claims, more)),
    }
}

/// An error of the standard is a short code. Anything else came by the address of the
/// browser, and its words are not the provider's.
fn code_of(text: &str) -> String {
    let known = !text.is_empty()
        && text.len() <= 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_');
    if known { text } else { "unknown" }.to_owned()
}
