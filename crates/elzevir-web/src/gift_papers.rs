// SPDX-License-Identifier: GPL-3.0-or-later
//! The papers of what enters without a purchase: the agreement and the letter of thanks
//! (docs/specs/acquisitions/gifts.md, items 32 to 35).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::catalog::CodeLists;
use elzevir_app::donors::{DonorName, StoredDonor, StoredIdentity};
use elzevir_app::gifts::{Decision, GiftEntryId, NoPapers, StoredEntry, StoredTitle};
use elzevir_app::patrons::PatronCommand;
use elzevir_app::printing::{GiftPaper, GiftPaperRow, GiftPaperTexts};
use elzevir_domain::acquisitions::donor::DonorDetails;
use elzevir_domain::acquisitions::gift::GiftKind;
use elzevir_web_templates::{GiftPapers, I18n};
use jiff::civil::Date;

use crate::gift_titles::destination_text;
use crate::gifts::{blocking, codes, open, page_of};
use crate::patrons::{sees_patrons, shown, today};
use crate::session::ActiveSession;
use crate::{AppState, refusal};

/// Which paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Paper {
    /// The agreement that the donor and the library sign.
    Agreement,
    /// The letter that thanks the donor.
    Thanks,
}

/// The addresses of the papers.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/aquisicao/doacoes/{id}/termo", get(agreement))
        .route("/equipe/aquisicao/doacoes/{id}/agradecimento", get(thanks))
}

/// What the entry's page says of its papers: where they are, or why there are none
/// (item 32).
pub(crate) fn offered(t: &I18n, stored: &StoredEntry) -> GiftPapers {
    let why = match stored.papers() {
        Err(NoPapers::Anonymous) => Some("gift-papers-anonymous"),
        Err(NoPapers::DonorErased) => Some("gift-papers-erased"),
        Err(NoPapers::NothingGiven) => Some("gift-papers-nothing"),
        // The name is a patron's, and only who may see patrons prints it.
        Ok(_) if withheld(stored) => Some("gift-papers-withheld"),
        Ok(_) => None,
    };
    match why {
        Some(key) => GiftPapers::None(t.get(key)),
        None => GiftPapers::At(page_of(stored.id)),
    }
}

/// Whether the donor is a patron that the operator may not see: the store names the others.
fn withheld(stored: &StoredEntry) -> bool {
    stored.donor == Some(DonorName::Patron)
}

/// The words around the data.
fn texts(t: &I18n, rows: &str) -> GiftPaperTexts {
    GiftPaperTexts {
        title: t.get("gift-title-title"),
        isbn: t.get("gift-title-isbn"),
        copies: t.get("gift-title-copies"),
        rows: t.get(rows),
        refused: t.get("gift-paper-refused"),
        destination: t.get("gift-destination"),
        document: t.get("gift-paper-document"),
        signed_on: t.get("gift-paper-signed-on"),
    }
}

/// A title as the papers print it.
fn row(t: &I18n, title: &StoredTitle) -> GiftPaperRow {
    GiftPaperRow {
        title: title.title.title.clone(),
        author: title.title.author.clone(),
        isbn: title.title.isbn.clone(),
        copies: title.title.copies.to_string(),
        destination: match title.decision {
            Decision::Refused { destination, .. } => destination_text(t, destination),
            Decision::Waiting | Decision::Accepted { .. } => String::new(),
        },
    }
}

/// The titles of `stored` that `which` picks, as the papers print them.
fn rows(t: &I18n, stored: &StoredEntry, which: fn(&Decision) -> bool) -> Vec<GiftPaperRow> {
    let titles = stored.titles.iter();
    titles
        .filter(|title| which(&title.decision))
        .map(|title| row(t, title))
        .collect()
}

