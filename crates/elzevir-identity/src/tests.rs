// SPDX-License-Identifier: GPL-3.0-or-later
//! A simulated provider signs each kind of answer. In each refusal only one thing is wrong
//! (ADR 0049, proof required).

use std::sync::atomic::{AtomicUsize, Ordering};

use elzevir_app::sign_in_providers::{
    Brings, Email, FindBy, Newcomers, PatronOffer, Person, ProviderEntry, ProviderId, SecretState,
    Unfit,
};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
use serde_json::json;

use super::*;

const ISSUER: &str = "https://login.ficticia.example/realms/campus";
const BACK: &str = "https://biblioteca.ficticia.example/equipe/entrar/1";
const NOW: i64 = 1_800_000_000;

fn now() -> Timestamp {
    Timestamp::from_second(NOW).unwrap()
}

/// How an answer is signed.
#[derive(Clone, Copy, PartialEq)]
enum Signed {
    Es256,
    /// With the client secret, which the library and the provider both know.
    Hs256,
    Nothing,
    /// As ES256 says, by a key the provider does not have.
    Forged,
}

/// The simulated provider. Everything it says can be changed by a test.
struct Provider {
    key: EcdsaKeyPair,
    stranger: EcdsaKeyPair,
    /// The name of its key now.
    key_id: Mutex<String>,
    document: Mutex<Value>,
    claims: Mutex<Value>,
    more: Mutex<Option<Value>>,
    signed: Mutex<Signed>,
    /// What the token address answers instead of an answer.
    refuses: Mutex<Option<(u16, Value)>>,
    fails: Mutex<Option<LineError>>,
    documents_read: AtomicUsize,
    /// The body and the credentials of the last request for an answer.
    asked: Mutex<(String, String)>,
}

fn ec_key() -> EcdsaKeyPair {
    let random = SystemRandom::new();
    let kept = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &random).unwrap();
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, kept.as_ref(), &random).unwrap()
}

impl Provider {
    fn new() -> Self {
        Self {
            key: ec_key(),
            stranger: ec_key(),
            key_id: Mutex::new("ec-1".into()),
            document: Mutex::new(json!({
                "issuer": ISSUER,
                "authorization_endpoint": format!("{ISSUER}/auth"),
                "token_endpoint": format!("{ISSUER}/token"),
                "userinfo_endpoint": format!("{ISSUER}/me"),
                "jwks_uri": format!("{ISSUER}/keys"),
                "response_types_supported": ["code"],
                "subject_types_supported": ["public"],
                "id_token_signing_alg_values_supported": ["RS256"],
            })),
            claims: Mutex::new(json!({
                "iss": ISSUER,
                "sub": "f3a1",
                "aud": "biblioteca",
                "exp": NOW + 300,
                "iat": NOW,
                "name": "Ana Fictícia",
                "email": "ana@ficticia.example",
                "email_verified": true,
                "preferred_username": "ana",
            })),
            more: Mutex::new(None),
            signed: Mutex::new(Signed::Es256),
            refuses: Mutex::default(),
            fails: Mutex::default(),
            documents_read: AtomicUsize::new(0),
            asked: Mutex::default(),
        }
    }

    fn keys(&self) -> Value {
        let point = self.key.public_key().as_ref();
        json!({ "keys": [
            // One for encryption, and one of a kind that is not accepted, sign nothing.
            { "kty": "EC", "crv": "P-256", "use": "enc", "kid": "e", "x": "", "y": "" },
            { "kty": "OKP", "crv": "Ed25519", "kid": "o", "x": "" },
            {
                "kty": "EC", "crv": "P-256", "use": "sig",
                "kid": self.key_id.lock().unwrap().as_str(),
                "x": URL_SAFE_NO_PAD.encode(&point[1..33]),
                "y": URL_SAFE_NO_PAD.encode(&point[33..65]),
            },
        ]})
    }

