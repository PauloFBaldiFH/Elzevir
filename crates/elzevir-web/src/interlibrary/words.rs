// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages call the parts of a request between libraries
//! (docs/specs/circulation/interlibrary-loan.md, section 3).

use elzevir_app::interlibrary::own::OwnCommand;
use elzevir_app::interlibrary::partner_system::MAX_NOTE_CHARS;
use elzevir_app::interlibrary::requests::{
    Act, Asker, AskerSeen, Next, Place, RequestCommand, RequestField, RequestRefusal, RequestRow,
};
use elzevir_domain::catalog::Money;
use elzevir_domain::interlibrary::{Direction, RequestKind, RequestState, Step};
use elzevir_domain::interlibrary_limits::{AskBar, LimitOf, LimitSpan};
use elzevir_domain::interlibrary_notices::Reach;
use elzevir_domain::notice_text::NoticeTextError;
use elzevir_web_templates::I18n;
use jiff::civil::Date;

use crate::circulation::money;
use crate::patrons::shown;

pub(super) fn kind(t: &I18n, kind: RequestKind) -> String {
    t.get(match kind {
        RequestKind::Loan => "ill-kind-loan",
        RequestKind::Copy => "ill-kind-copy",
    })
}

/// The number of a request, and what kind of thing it asks for.
pub(super) fn about(t: &I18n, row: &RequestRow) -> String {
    t.get_texts(
        "ill-about",
        &[
            ("number", &row.id.0.to_string()),
            ("kind", &kind(t, row.kind)),
        ],
    )
}

/// Where a request is, by what the staff waits for.
pub(super) fn state(
    t: &I18n,
    direction: Direction,
    (state, place): (RequestState, Option<Place>),
) -> String {
    t.get(match (state, direction) {
        (RequestState::Asked, _) => "ill-state-asked",
        (RequestState::Approved, Direction::Ours | Direction::Shelf) => "ill-state-approved",
        (RequestState::Approved, Direction::Theirs) => "ill-state-to-send",
        (RequestState::Sent, _) => "ill-state-sent",
        (RequestState::Promised, _) => "ill-state-promised",
        (RequestState::Received, _) => match place {
            Some(Place::Waits) => "ill-state-waits",
            Some(Place::Lent) => "ill-state-lent",
            Some(Place::Back) | None => "ill-state-back",
        },
        (RequestState::SentBack, _) => "ill-state-sent-back",
        (RequestState::AtPartner, _) => "ill-state-at-partner",
        (RequestState::CameBack, _) => "ill-state-came-back",
        (RequestState::Delivered, _) => "ill-state-delivered",
        (RequestState::Refused, _) => "ill-state-refused",
        (RequestState::Cancelled, _) => "ill-state-cancelled",
    })
}

/// The name of a tab, and what the address calls it.
pub(super) const fn tab(next: Next) -> (&'static str, &'static str) {
    match next {
        Next::Decide => ("decidir", "ill-tab-decide"),
        Next::Ask => ("pedir", "ill-tab-ask"),
        Next::Answer => ("resposta", "ill-tab-answer"),
        Next::Arrival => ("chegada", "ill-tab-arrival"),
        Next::HandOver => ("entregar", "ill-tab-hand-over"),
        Next::Return => ("com-leitor", "ill-tab-return"),
        Next::SendBack => ("devolver", "ill-tab-send-back"),
        Next::Supply => ("atender", "ill-tab-supply"),
        Next::ComeBack => ("com-parceira", "ill-tab-come-back"),
        Next::Finished => ("encerrados", "ill-tab-finished"),
    }
}

/// What the form of a step sends, and the text of its button.
pub(super) const fn step(step: Step) -> (&'static str, &'static str) {
    match step {
        Step::Approve => ("aprovar", "ill-do-approve"),
        // Only a copy from our own shelves is made, and its page is another.
        Step::Make => ("fazer", "copies-do-make"),
        Step::Refuse => ("recusar", "ill-do-refuse"),
        Step::Ask => ("pedir", "ill-do-ask"),
        Step::PartnerAccepts => ("vai-enviar", "ill-do-accepts"),
        Step::PartnerRefuses => ("nao-pode", "ill-do-refuses"),
        Step::Receive => ("chegou", "ill-do-receive"),
        Step::SendBack => ("devolver", "ill-do-send-back"),
        Step::Send => ("mandar", "ill-do-send"),
        Step::Lose => ("perdido", "ill-do-lose"),
        Step::Deliver => ("entregue", "ill-do-deliver"),
        Step::Cancel => ("cancelar", "ill-do-cancel"),
        Step::Reopen => ("retomar", "ill-do-reopen"),
    }
}