/// The paper of `stored` as printed, in the interface's language (items 33 and 34).
fn written(
    t: &I18n,
    paper: Paper,
    stored: &StoredEntry,
    donor: &DonorDetails,
    codes: &CodeLists,
    today: Date,
) -> GiftPaper {
    let entry = &stored.entry;
    let branch = codes
        .branches
        .iter()
        .find(|branch| branch.id == entry.branch)
        .map(|branch| branch.name.clone())
        .unwrap_or_default();
    let received = shown(t, entry.received_on);
    let number = stored.id.0.to_string();
    let named = [
        ("donor", donor.name.as_str()),
        ("branch", &branch),
        ("day", &received),
        ("number", &number),
    ];
    let by_kind = |gift, exchange| match entry.kind {
        GiftKind::Gift => t.get_texts(gift, &named),
        GiftKind::Exchange => t.get_texts(exchange, &named),
    };
    let address = donor.address.lines().map(str::trim);
    let blank = GiftPaper {
        donor: donor.name.clone(),
        address: address
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect(),
        ..GiftPaper::default()
    };
    match paper {
        Paper::Agreement => GiftPaper {
            title: by_kind("gift-agreement-title", "gift-agreement-title-exchange"),
            day: t.get_texts("gift-agreement-received", &named),
            opening: vec![by_kind(
                "gift-agreement-opening",
                "gift-agreement-opening-exchange",
            )],
            rows: rows(t, stored, |decision| {
                !matches!(decision, Decision::Refused { .. })
            }),
            refused: rows(t, stored, |decision| {
                matches!(decision, Decision::Refused { .. })
            }),
            closing: vec![t.get("gift-agreement-terms")],
            texts: texts(t, "gift-agreement-rows"),
            branch,
            ..blank
        },
        Paper::Thanks => {
            let came = stored.titles.iter();
            let copies = came.map(|title| u64::from(title.title.copies)).sum();
            let opening = match entry.kind {
                GiftKind::Gift => "gift-thanks-opening",
                GiftKind::Exchange => "gift-thanks-opening-exchange",
            };
            GiftPaper {
                title: t.get("gift-thanks-title"),
                day: shown(t, today),
                opening: vec![t.get_count_and_texts(opening, ("copies", copies), &named)],
                rows: rows(t, stored, |decision| {
                    matches!(decision, Decision::Accepted { .. })
                }),
                closing: vec![t.get("gift-thanks-closing")],
                texts: texts(t, "gift-thanks-rows"),
                branch,
                ..blank
            }
        }
    }
}

/// `GET /equipe/aquisicao/doacoes/{id}/termo` (item 33).
async fn agreement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    match printed(&state, &headers, GiftEntryId(id), Paper::Agreement).await {
        Ok(response) => response,
        Err(response) => *response,
    }
}

/// `GET /equipe/aquisicao/doacoes/{id}/agradecimento` (item 34).
async fn thanks(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    match printed(&state, &headers, GiftEntryId(id), Paper::Thanks).await {
        Ok(response) => response,
        Err(response) => *response,
    }
}

/// The donor's name and address. Those of a patron are for who may see patrons, and
/// reading them is logged as an opening of the record, before they leave the server
/// (item 35).
async fn details(
    state: &AppState,
    session: &ActiveSession,
    donor: StoredDonor,
) -> Result<DonorDetails, Box<Response>> {
    let hidden = crate::donors::hides(state, session, &donor).await?;
    match donor.identity {
        StoredIdentity::Own(details) => Ok(details),
        StoredIdentity::Patron {
            patron, details, ..
        } => {
            if !sees_patrons(session) {
                return Err(Box::new(refusal::lacking(session, sees_patrons)));
            }
            // The entry's page does not offer the paper: this is an address kept from before.
            if hidden {
                return Err(Box::new(missing()));
            }
            let patrons = state.patrons.clone().ok_or_else(|| Box::new(missing()))?;
            let actor = session.identity.id;
            blocking(move || patrons.apply(actor, PatronCommand::View(patron))).await?;
            Ok(details)
        }
        StoredIdentity::Erased(_) => Err(Box::new(missing())),
    }
}

/// The answer when there is no such paper.
fn missing() -> Response {
    StatusCode::NOT_FOUND.into_response()
}