    fn token(&self) -> String {
        let signed = *self.signed.lock().unwrap();
        let (algorithm, key_id) = match signed {
            Signed::Es256 | Signed::Forged => ("ES256", self.key_id.lock().unwrap().clone()),
            Signed::Hs256 => ("HS256", "shared".to_owned()),
            Signed::Nothing => ("none", "none".to_owned()),
        };
        let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
        let header = json!({ "alg": algorithm, "typ": "JWT", "kid": key_id });
        let text = format!("{}.{}", part(&header), part(&self.claims.lock().unwrap()));
        let random = SystemRandom::new();
        let bytes = text.as_bytes();
        let signature = match signed {
            Signed::Es256 => self.key.sign(&random, bytes).unwrap().as_ref().to_vec(),
            Signed::Forged => self
                .stranger
                .sign(&random, bytes)
                .unwrap()
                .as_ref()
                .to_vec(),
            Signed::Hs256 => {
                let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"fictional-secret");
                ring::hmac::sign(&key, bytes).as_ref().to_vec()
            }
            Signed::Nothing => Vec::new(),
        };
        format!("{text}.{}", URL_SAFE_NO_PAD.encode(signature))
    }
}

impl Line for Provider {
    fn send(&self, request: &Request, _own: bool) -> Result<Response, LineError> {
        if let Some(error) = *self.fails.lock().unwrap() {
            return Err(error);
        }
        let given = |kept: &Option<Zeroizing<String>>| {
            kept.as_ref()
                .map_or_else(String::new, |kept| kept.to_string())
        };
        let (status, body) = match request.address.strip_prefix(ISSUER).unwrap() {
            "/.well-known/openid-configuration" => {
                self.documents_read.fetch_add(1, Ordering::Relaxed);
                (200, self.document.lock().unwrap().clone())
            }
            "/keys" => (200, self.keys()),
            "/token" => {
                *self.asked.lock().unwrap() = (given(&request.form), given(&request.authorization));
                self.refuses.lock().unwrap().clone().unwrap_or_else(|| {
                    (
                        200,
                        json!({
                            "access_token": "fictional-access",
                            "token_type": "Bearer",
                            "id_token": self.token(),
                        }),
                    )
                })
            }
            "/me" => match self.more.lock().unwrap().clone() {
                Some(more) => (200, more),
                None => (500, json!({})),
            },
            other => panic!("nobody asks {other}"),
        };
        Ok(Response {
            status,
            body: body.to_string().into_bytes(),
        })
    }
}

fn registered() -> SignInProvider {
    SignInProvider {
        id: ProviderId(1),
        row_version: 1,
        entry: ProviderEntry {
            name: "Universidade Fictícia".into(),
            issuer: ISSUER.into(),
            client_id: "biblioteca".into(),
            domains: Vec::new(),
            own_network: false,
            secret: SecretState::Kept("0".into()),
        },
        tested_at: None,
        for_staff: false,
        for_patrons: None,
    }
}

/// A provider, and the library's side of the conversation.
struct Talk {
    provider: Arc<Provider>,
    flow: OpenIdConnect,
}

impl Talk {
    fn new() -> Self {
        let provider = Arc::new(Provider::new());
        Self {
            flow: OpenIdConnect::new(Arc::clone(&provider) as Arc<dyn Line>),
            provider,
        }
    }

    fn begin(&self) -> Begun {
        self.flow.begin(&registered(), BACK, false, now()).unwrap()
    }

    /// A whole attempt, in which the provider repeats the `nonce` it was given.
    fn sign_in(&self) -> Result<Answer, FlowFailure> {
        let begun = self.begin();
        self.set("nonce", json!(begun.attempt.nonce));
        self.end(&begun.attempt, now())
    }

    fn end(&self, attempt: &Attempt, now: Timestamp) -> Result<Answer, FlowFailure> {
        let returned = Returned {
            code: Some("fictional-code".into()),
            ..Returned::default()
        };
        self.flow.finish(attempt, &secret(), &returned, now)
    }

    fn set(&self, claim: &str, value: Value) {
        self.provider.claims.lock().unwrap()[claim] = value;
    }

    fn unset(&self, claim: &str) {
        let mut claims = self.provider.claims.lock().unwrap();
        claims.as_object_mut().unwrap().remove(claim);
    }

    fn says(&self, name: &str, value: Value) {
        self.provider.document.lock().unwrap()[name] = value;
    }
}

fn secret() -> ClientSecret {
    ClientSecret::new("fictional-secret").unwrap()
}

fn unfit(unfit: Unfit) -> Result<Answer, FlowFailure> {
    Err(FlowFailure::Unfit(unfit))
}

