// SPDX-License-Identifier: GPL-3.0-or-later
//! The short text of a notice to a mobile number
//! (docs/specs/circulation/message-preferences.md, item 21).

use elzevir_app::notices::{NoticeAbout, NoticeItem, PendingNotice};
use elzevir_domain::auto_renewal::AutoRenewal;
use elzevir_domain::notice_text::{NoticeTextKind, fill};
use elzevir_web_templates::I18n;
use jiff::tz::TimeZone;

use crate::patrons::shown;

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
        _ => item.title.clone(),
    };
    let items = notice.items.iter().map(item).collect::<Vec<_>>().join("; ");
    let (kind, until) = match notice.about {
        NoticeAbout::Overdue(level) => (NoticeTextKind::Overdue(level), None),
        NoticeAbout::HoldWaiting(until) => (NoticeTextKind::Hold, Some(shown(t, until))),
        NoticeAbout::Advance => (NoticeTextKind::Advance, None),
        NoticeAbout::Due => (NoticeTextKind::Due, None),
        NoticeAbout::AutoRenewal => (NoticeTextKind::AutoRenewal, None),
        NoticeAbout::Checkout => (NoticeTextKind::Checkout, None),
        NoticeAbout::Checkin => (NoticeTextKind::Checkin, None),
    };
    // The library's short text, which the queue gives in the body (item 23).
    let text = notice
        .text
        .as_ref()
        .map_or_else(|| built_in_short_text(t, kind), |text| text.body.clone());
    fill(
        &text,
        &[
            ("name", notice.name.as_str()),
            ("library", notice.library.as_str()),
            ("items", items.as_str()),
            ("date", until.as_deref().unwrap_or_default()),
        ],
    )
}

/// The built-in short text of `kind` in the language of `t`, with its placeholders, which a
/// library starts from when it writes its own (message-preferences.md, item 23).
#[must_use]
pub(crate) fn built_in_short_text(t: &I18n, kind: NoticeTextKind) -> String {
    let key = match kind {
        NoticeTextKind::Overdue(_) => "notice-mobile-overdue",
        NoticeTextKind::Hold => "notice-mobile-hold",
        NoticeTextKind::Advance => "notice-mobile-advance",
        NoticeTextKind::Due => "notice-mobile-due",
        NoticeTextKind::AutoRenewal => "notice-mobile-renewal",
        NoticeTextKind::Checkout => "notice-mobile-checkout",
        NoticeTextKind::Checkin => "notice-mobile-checkin",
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
            address: None,
            name: "Ana Silva".to_owned(),
            library: "Central".to_owned(),
            reply_to: None,
            about,
            items,
            chat: None,
            text: None,
        }
    }

    fn item(title: &str, due: Option<&str>, renewal: Option<AutoRenewal>) -> NoticeItem {
        NoticeItem {
            title: title.to_owned(),
            barcode: "0001".to_owned(),
            due: due.map(|due| due.parse().unwrap()),
            renewal,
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