/// Who asked; `names` when the account may read who a patron is.
pub(crate) fn asker(t: &I18n, asker: &AskerSeen, names: bool) -> String {
    match asker {
        AskerSeen::Patron { name, card, .. } if names => format!("{name} · {card}"),
        AskerSeen::Patron { .. } => t.get("ill-asker-hidden"),
        AskerSeen::Elsewhere => t.get("ill-asker-elsewhere"),
        AskerSeen::Forgotten => t.get("ill-asker-forgotten"),
        AskerSeen::Partner { name, .. } => name.clone(),
    }
}

/// The label of a field.
pub(crate) const fn field(field: RequestField) -> &'static str {
    match field {
        RequestField::Title => "ill-work-title",
        RequestField::Author => "ill-author",
        RequestField::Publisher => "ill-publisher",
        RequestField::Year => "ill-year",
        RequestField::Edition => "ill-edition",
        RequestField::Number => "ill-number",
        RequestField::Container => "ill-container",
        RequestField::Volume => "ill-volume",
        RequestField::Issue => "ill-issue",
        RequestField::Pages => "ill-pages-asked",
        RequestField::Chapters => "copies-chapters",
        RequestField::Note => "ill-note",
        RequestField::Reference => "ill-reference",
        RequestField::Reason => "ill-reason",
        RequestField::Comment => "ill-comment",
    }
}

