// SPDX-License-Identifier: GPL-3.0-or-later
//! The short text of a notice to a mobile number
//! (docs/specs/circulation/message-preferences.md, item 21).

use elzevir_app::notices::{NoticeAbout, NoticeItem, PendingNotice};
use elzevir_domain::auto_renewal::AutoRenewal;
use elzevir_domain::interlibrary_notices::RequestNotice;
use elzevir_domain::notice_text::{NoticeTextKind, fill};
use elzevir_web_templates::I18n;
use jiff::tz::TimeZone;

use crate::patrons::shown;
use crate::print_notices::{notice_kind, values_of};

/// The built-in short text of a notice in the language of `t`: one line, with the branch's
/// name first.
///
/// Koha Nexus: the SMS letters of its installer (section "31. MESSAGING").
#[must_use]
pub fn short_notice_text(t: &I18n, notice: &PendingNotice, time_zone: &TimeZone) -> String {
    // An overdue or returned Item, or one set aside, needs no date beside its title.
    let dated = matches!(
        notice.about,
        NoticeAbout::Advance | NoticeAbout::Due | NoticeAbout::AutoRenewal | NoticeAbout::Checkout
    );
    let item = |item: &NoticeItem| match (&item.due, item.renewal) {
        (_, Some(AutoRenewal::Refused(_))) => {
            t.get_texts("notice-mobile-not-renewed", &[("title", &item.title)])
        }
        (Some(due), _) if dated => {
            let date = shown(t, due.with_time_zone(time_zone.clone()).date());
            t.get_texts(
                "notice-mobile-item-due",
                &[("title", &item.title), ("date", &date)],
            )
        }
        _ => match &item.desk {
            Some(desk) => t.get_texts(
                "notice-mobile-item-desk",
                &[("title", &item.title), ("desk", desk)],
            ),
            None => item.title.clone(),
        },
    };
    let items = notice.items.iter().map(item).collect::<Vec<_>>().join("; ");
    let kind = notice_kind(&notice.about);
    // The library's short text, which the queue gives in the body (item 23).
    let text = notice
        .text
        .as_ref()
        .map_or_else(|| built_in_short_text(t, kind), |text| text.body.clone());
    let filled = values_of(t, notice, &items);
    let values = filled
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect::<Vec<_>>();
    // A value with nothing to say at the end leaves no space behind it.
    fill(&text, &values).trim_end().to_owned()
}