#[test]
fn a_person_is_proved_by_a_whole_answer() {
    let answer = Talk::new().sign_in().unwrap();
    assert_eq!(
        answer.person,
        Person {
            issuer: ISSUER.into(),
            subject: "f3a1".into(),
            name: Some("Ana Fictícia".into()),
            family_name: None,
            given_name: None,
            email: Some(Email {
                address: "ana@ficticia.example".into(),
                verified: true,
            }),
            username: Some("ana".into()),
            number: None,
        }
    );
    assert!(!answer.offers.says_when && answer.offers.leaves_at.is_none());
}

#[test]
fn the_names_come_apart_when_the_provider_parts_them() {
    let talk = Talk::new();
    talk.set("family_name", json!(" Fictícia "));
    talk.set("given_name", json!("Ana"));
    let person = talk.sign_in().unwrap().person;
    assert_eq!(person.family_name.as_deref(), Some("Fictícia"));
    assert_eq!(person.given_name.as_deref(), Some("Ana"));
}

#[test]
fn the_number_of_a_patron_comes_from_the_field_the_library_chose() {
    let talk = Talk::new();
    let offered = |field: &str| SignInProvider {
        for_patrons: Some(PatronOffer {
            find_by: FindBy::ExternalId,
            field: Some(field.to_owned()),
            newcomers: Newcomers::Refuse,
            brings: Brings::default(),
        }),
        ..registered()
    };
    let number = |field: &str| {
        let begun = talk
            .flow
            .begin(&offered(field), BACK, false, now())
            .unwrap();
        talk.set("nonce", json!(begun.attempt.nonce));
        talk.end(&begun.attempt, now()).unwrap()
    };
    talk.set("matricula", json!(" 2026001 "));
    talk.set("number", json!(17));
    talk.set("groups", json!(["students"]));
    talk.set("long", json!("7".repeat(256)));
    assert_eq!(
        number("matricula").person.number.as_deref(),
        Some("2026001")
    );
    assert_eq!(number("number").person.number.as_deref(), Some("17"));
    // What is no number, or cannot be read whole, is none.
    for other in ["groups", "long", "absent"] {
        assert_eq!(number(other).person.number, None, "{other}");
    }
    assert_eq!(talk.sign_in().unwrap().person.number, None);
    // Whoever chooses the field sees which came, by name alone.
    let fields = talk.sign_in().unwrap().fields;
    assert_eq!(
        fields,
        [
            "email",
            "long",
            "matricula",
            "name",
            "number",
            "preferred_username"
        ]
    );
    // One told only outside the signed answer counts too, for the same person.
    talk.unset("matricula");
    let more = |subject: &str| Some(json!({ "sub": subject, "matricula": "2026002" }));
    *talk.provider.more.lock().unwrap() = more("f3a1");
    assert_eq!(
        number("matricula").person.number.as_deref(),
        Some("2026002")
    );
    *talk.provider.more.lock().unwrap() = more("outra");
    assert_eq!(number("matricula").person.number, None);
}

/// The example of RFC 7515, appendix A.2: what it signs, and its public key.
const RSA_SIGNED: &str = "eyJhbGciOiJSUzI1NiJ9.\
    eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFt\
    cGxlLmNvbS9pc19yb290Ijp0cnVlfQ.\
    cC4hiUPoj9Eetdgtv3hF80EGrhuB__dzERat0XF9g2VtQgr9PJbu3XOiZj5RZmh7\
    AAuHIm4Bh-0Qc_lF5YKt_O8W2Fp5jujGbds9uJdbF9CUAr7t1dnZcAcQjbKBYNX4\
    BAynRFdiuB--f_nZLgrnbyTyWzO75vRK5h6xBArLIARNPvkSjtQBMHlb1L07Qe7K\
    0GarZRmB_eSN9383LcOLn6_dO--xi12jzDwusC-eOkHWEsqtFZESc6BfI7noOPqv\
    hJ1phCnvWh6IeYI2w9QOYEUipUTI8np6LbgGY9Fs98rqVt5AXLIhWkWywlVmtVrB\
    p0igcN_IoypGlUPQGe77Rw";