/// Why nothing was written, and what to do about it.
pub(crate) fn refusal(t: &I18n, direction: Direction, refusal: &RequestRefusal) -> String {
    match refusal {
        RequestRefusal::Unknown => t.get("ill-refused-unknown"),
        RequestRefusal::Stale => t.get("ill-refused-stale"),
        RequestRefusal::NotNow {
            step: tried,
            state: at,
        } => t.get_texts(
            "ill-refused-now",
            &[
                ("step", &t.get(step(*tried).1)),
                ("state", &state(t, direction, (*at, None))),
            ],
        ),
        RequestRefusal::Ended(at) => t.get_with(
            "ill-refused-ended",
            "state",
            &state(t, direction, (*at, None)),
        ),
        RequestRefusal::Missing(missing) => {
            t.get_with("ill-refused-missing", "field", &t.get(field(*missing)))
        }
        RequestRefusal::BadText(long) => t.get_texts(
            "ill-refused-text",
            &[
                ("field", &t.get(field(*long))),
                ("most", &long.most().to_string()),
            ],
        ),
        RequestRefusal::PastDay(day) => t.get_with("ill-refused-day", "day", &shown(t, *day)),
        RequestRefusal::UnknownPatron => t.get("ill-refused-patron"),
        RequestRefusal::NoPatron => t.get("ill-refused-no-patron"),
        RequestRefusal::NotReached(why) => t.get(match why {
            Reach::NoAddress => "ill-refused-no-address",
            Reach::Unwanted | Reach::Reached => "ill-refused-unwanted",
        }),
        RequestRefusal::UnknownPartner => t.get("ill-refused-partner"),
        RequestRefusal::PartnerOutOfUse(name) => t.get_with("ill-refused-out-of-use", "name", name),
        RequestRefusal::PartnerDoesNot { name, kind } => t.get_with(
            match kind {
                RequestKind::Loan => "ill-refused-no-books",
                RequestKind::Copy => "ill-refused-no-copies",
            },
            "name",
            name,
        ),
        RequestRefusal::StillWaits(name) => t.get_with("ill-refused-still-waits", "name", name),
        RequestRefusal::WhichPartner => t.get("ill-refused-which"),
        RequestRefusal::UnknownName(name) => t.get_with("ill-refused-name", "name", name),
        RequestRefusal::UnknownBatch => t.get("ill-refused-batch"),
        RequestRefusal::NotAsked => t.get("ill-refused-not-asked"),
        RequestRefusal::NobodyChosen => t.get("ill-refused-nobody"),
        RequestRefusal::NoPartnerMail(name) => t.get_with("ill-refused-no-mail", "name", name),
        RequestRefusal::NoPartnerCode(name) => t.get_with("ill-refused-no-code", "name", name),
        RequestRefusal::SystemNote => t.get_with(
            "ill-refused-system-note",
            "most",
            &MAX_NOTE_CHARS.to_string(),
        ),
        RequestRefusal::MailText(why) => t.get(match why {
            NoticeTextError::Empty => "notices-error-text-empty",
            NoticeTextError::TooLong => "notices-error-text-long",
            // The two others are of a text with placeholders, which this one has none of.
            NoticeTextError::SubjectLines
            | NoticeTextError::ShortLines
            | NoticeTextError::UnknownPlaceholder(_) => "notices-error-text-subject",
        }),
        RequestRefusal::UnknownBranch => t.get("ill-refused-branch"),
        RequestRefusal::OtherBranch => t.get("ill-refused-other-branch"),
        RequestRefusal::BadBarcode => t.get("ill-refused-barcode"),
        RequestRefusal::BarcodeTaken { title } => {
            t.get_with("ill-refused-barcode-taken", "title", title)
        }
        RequestRefusal::UnknownPolicy => t.get("ill-refused-policy"),
        RequestRefusal::NoBook => t.get("ill-refused-no-book"),
        RequestRefusal::BookLent => t.get("ill-refused-lent"),
        RequestRefusal::BookOnTheWay => t.get("ill-refused-on-the-way"),
        RequestRefusal::BookStays => t.get("ill-refused-stays"),
        RequestRefusal::NoReturnDay => t.get("ill-refused-no-return-day"),
        RequestRefusal::NotOurs => t.get("ill-refused-not-ours"),
        // The page of the request says each reason with its source, as the desk does.
        RequestRefusal::NotLent(why) => t.get(why.message_key()),
        RequestRefusal::MayNotAsk(AskBar::Category) => t.get("opac-ill-bar-category"),
        RequestRefusal::MayNotAsk(AskBar::Expired(day)) => {
            t.get_with("opac-ill-bar-expired", "day", &shown(t, *day))
        }
        RequestRefusal::TermsToAccept(_) => t.get("ill-refused-terms"),
        RequestRefusal::BadAmount => t.get("ill-refused-amount"),
        RequestRefusal::Copy(_) => crate::copies::refusal(t, refusal),
        RequestRefusal::OverLimit(limit) => {
            let key = match (limit.of, limit.span) {
                (LimitOf::Patron, LimitSpan::Open) => "ill-refused-limit-patron-open",
                (LimitOf::Patron, LimitSpan::Year) => "ill-refused-limit-patron-year",
                (LimitOf::Branch, LimitSpan::Open) => "ill-refused-limit-branch-open",
                (LimitOf::Branch, LimitSpan::Year) => "ill-refused-limit-branch-year",
            };
            t.get_numbers(key, &[("limit", u64::from(limit.limit))])
        }
    }
}

/// When the terms were accepted, and with which answer (item 78).
pub(crate) fn terms_kept(t: &I18n, on: Date, answer: &str) -> String {
    let day = shown(t, on);
    if answer.is_empty() {
        t.get_with("ill-terms-kept", "day", &day)
    } else {
        t.get_texts("ill-terms-answered", &[("day", &day), ("answer", answer)])
    }
}

/// What was charged, and what is left to pay (item 81).
pub(crate) fn charged(t: &I18n, key: &str, amount: Money, owed: Money) -> String {
    let said = (money(t, amount), money(t, owed));
    t.get_texts(key, &[("amount", &said.0), ("owed", &said.1)])
}

/// What a patron did on the OPAC, for the History, which names no patron.
pub(super) fn logged_own(t: &I18n, command: &OwnCommand) -> String {
    match command {
        OwnCommand::Ask { details, .. } => {
            t.get_with("trail-ill-own-asked", "title", details.work.title.trim())
        }
        OwnCommand::GiveUp { .. } => t.get("trail-ill-own-gave-up"),
        OwnCommand::Say { .. } => t.get("trail-ill-own-said"),
    }
}