/// The built-in short text of `kind` in the language of `t`, with its placeholders, which a
/// library starts from when it writes its own (message-preferences.md, item 23).
#[must_use]
pub(crate) fn built_in_short_text(t: &I18n, kind: NoticeTextKind) -> String {
    let key = match kind {
        // Claims and orders go to a vendor's e-mail only, and so do a cancelled hold, a hold
        // placed and the messages about the account, so they have no short text.
        NoticeTextKind::Claim
        | NoticeTextKind::Order
        | NoticeTextKind::OrderClaim
        | NoticeTextKind::PartnerRequest
        | NoticeTextKind::HoldCancelled
        | NoticeTextKind::HoldPlaced
        | NoticeTextKind::HoldPlacedToLibrary
        | NoticeTextKind::LoanNote
        | NoticeTextKind::Request(RequestNotice::GivenUp | RequestNotice::NoteChanged)
        | NoticeTextKind::Booking(_)
        | NoticeTextKind::Work(_)
        | NoticeTextKind::Welcome
        | NoticeTextKind::PasswordChange
        | NoticeTextKind::Payment
        | NoticeTextKind::Writeoff => {
            return String::new();
        }
        NoticeTextKind::Overdue(_) => "notice-mobile-overdue",
        NoticeTextKind::Hold => "notice-mobile-hold",
        NoticeTextKind::EnrolmentEnding => "notice-mobile-expiry",
        NoticeTextKind::EnrolmentRenewed => "notice-mobile-enrolment-renewed",
        NoticeTextKind::HoldReminder => "notice-mobile-hold-reminder",
        NoticeTextKind::Advance => "notice-mobile-advance",
        NoticeTextKind::Due => "notice-mobile-due",
        NoticeTextKind::AutoRenewal => "notice-mobile-renewal",
        NoticeTextKind::Checkout => "notice-mobile-checkout",
        NoticeTextKind::Checkin => "notice-mobile-checkin",
        NoticeTextKind::Renewed => "notice-mobile-renewed",
        NoticeTextKind::AskedBack => "notice-mobile-asked-back",
        NoticeTextKind::Request(notice) => {
            let key = match notice {
                RequestNotice::Arrived => "notice-mobile-request-arrived",
                RequestNotice::Unavailable => "notice-mobile-request-unavailable",
                RequestNotice::CopyAsked => "notice-mobile-copy-asked",
                RequestNotice::CopyApproved => "notice-mobile-copy-approved",
                RequestNotice::CopyBeingMade => "notice-mobile-copy-being-made",
                RequestNotice::CopyReady => "notice-mobile-copy-ready",
                RequestNotice::CopyNotMade => "notice-mobile-copy-not-made",
                RequestNotice::News | RequestNotice::GivenUp | RequestNotice::NoteChanged => {
                    "notice-mobile-request-news"
                }
            };
            return t.get_texts(
                key,
                &[
                    ("library", "{library}"),
                    ("title", "{title}"),
                    ("reason", "{reason}"),
                    ("message", "{message}"),
                    ("files", "{files}"),
                ],
            );
        }
        NoticeTextKind::SerialAlert => {
            return t.get_texts(
                "notice-mobile-serial-alert",
                &[
                    ("library", "{library}"),
                    ("title", "{title}"),
                    ("issue", "{issue}"),
                    ("branch", "{branch}"),
                ],
            );
        }
        NoticeTextKind::Suggestion(decision) => {
            return t.get_texts(
                &format!("notice-mobile-suggestion-{}", decision.as_str()),
                &[
                    ("library", "{library}"),
                    ("title", "{title}"),
                    ("reason", "{reason}"),
                    ("hold", "{hold}"),
                ],
            );
        }
    };
    t.get_texts(
        key,
        &[
            ("library", "{library}"),
            ("items", "{items}"),
            ("date", "{date}"),
        ],
    )
}