const RSA_KEY: &str = "ofgWCuLjybRlzo0tZWJjNiuSfb4p4fAkd_wWJcyQoTbji9k0l8W26mPddx\
    HmfHQp-Vaw-4qPCJrcS2mJPMEzP1Pt0Bm4d4QlL-yRT-SFd2lZS-pCgNMs\
    D1W_YpRPEwOWvG6b32690r2jZ47soMZo9wGzjb_7OMg0LOL-bSf63kpaSH\
    SXndS5z5rexMdbBYUsLA9e-KXBdQOS-UTo7WTBEMa2R2CapHg665xsmtdV\
    MTBQY4uDZlxvb3qCo5ZwKh9kG4LT6_I5IhlJH7aGhyxXFvUK-DWNmoudF8\
    NAco9_h9iaGNj8q2ethFkMLs91kzk2PAcDTW9gb54h4FRWyuXpoQ";

#[test]
fn an_rsa_signature_is_read_only_by_its_own_key() {
    let key = |changes: Value| {
        let mut key = json!({ "kty": "RSA", "n": RSA_KEY, "e": "AQAB" });
        key.as_object_mut()
            .unwrap()
            .extend(changes.as_object().unwrap().clone());
        Key::of_set(&json!({ "keys": [key] }))
    };
    let own = key(json!({}));
    let said = signed::read(RSA_SIGNED, &own).unwrap();
    assert_eq!(text(&said, "iss"), Some("joe"));

    let wrong = signed::Rejected::Unfit(Unfit::Signature);
    let (rest, signature) = RSA_SIGNED.rsplit_once('.').unwrap();
    let changed = format!("{}.{}", rest.replace("LmNvbS9", "LmNvbS8"), signature);
    assert_eq!(signed::read(&changed, &own), Err(wrong));
    // Without the name of the key, two that could have signed it leave a doubt.
    let two = [own.clone(), own].concat();
    let wrong = signed::Rejected::Unfit(Unfit::Signature);
    assert_eq!(signed::read(RSA_SIGNED, &two), Err(wrong));
    // A key for something else is not among them.
    for other in [json!({ "use": "enc" }), json!({ "alg": "RS512" })] {
        assert_eq!(
            signed::read(RSA_SIGNED, &key(other)),
            Err(signed::Rejected::UnknownKey)
        );
    }
}