/// The paper of entry `id` as a PDF, shown in the browser to be printed.
async fn printed(
    state: &AppState,
    headers: &HeaderMap,
    id: GiftEntryId,
    paper: Paper,
) -> Result<Response, Box<Response>> {
    let opened = open(state, headers)?;
    let printer = state.printer.clone().ok_or_else(|| Box::new(missing()))?;
    let stored = opened.entry(id).await?;
    let donor = stored.papers().map_err(|_| Box::new(missing()))?;
    let donors = Arc::clone(&opened.donors);
    let donor = blocking(move || donors.donor(donor))
        .await?
        .ok_or_else(|| Box::new(missing()))?;
    let codes = codes(state).await?;
    let details = details(state, &opened.session, donor).await?;
    let t = state.library_texts();
    let written = written(t, paper, &stored, &details, &codes, today(state));
    let (name, pdf) = match paper {
        Paper::Agreement => (
            "termo",
            blocking(move || printer.gift_agreement(&written)).await?,
        ),
        Paper::Thanks => (
            "agradecimento",
            blocking(move || printer.gift_thanks(&written)).await?,
        ),
    };
    let disposition = format!("inline; filename=\"{name}-{}.pdf\"", id.0);
    Ok((
        [
            (header::CONTENT_TYPE, "application/pdf".to_owned()),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        pdf,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use elzevir_app::catalog::Named;
    use elzevir_app::donors::{DonorId, DonorName};
    use elzevir_app::gifts::{GiftEntry, GiftTitleId};
    use elzevir_domain::acquisitions::donor::DonorKind;
    use elzevir_domain::acquisitions::gift::{Destination, GiftTitle};
    use elzevir_domain::catalog::BranchId;
    use jiff::civil::date;

    use super::*;

    /// A paper of a gift of three titles: one accepted, one that waits, one refused.
    fn printed(t: &I18n, paper: Paper, kind: GiftKind) -> GiftPaper {
        let day = date(2027, 3, 10);
        let decisions = [
            Decision::Accepted {
                instance: None,
                items: 2,
                on: day,
            },
            Decision::Waiting,
            Decision::Refused {
                destination: Destination::PassedOn,
                on: day,
            },
        ];
        let titles = decisions.into_iter().zip(["Rio", "Mar", "Lodo"]);
        let stored = StoredEntry {
            id: GiftEntryId(12),
            row_version: 1,
            entry: GiftEntry {
                kind,
                donor: Some(DonorId(7)),
                branch: BranchId(1),
                received_on: day,
                note: "Uma nota só da equipe".to_owned(),
            },
            donor: Some(DonorName::Known("Ana Fictícia".to_owned())),
            titles: titles
                .map(|(decision, title)| StoredTitle {
                    id: GiftTitleId(1),
                    row_version: 1,
                    title: GiftTitle {
                        title: title.to_owned(),
                        copies: 2,
                        ..GiftTitle::default()
                    },
                    decision,
                })
                .collect(),
        };
        let donor = DonorDetails {
            kind: DonorKind::Person,
            name: "Ana Fictícia".to_owned(),
            address: "Rua das Flores, 10\r\n\r\n Bairro Novo ".to_owned(),
            email: "ana@example.org".to_owned(),
            phone: "0000-0000".to_owned(),
        };
        let codes = CodeLists {
            branches: vec![Named {
                id: BranchId(1),
                name: "Central".to_owned(),
            }],
            ..CodeLists::default()
        };
        written(t, paper, &stored, &donor, &codes, date(2027, 4, 2))
    }

    fn names(rows: &[GiftPaperRow]) -> Vec<&str> {
        rows.iter().map(|row| row.title.as_str()).collect()
    }

    #[test]
    fn an_agreement_has_what_was_given_and_what_did_not_stay() {
        let t = I18n::english().unwrap();
        let paper = printed(&t, Paper::Agreement, GiftKind::Gift);
        assert_eq!(paper.title, "Gift agreement 12");
        assert_eq!(paper.branch, "Central");
        assert_eq!(paper.address, ["Rua das Flores, 10", "Bairro Novo"]);
        assert_eq!(names(&paper.rows), ["Rio", "Mar"]);
        assert_eq!(names(&paper.refused), ["Lodo"]);
        let went = paper.refused.first().unwrap();
        assert!(went.destination.contains("another library"), "{went:?}");
        assert!(
            paper
                .opening
                .concat()
                .contains("freely and without payment")
        );
        // Neither the contacts nor the library's own note leave the system.
        let whole = format!("{paper:?}");
        for private in ["example.org", "0000-0000", "só da equipe"] {
            assert!(!whole.contains(private), "{whole}");
        }
        let exchange = printed(&t, Paper::Agreement, GiftKind::Exchange);
        assert_eq!(exchange.title, "Exchange agreement 12");
        assert!(!exchange.opening.concat().contains("without payment"));
    }

    #[test]
    fn a_letter_thanks_for_everything_and_lists_what_joined_the_collection() {
        let t = I18n::english().unwrap();
        let letter = printed(&t, Paper::Thanks, GiftKind::Gift);
        assert!(letter.opening.concat().contains("your gift of 6 books"));
        assert_eq!(names(&letter.rows), ["Rio"]);
        assert!(letter.refused.is_empty());
        assert_eq!(letter.day, shown(&t, date(2027, 4, 2)));
        let exchange = printed(&t, Paper::Thanks, GiftKind::Exchange);
        assert!(exchange.opening.concat().contains("sent in exchange"));
    }
}