/// `text` cut for a channel that takes at most `most` characters: to `most` − 3 and `...`
/// when longer; whole when `most` is 0.
///
/// Koha: `C4::Letters::EnqueueLetter` with `SMSSendMaxChar`.
#[must_use]
pub fn cut_to(text: &str, most: usize) -> String {
    if most == 0 || text.chars().count() <= most {
        return text.to_owned();
    }
    let kept: String = text.chars().take(most.saturating_sub(3)).collect();
    format!("{kept}...")
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::notices::NoticeId;
    use elzevir_domain::notice_text::NoticeText;

    fn notice(about: NoticeAbout, items: Vec<NoticeItem>) -> PendingNotice {
        PendingNotice {
            id: NoticeId(1),
            to: Some("+5544998765432".to_owned()),
            copies: Vec::new(),
            address: None,
            name: "Ana Silva".to_owned(),
            library: "Central".to_owned(),
            contact: elzevir_app::registries::BranchContact::default(),
            reply_to: None,
            about,
            items,
            left_out: 0,
            chat: None,
            text: None,
            language: None,
            translation: None,
        }
    }

    fn item(title: &str, due: Option<&str>, renewal: Option<AutoRenewal>) -> NoticeItem {
        NoticeItem {
            title: title.to_owned(),
            barcode: "0001".to_owned(),
            due: due.map(|due| due.parse().unwrap()),
            renewal,
            desk: None,
        }
    }

    const DUE: &str = "2026-12-10T23:59:00-03:00[America/Sao_Paulo]";

    #[test]
    fn each_notice_has_one_line_with_the_branch_first() {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let english = I18n::english().unwrap();
        let checkout = notice(
            NoticeAbout::Checkout,
            vec![
                item("Dom Casmurro", Some(DUE), None),
                item("Iracema", Some(DUE), None),
            ],
        );
        assert_eq!(
            short_notice_text(&english, &checkout, &zone),
            "Central: you borrowed Dom Casmurro (due 2026-12-10); Iracema (due 2026-12-10). \
             Thank you for your visit!"
        );
        let hold = notice(
            NoticeAbout::HoldWaiting(jiff::civil::date(2026, 12, 12)),
            vec![item("Dom Casmurro", None, None)],
        );
        assert_eq!(
            short_notice_text(&I18n::portuguese().unwrap(), &hold, &zone),
            "Central: sua reserva Dom Casmurro aguarda retirada até 12/12/2026."
        );
        let renewal = notice(
            NoticeAbout::AutoRenewal,
            vec![
                item(
                    "Dom Casmurro",
                    Some(DUE),
                    Some(AutoRenewal::Renewed { last: false }),
                ),
                item(
                    "Iracema",
                    Some(DUE),
                    Some(AutoRenewal::Refused(
                        elzevir_domain::auto_renewal::AutoRenewalRefusal::OnHold,
                    )),
                ),
            ],
        );
        assert_eq!(
            short_notice_text(&english, &renewal, &zone),
            "Central: automatic renewal: Dom Casmurro (due 2026-12-10); Iracema (not renewed)."
        );
        let overdue = notice(
            NoticeAbout::Overdue(elzevir_domain::notice::NoticeLevel::First),
            vec![item("Dom Casmurro", Some(DUE), None)],
        );
        assert_eq!(
            short_notice_text(&english, &overdue, &zone),
            "Central: overdue items: Dom Casmurro."
        );
    }

    #[test]
    fn the_librarys_short_text_takes_the_place_of_the_built_in_one() {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let mut own = notice(NoticeAbout::Checkin, vec![item("Dom Casmurro", None, None)]);
        own.text = Some(NoticeText {
            subject: String::new(),
            body: "Oi, {name}! {library} recebeu {items}.".to_owned(),
        });
        assert_eq!(
            short_notice_text(&I18n::english().unwrap(), &own, &zone),
            "Oi, Ana Silva! Central recebeu Dom Casmurro."
        );
        assert_eq!(
            built_in_short_text(&I18n::english().unwrap(), NoticeTextKind::Hold),
            "{library}: your hold {items} is waiting for you until {date}."
        );
    }

    #[test]
    fn a_decision_on_a_suggestion_names_the_title_and_the_reason() {
        use elzevir_app::notices::SuggestionAbout;
        use elzevir_domain::suggestion::SuggestionDecision;
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let english = I18n::english().unwrap();
        let decided = |decision, author: Option<&str>, reason: Option<&str>| {
            notice(
                NoticeAbout::Suggestion(SuggestionAbout {
                    decision,
                    title: "Rios do interior".to_owned(),
                    author: author.map(str::to_owned),
                    reason: reason.map(str::to_owned),
                    hold: None,
                }),
                Vec::new(),
            )
        };
        let rejected = decided(SuggestionDecision::Rejected, None, Some("Out of print"));
        assert_eq!(
            short_notice_text(&english, &rejected, &zone),
            "Central: your suggestion Rios do interior was declined. Reason: Out of print"
        );
        let (subject, body) = crate::notice_text(&english, &rejected, &zone);
        assert_eq!(subject, "Your purchase suggestion was declined");
        assert!(body.starts_with("Dear Ana Silva,"), "{body}");
        assert!(
            body.contains("Rios do interior\nAuthor: not given"),
            "{body}"
        );
        assert!(body.contains("Reason: Out of print"), "{body}");
        assert!(body.ends_with("Central"), "{body}");
        let accepted = decided(SuggestionDecision::Accepted, Some("Clara Mendes"), None);
        let (_, body) = crate::notice_text(&english, &accepted, &zone);
        assert!(body.contains("Author: Clara Mendes"), "{body}");
        assert!(!body.contains("Reason"), "{body}");
        // The library's own text uses the same placeholders.
        let mut own = decided(SuggestionDecision::Ordered, None, None);
        own.text = Some(NoticeText {
            subject: String::new(),
            body: "{library}: {title} ({reason})".to_owned(),
        });
        assert_eq!(
            short_notice_text(&english, &own, &zone),
            "Central: Rios do interior (not given)"
        );
    }

    #[test]
    fn an_arrival_says_what_there_is_to_say_of_the_hold() {
        use elzevir_app::notices::{SuggestionAbout, SuggestionHold};
        use elzevir_domain::suggestion::SuggestionDecision;
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let english = I18n::english().unwrap();
        let said = |hold| {
            let notice = notice(
                NoticeAbout::Suggestion(SuggestionAbout {
                    decision: SuggestionDecision::Available,
                    title: "Rios do interior".to_owned(),
                    author: None,
                    reason: None,
                    hold,
                }),
                Vec::new(),
            );
            let (_, body) = crate::notice_text(&english, &notice, &zone);
            (body, short_notice_text(&english, &notice, &zone))
        };
        let plain = "Central: your suggestion Rios do interior is available for loan.";
        let (body, short) = said(None);
        assert_eq!(short, plain);
        assert!(!body.contains("hold") && !body.contains('{'), "{body}");
        for (hold, words) in [
            (SuggestionHold::Offered, "place a hold in your account"),
            (SuggestionHold::Placed, "You already have a hold on it"),
        ] {
            let (body, short) = said(Some(hold));
            assert!(body.contains(words), "{body}");
            assert!(short.starts_with(plain) && short.contains(words), "{short}");
        }
    }

    #[test]
    fn a_serial_alert_names_the_issue_and_its_branch() {
        use elzevir_app::notices::SerialIssueAbout;
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let english = I18n::english().unwrap();
        let alert = |published| {
            notice(
                NoticeAbout::SerialIssue(SerialIssueAbout {
                    title: "Revista Fictícia".to_owned(),
                    issue: "v. 3, n. 2".to_owned(),
                    published,
                    branch: "Anexo".to_owned(),
                }),
                Vec::new(),
            )
        };
        let day = jiff::civil::date(2026, 11, 30);
        let dated = alert(Some(day));
        assert_eq!(
            short_notice_text(&english, &dated, &zone),
            "Central: new issue of Revista Fictícia: v. 3, n. 2, at Anexo."
        );
        let (subject, body) = crate::notice_text(&english, &dated, &zone);
        assert_eq!(subject, "New issue available: Revista Fictícia");
        assert!(body.starts_with("Dear Ana Silva,"), "{body}");
        assert!(
            body.contains(&format!(
                "Revista Fictícia\nIssue: v. 3, n. 2\nPublished: {}\nWhere: Anexo",
                shown(&english, day)
            )),
            "{body}"
        );
        assert!(body.ends_with("Central"), "{body}");
        let (_, body) = crate::notice_text(&english, &alert(None), &zone);
        assert!(body.contains("Published: not given"), "{body}");
        // The library's own text uses the same placeholders.
        let mut own = alert(None);
        own.text = Some(NoticeText {
            subject: String::new(),
            body: "{name}: {title} {issue} ({published}) {branch}".to_owned(),
        });
        assert_eq!(
            short_notice_text(&english, &own, &zone),
            "Ana Silva: Revista Fictícia v. 3, n. 2 (not given) Anexo"
        );
    }

    #[test]
    fn a_long_text_is_cut_as_koha_cuts_an_sms() {
        let long = "a".repeat(200);
        let cut = cut_to(&long, 160);
        assert_eq!(cut.chars().count(), 160);
        assert!(cut.ends_with("aaa..."));
        assert_eq!(cut_to("curto", 160), "curto");
        assert_eq!(cut_to(&long, 0), long);
        assert_eq!(cut_to("ação longa", 7), "ação...");
    }
}