#[test]
fn what_is_not_a_signed_answer_is_unreadable() {
    let part = |text: &str| URL_SAFE_NO_PAD.encode(text);
    let es256 = part(r#"{"alg":"ES256"}"#);
    let critical = part(r#"{"alg":"ES256","crit":["x"],"x":1}"#);
    for token in [
        String::new(),
        "a.b".to_owned(),
        format!("{es256}.e30.e30.e30.e30"),
        format!("{}.e30.e30", part("[]")),
        format!("{critical}.e30.e30"),
    ] {
        assert_eq!(
            signed::read(&token, &[]),
            Err(signed::Rejected::Unfit(Unfit::Unreadable)),
            "{token}"
        );
    }
}

#[test]
fn an_attempt_goes_to_the_provider_with_what_binds_the_answer_to_it() {
    let talk = Talk::new();
    let begun = talk.begin();
    let (page, asked) = begun.address.split_once('?').unwrap();
    assert_eq!(page, format!("{ISSUER}/auth"));
    for part in [
        "response_type=code",
        "client_id=biblioteca",
        "code_challenge_method=S256",
        "scope=openid+email+profile",
        "redirect_uri=https%3A%2F%2Fbiblioteca.ficticia.example%2Fequipe%2Fentrar%2F1",
        &format!("state={}", begun.attempt.state),
        &format!("nonce={}", begun.attempt.nonce),
    ] {
        assert!(asked.split('&').any(|one| one == part), "{part} in {asked}");
    }
    // What proves who began it stays here.
    assert!(!asked.contains(begun.attempt.verifier.as_str()));
    assert!(asked.contains("prompt=login") && asked.contains("max_age=0"));
    let shown = format!("{begun:?}");
    assert!(!shown.contains(begun.attempt.verifier.as_str()));
    let other = talk.begin().attempt;
    assert!(other.state != begun.attempt.state && other.nonce != begun.attempt.nonce);

    talk.set("nonce", json!(begun.attempt.nonce));
    talk.end(&begun.attempt, now()).unwrap();
    let (body, credentials) = talk.provider.asked.lock().unwrap().clone();
    let verifier = format!("code_verifier={}", begun.attempt.verifier.as_str());
    assert!(
        body.contains(&verifier) && body.contains("code=fictional-code"),
        "{body}"
    );
    assert!(credentials.starts_with("Basic ") && !body.contains("fictional-secret"));
}

#[test]
fn the_password_is_asked_again_and_the_time_of_it_comes_back() {
    let talk = Talk::new();
    let begun = talk.flow.begin(&registered(), BACK, true, now()).unwrap();
    assert!(begun.address.contains("prompt=login") && begun.address.contains("max_age=0"));
    talk.set("nonce", json!(begun.attempt.nonce));
    talk.set("auth_time", json!(NOW - 5));
    talk.says("end_session_endpoint", json!(format!("{ISSUER}/leave")));
    // It is read anew: what the provider says changed a moment ago.
    let begun = talk.flow.begin(&registered(), BACK, true, now()).unwrap();
    talk.set("nonce", json!(begun.attempt.nonce));
    let answer = talk.end(&begun.attempt, now()).unwrap();
    assert_eq!(
        answer.proved_at,
        Some(Timestamp::from_second(NOW - 5).unwrap())
    );
    assert!(answer.offers.says_when);
    assert_eq!(answer.offers.leaves_at, Some(format!("{ISSUER}/leave")));
}

#[test]
fn only_an_accepted_signature_of_the_provider_proves() {
    for (signed, why) in [
        (Signed::Forged, Unfit::Signature),
        // Whoever knows the secret of the library could sign for anybody.
        (Signed::Hs256, Unfit::Algorithm),
        (Signed::Nothing, Unfit::Algorithm),
    ] {
        let talk = Talk::new();
        *talk.provider.signed.lock().unwrap() = signed;
        assert_eq!(talk.sign_in(), unfit(why));
    }
}

#[test]
fn an_answer_with_one_thing_wrong_proves_nobody() {
    let wrong = [
        ("iss", json!("https://outra.example"), Unfit::Issuer),
        ("aud", json!("outro-sistema"), Unfit::Audience),
        // Also made for another, who could bring it here.
        (
            "aud",
            json!(["biblioteca", "outro-sistema"]),
            Unfit::Audience,
        ),
        ("azp", json!("outro-sistema"), Unfit::Audience),
        ("aud", json!([]), Unfit::Audience),
        ("exp", json!(NOW - 121), Unfit::Time),
        ("exp", json!("never"), Unfit::Time),
        ("nbf", json!(NOW + 121), Unfit::Time),
        ("iat", json!(NOW + 121), Unfit::Time),
        ("sub", json!(" "), Unfit::Unreadable),
        ("sub", json!("x".repeat(256)), Unfit::Unreadable),
    ];
    for (claim, value, why) in wrong {
        let talk = Talk::new();
        talk.set(claim, value.clone());
        assert_eq!(talk.sign_in(), unfit(why), "{claim} {value}");
    }
    for (claim, why) in [
        ("iss", Unfit::Issuer),
        ("aud", Unfit::Audience),
        ("exp", Unfit::Time),
        ("iat", Unfit::Time),
        ("sub", Unfit::Unreadable),
    ] {
        let talk = Talk::new();
        talk.unset(claim);
        assert_eq!(talk.sign_in(), unfit(why), "without {claim}");
    }
    // Clocks two minutes apart are common, and are accepted.
    let talk = Talk::new();
    talk.set("exp", json!(NOW - 119));
    talk.set("iat", json!(NOW + 120));
    assert!(talk.sign_in().is_ok());
}

#[test]
fn the_answer_of_another_attempt_proves_nobody() {
    let talk = Talk::new();
    let begun = talk.begin();
    assert_eq!(talk.end(&begun.attempt, now()), unfit(Unfit::Nonce));
    talk.set("nonce", json!(talk.begin().attempt.nonce));
    assert_eq!(talk.end(&begun.attempt, now()), unfit(Unfit::Nonce));
    talk.set("nonce", json!(begun.attempt.nonce));
    assert!(talk.end(&begun.attempt, now()).is_ok());
}

#[test]
fn an_answer_that_names_another_issuer_is_refused_before_the_code_is_used() {
    let talk = Talk::new();
    let begun = talk.begin();
    let returned = |issuer: Option<&str>| Returned {
        code: Some("fictional-code".into()),
        issuer: issuer.map(str::to_owned),
        error: None,
    };
    let end = |issuer| {
        let returned = returned(issuer);
        talk.flow
            .finish(&begun.attempt, &secret(), &returned, now())
    };
    assert_eq!(end(Some("https://outra.example")), unfit(Unfit::Issuer));
    assert!(talk.provider.asked.lock().unwrap().0.is_empty());
    talk.set("nonce", json!(begun.attempt.nonce));
    assert!(end(Some(ISSUER)).is_ok() && end(None).is_ok());
    // A provider that says it names itself, and did not, is not the one that answered.
    let talk = Talk::new();
    talk.says(
        "authorization_response_iss_parameter_supported",
        json!(true),
    );
    assert_eq!(talk.sign_in(), unfit(Unfit::Issuer));
}

#[test]
fn only_people_of_the_institution_are_proved() {
    let of = |issuer: &str, domains: &[&str]| {
        let mut provider = registered();
        provider.entry.issuer = issuer.to_owned();
        provider.entry.domains = domains.iter().map(|&one| one.to_owned()).collect();
        provider
    };
    let claims = |hd: Option<&str>, tid: Option<&str>| {
        let mut claims = json!({ "sub": "f3a1" });
        for (name, value) in [("hd", hd), ("tid", tid)] {
            if let Some(value) = value {
                claims[name] = json!(value);
            }
        }
        claims
    };
    let refused = Err(FlowFailure::Unfit(Unfit::Organization));
    let google = of(
        "https://accounts.google.com",
        &["ficticia.example", "aluno.ficticia.example"],
    );
    let belongs = |provider, hd, tid| end::of_the_institution(provider, &claims(hd, tid));
    assert_eq!(belongs(&google, Some("ficticia.example"), None), Ok(()));
    assert_eq!(
        belongs(&google, Some("Aluno.ficticia.example"), None),
        Ok(())
    );
    assert_eq!(belongs(&google, Some("outra.example"), None), refused);
    // A personal Google account has no domain.
    assert_eq!(belongs(&google, None, None), refused);

    let tenant = "0b5a7c1e-1111-4222-8333-444455556666";
    let other = "0b5a7c1e-1111-4222-8333-000000000000";
    let microsoft = of(
        &format!("https://login.microsoftonline.com/{tenant}/v2.0"),
        &[],
    );
    assert_eq!(belongs(&microsoft, None, Some(tenant)), Ok(()));
    assert_eq!(belongs(&microsoft, None, Some(other)), refused);
    assert_eq!(belongs(&microsoft, None, None), refused);
    assert_eq!(belongs(&registered(), None, None), Ok(()));
}

#[test]
fn what_the_signed_answer_does_not_tell_is_asked_and_never_of_another_person() {
    let more = |subject: &str| {
        json!({
            "sub": subject,
            "name": "Ana de Fora",
            "email": "fora@ficticia.example",
            // As some providers write it.
            "email_verified": "true",
            "preferred_username": "ana.fora",
        })
    };
    let talk = Talk::new();
    for claim in ["name", "email", "email_verified", "preferred_username"] {
        talk.unset(claim);
    }
    // Without the other address, the person is proved and the rest is missing.
    let bare = talk.sign_in().unwrap().person;
    assert_eq!((bare.name, bare.email, bare.username), (None, None, None));
    *talk.provider.more.lock().unwrap() = Some(more("f3a1"));
    let told = talk.sign_in().unwrap().person;
    assert_eq!(told.name.as_deref(), Some("Ana de Fora"));
    assert!(told.email.unwrap().verified);
    *talk.provider.more.lock().unwrap() = Some(more("outra"));
    assert_eq!(talk.sign_in().unwrap().person.email, None);

    // That another address is verified says nothing about this one.
    talk.set("email", json!("ana@ficticia.example"));
    *talk.provider.more.lock().unwrap() = Some(more("f3a1"));
    let email = talk.sign_in().unwrap().person.email.unwrap();
    assert_eq!(email.address, "ana@ficticia.example");
    assert!(!email.verified);
}

#[test]
fn a_changed_key_is_looked_for_once_in_a_while() {
    let talk = Talk::new();
    talk.sign_in().unwrap();
    *talk.provider.key_id.lock().unwrap() = "ec-2".into();
    let begun = talk.begin();
    talk.set("nonce", json!(begun.attempt.nonce));
    // Asked a moment ago, it is not asked again: answers that name keys nobody has cannot
    // make the library ask without end.
    let read = || talk.provider.documents_read.load(Ordering::Relaxed);
    assert_eq!(talk.end(&begun.attempt, now()), unfit(Unfit::Signature));
    assert_eq!(read(), 1);
    let later = now() + SignedDuration::from_secs(61);
    assert!(talk.end(&begun.attempt, later).is_ok());
    assert_eq!(read(), 2);
}

#[test]
fn a_provider_that_cannot_be_used_says_why() {
    let refusal_after = |change: fn(&Talk)| {
        let talk = Talk::new();
        change(&talk);
        let begun = talk.flow.begin(&registered(), BACK, false, now());
        begun.map(drop).unwrap_err()
    };
    let other = "https://outra.example";
    assert_eq!(
        refusal_after(|talk| talk.says("issuer", json!("https://outra.example"))),
        FlowFailure::OtherIssuer(other.into())
    );
    for name in ["authorization_endpoint", "token_endpoint", "jwks_uri"] {
        let talk = Talk::new();
        talk.says(name, json!("http://login.ficticia.example/x"));
        let begun = talk.flow.begin(&registered(), BACK, false, now());
        assert_eq!(begun.map(drop), Err(FlowFailure::Configuration), "{name}");
    }
    assert_eq!(
        refusal_after(|talk| *talk.provider.document.lock().unwrap() = json!({})),
        FlowFailure::Configuration
    );
    let only_certificates = json!(["private_key_jwt"]);
    let talk = Talk::new();
    talk.says("token_endpoint_auth_methods_supported", only_certificates);
    let begun = talk.flow.begin(&registered(), BACK, false, now());
    assert_eq!(begun.map(drop), Err(FlowFailure::Configuration));
    for (error, why) in [
        (LineError::Unreachable, FlowFailure::Unreachable),
        (LineError::Untrusted, FlowFailure::Untrusted),
        (LineError::NotPublic, FlowFailure::NotPublic),
    ] {
        let talk = Talk::new();
        *talk.provider.fails.lock().unwrap() = Some(error);
        let begun = talk.flow.begin(&registered(), BACK, false, now());
        assert_eq!(begun.map(drop), Err(why));
    }
}

#[test]
fn a_provider_that_takes_the_secret_in_the_body_gets_it_there() {
    let talk = Talk::new();
    let ways = json!(["client_secret_post"]);
    talk.says("token_endpoint_auth_methods_supported", ways);
    talk.sign_in().unwrap();
    let (body, credentials) = talk.provider.asked.lock().unwrap().clone();
    assert!(body.contains("client_secret=fictional-secret") && credentials.is_empty());
}

#[test]
fn an_attempt_the_provider_ends_says_by_which_code() {
    let talk = Talk::new();
    let begun = talk.begin();
    for (error, code) in [
        ("access_denied", "access_denied"),
        ("<b>Ligue para 0800</b>", "unknown"),
    ] {
        let returned = Returned {
            error: Some(error.into()),
            ..Returned::default()
        };
        let ended = talk
            .flow
            .finish(&begun.attempt, &secret(), &returned, now());
        assert_eq!(ended, Err(FlowFailure::Ended(code.into())));
    }
    let refuses = |status, error: &str| {
        *talk.provider.refuses.lock().unwrap() = Some((status, json!({ "error": error })));
        talk.sign_in()
    };
    assert_eq!(
        refuses(401, "invalid_client"),
        Err(FlowFailure::ClientRefused)
    );
    assert_eq!(
        refuses(400, "invalid_grant"),
        Err(FlowFailure::Ended("invalid_grant".into()))
    );
    *talk.provider.refuses.lock().unwrap() = Some((200, json!({ "access_token": "x" })));
    assert_eq!(talk.sign_in(), unfit(Unfit::Unreadable));
    // Nothing came at all.
    let ended = talk
        .flow
        .finish(&begun.attempt, &secret(), &Returned::default(), now());
    assert_eq!(ended, unfit(Unfit::Unreadable));
}