/// What a command did, for the History, which names no patron (item 29).
pub(super) fn logged(t: &I18n, command: &RequestCommand, asked: Option<&str>) -> String {
    match command {
        RequestCommand::Create { asker, details, .. } => {
            let key = match asker {
                Asker::Patron(_) => "trail-ill-asked-ours",
                Asker::Partner(_) => "trail-ill-asked-theirs",
            };
            t.get_with(key, "title", details.work.title.trim())
        }
        RequestCommand::Change { details, .. } => {
            t.get_with("trail-ill-changed", "title", details.work.title.trim())
        }
        RequestCommand::Act { act, .. } => {
            let why = |key: &str, reason: &str| t.get_with(key, "reason", reason.trim());
            match act {
                Act::Approve => t.get("trail-ill-approved"),
                Act::Refuse { reason } => why("trail-ill-refused", reason),
                Act::Ask {
                    partner,
                    by_mail,
                    system_number,
                    ..
                } => {
                    let key = if *by_mail {
                        "trail-ill-sent-by-mail"
                    } else if !system_number.is_empty() {
                        "trail-ill-sent-by-system"
                    } else {
                        "trail-ill-sent"
                    };
                    let number = partner.0.to_string();
                    t.get_with(key, "partner", asked.unwrap_or(&number))
                }
                Act::PartnerAccepts { .. } => match asked {
                    Some(partner) => t.get_with("trail-ill-promised-by", "partner", partner),
                    None => t.get("trail-ill-promised"),
                },
                Act::PartnerRefuses { reason, .. } => match asked {
                    Some(partner) => t.get_texts(
                        "trail-ill-partner-refused-by",
                        &[("partner", partner), ("reason", reason.trim())],
                    ),
                    None => why("trail-ill-partner-refused", reason),
                },
                Act::Receive(arrival) => {
                    t.get_with("trail-ill-received", "barcode", arrival.barcode.trim())
                }
                Act::SendBack => t.get("trail-ill-sent-back"),
                Act::Deliver => t.get("trail-ill-delivered"),
                Act::Cancel { reason } => why("trail-ill-cancelled", reason),
                Act::Reopen => t.get("trail-ill-reopened"),
            }
        }
        RequestCommand::Send { sending, .. } => {
            let day = (sending.until).map_or_else(String::new, |day| shown(t, day));
            t.get_texts(
                "trail-ill-ours-sent",
                &[("barcode", sending.barcode.trim()), ("day", &day)],
            )
        }
        RequestCommand::Lose { reason, .. } => {
            t.get_with("trail-ill-ours-lost", "reason", reason.trim())
        }
        RequestCommand::WantBack { day, .. } => match day {
            Some(day) => t.get_with("trail-ill-wanted-back", "day", &shown(t, *day)),
            None => t.get("trail-ill-wanted-back-none"),
        },
        RequestCommand::Price { cost, paid, .. } => {
            let said = |amount: Option<Money>| {
                amount.map_or_else(|| t.get("trail-ill-no-amount"), |amount| money(t, amount))
            };
            let said = (said(*cost), said(*paid));
            t.get_texts("trail-ill-priced", &[("cost", &said.0), ("paid", &said.1)])
        }
        RequestCommand::Name { name, .. } if name.trim().is_empty() => t.get("trail-ill-name-off"),
        RequestCommand::Name { name, .. } => t.get_with("trail-ill-named", "name", name.trim()),
        RequestCommand::Place { request, batch, .. } => {
            let number = request.0.to_string();
            match batch {
                Some(batch) => t.get_texts(
                    "trail-ill-placed",
                    &[("number", &number), ("batch", &batch.0.to_string())],
                ),
                None => t.get_with("trail-ill-taken-out", "number", &number),
            }
        }
        RequestCommand::TellPartner { partner, what, .. } => {
            let number = partner.0.to_string();
            t.get_texts(
                "trail-ill-partner-told",
                &[
                    ("partner", asked.unwrap_or(&number)),
                    ("what", &super::partner_told::told(t, *what)),
                ],
            )
        }
        RequestCommand::SeeNews { .. } => t.get("trail-ill-news-seen"),
        RequestCommand::Comment { .. } => t.get("trail-ill-commented"),
        RequestCommand::Tell { .. } => t.get("trail-ill-told"),
    }
}
