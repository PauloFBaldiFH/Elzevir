// SPDX-License-Identifier: GPL-3.0-or-later
//! A notice's text filled in for a fictional reader, as each channel would give it
//! (docs/specs/circulation/notices.md, items 51 to 55).
//!
//! Koha's `svc/letters/preview` fills the text with a real loan or hold. Here every value
//! is invented, so the screen of the texts never shows a patron.

use elzevir_app::account_messages::{PaymentAbout, PaymentLine};
use elzevir_app::interlibrary::requests::WorkAsked;
use elzevir_app::notices::{
    BookingAbout, CancelledHoldAbout, LoanNoteAbout, NoticeAbout, NoticeId, NoticeItem,
    PendingNotice, PhoneChannel, PhoneReach, PlacedHoldAbout, RequestAbout, SerialIssueAbout,
    SuggestionAbout, SuggestionHold, WorkAbout,
};
use elzevir_app::registries::BranchContact;
use elzevir_domain::account::{DebitType, PaymentKind};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::auto_renewal::{AutoRenewal, AutoRenewalRefusal};
use elzevir_domain::booking::BookedPeriod;
use elzevir_domain::booking_notices::BookingNotice;
use elzevir_domain::catalog::Money;
use elzevir_domain::interlibrary::RequestKind;
use elzevir_domain::interlibrary_notices::RequestNotice;
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind, fill, uses};
use elzevir_domain::suggestion::SuggestionDecision;
use elzevir_domain::work_notices::WorkNotice;
use elzevir_web_templates::{I18n, NoticePreview, NoticePreviewCase, NoticePreviewMessage};
use jiff::{ToSpan, Zoned};

use crate::budgets::amount_text;
use crate::patrons::shown;
use crate::print_notices::notice_text;
use crate::short_notices::{cut_to, short_notice_text};

/// A text to preview, already checked as the save checks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Previewed {
    /// The subject and the body of the e-mail.
    Mail(NoticeText),
    /// The short text for the phone.
    Short(String),
}

/// What the fictional notices are written with.
pub(crate) struct Sample<'a> {
    /// The language the notices are in.
    pub(crate) t: &'a I18n,
    /// The language of the screen, for what it says about them.
    pub(crate) screen: &'a I18n,
    /// Now, in the library's time zone; the dates are around it.
    pub(crate) now: Zoned,
    /// The branch's name, which counts in the length of a text.
    pub(crate) library: String,
    /// How people reach it.
    pub(crate) contact: BranchContact,
}

impl Sample<'_> {
    /// The preview of `text` for a notice of `kind`; a short text goes by `channels`.
    pub(crate) fn preview(
        &self,
        kind: NoticeTextKind,
        text: &Previewed,
        channels: &[PhoneReach],
    ) -> NoticePreview {
        let used = |name: &str| match text {
            Previewed::Mail(text) => uses(&text.subject, name) || uses(&text.body, name),
            Previewed::Short(text) => uses(text, name),
        };
        let missing: Vec<String> = kind
            .may_be_missing()
            .iter()
            .filter(|name| used(name))
            .map(|name| self.missing_line(name))
            .collect();
        let messages = |complete| match text {
            Previewed::Mail(text) => vec![self.mail(kind, text, complete)],
            Previewed::Short(text) => self.short(kind, text, complete, channels),
        };
        let mut cases = vec![NoticePreviewCase {
            missing: Vec::new(),
            messages: messages(true),
        }];
        if !missing.is_empty() {
            cases.push(NoticePreviewCase {
                missing,
                messages: messages(false),
            });
        }
        NoticePreview {
            short: matches!(text, Previewed::Short(_)),
            cases,
        }
    }

    /// What takes the place of the placeholder `name` when it has no value (item 54).
    fn missing_line(&self, name: &str) -> String {
        let placeholder = format!("{{{name}}}");
        let said = match name {
            "author" => self.t.get("notice-suggestion-no-author"),
            "reason" => self.t.get("notice-suggestion-no-reason"),
            "published" => self.t.get("notice-serial-alert-no-date"),
            "message" => self.t.get("notice-work-no-message"),
            _ => String::new(),
        };
        if said.is_empty() {
            let key = "notices-preview-missing-empty";
            return self.screen.get_with(key, "placeholder", &placeholder);
        }
        self.screen.get_texts(
            "notices-preview-missing-said",
            &[("placeholder", &placeholder), ("text", &said)],
        )
    }

    fn mail(
        &self,
        kind: NoticeTextKind,
        text: &NoticeText,
        complete: bool,
    ) -> NoticePreviewMessage {
        let (subject, body) = if let Some(about) = self.about(kind, complete) {
            let notice = self.notice(about, text.clone());
            notice_text(self.t, &notice, self.now.time_zone())
        } else if kind == NoticeTextKind::PartnerRequest {
            let filled = self.partner_request(text, complete);
            (filled.subject, filled.body)
        } else {
            let filled = self.vendor_values(kind, complete);
            let values: Vec<(&str, &str)> = filled
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            (fill(&text.subject, &values), fill(&text.body, &values))
        };
        let channel = if kind.may_be_printed() {
            "notices-preview-email-print"
        } else {
            "notices-preview-email"
        };
        NoticePreviewMessage {
            channel: self.screen.get(channel),
            subject: Some(subject),
            text: body,
            length: None,
            cut: false,
        }
    }

    /// The short text by each channel, cut where the sender cuts it (item 52); nothing for a
    /// notice that never goes to a phone.
    fn short(
        &self,
        kind: NoticeTextKind,
        text: &str,
        complete: bool,
        channels: &[PhoneReach],
    ) -> Vec<NoticePreviewMessage> {
        let Some(about) = self.about(kind, complete).filter(|_| kind.has_short_text()) else {
            return Vec::new();
        };
        let text = NoticeText {
            subject: String::new(),
            body: text.to_owned(),
        };
        let whole = short_notice_text(self.t, &self.notice(about, text), self.now.time_zone());
        let count = whole.chars().count().to_string();
        channels
            .iter()
            .map(|reach| {
                let text = cut_to(&whole, reach.max_chars);
                let cut = text != whole;
                let length = if cut {
                    self.screen.get_texts(
                        "notices-preview-cut",
                        &[("count", &count), ("most", &reach.max_chars.to_string())],
                    )
                } else {
                    self.screen
                        .get_with("notices-preview-length", "count", &count)
                };
                NoticePreviewMessage {
                    channel: self.screen.get(match reach.channel {
                        PhoneChannel::WhatsApp => "notices-preview-whatsapp",
                        PhoneChannel::Sms => "notices-preview-sms",
                        PhoneChannel::Telegram => "notices-preview-telegram",
                    }),
                    subject: None,
                    text,
                    length: Some(length),
                    cut,
                }
            })
            .collect()
    }

    /// The fictional notice about `about`, with the library's `text`.
    fn notice(&self, about: NoticeAbout, text: NoticeText) -> PendingNotice {
        let items = self.items(&about);
        PendingNotice {
            id: NoticeId(0),
            to: None,
            copies: Vec::new(),
            address: None,
            name: format!(
                "{} {}",
                self.t.get("card-sample-1-given-name"),
                self.t.get("card-sample-1-surname")
            ),
            library: self.library.clone(),
            contact: self.contact.clone(),
            reply_to: None,
            about,
            items,
            left_out: 0,
            chat: None,
            text: Some(text),
            language: None,
            translation: None,
        }
    }

    /// The Items of a notice: two loans, so that a text shows how it reads with more than
    /// one line, or the one waiting for a hold (item 53).
    fn items(&self, about: &NoticeAbout) -> Vec<NoticeItem> {
        let item = |number: u8, days: Option<i64>, renewal| NoticeItem {
            title: self.t.get(&format!("notices-sample-title-{number}")),
            barcode: format!("90000{number}"),
            due: days.map(|days| self.now.saturating_add(days.days())),
            renewal,
            desk: None,
        };
        let two = |days| vec![item(1, days, None), item(2, days, None)];
        match about {
            NoticeAbout::Overdue(_) => two(Some(-5)),
            NoticeAbout::Advance => two(Some(2)),
            NoticeAbout::Due => two(Some(0)),
            NoticeAbout::Checkout | NoticeAbout::Renewed => two(Some(14)),
            NoticeAbout::AskedBack => two(Some(5)),
            NoticeAbout::Checkin | NoticeAbout::HoldReminder(_) => two(None),
            NoticeAbout::HoldWaiting(_) => vec![item(1, None, None)],
            NoticeAbout::AutoRenewal => vec![
                item(1, Some(14), Some(AutoRenewal::Renewed { last: false })),
                item(
                    2,
                    Some(0),
                    Some(AutoRenewal::Refused(AutoRenewalRefusal::OnHold)),
                ),
            ],
            NoticeAbout::Suggestion(_)
            | NoticeAbout::SerialIssue(_)
            | NoticeAbout::EnrolmentEnding(_)
            | NoticeAbout::EnrolmentRenewed(_)
            | NoticeAbout::HoldCancelled(_)
            | NoticeAbout::HoldPlaced(_)
            | NoticeAbout::LoanNote(_)
            | NoticeAbout::Request(_)
            | NoticeAbout::Booking(_)
            | NoticeAbout::Work(_)
            | NoticeAbout::Welcome(_)
            | NoticeAbout::PasswordChange
            | NoticeAbout::Payment(_) => Vec::new(),
        }
    }

    /// What a notice of `kind` to a patron is about, without the values that may be missing
    /// unless `complete`; `None` for an e-mail to a vendor or to a partner library.
    fn about(&self, kind: NoticeTextKind, complete: bool) -> Option<NoticeAbout> {
        let given = |key: &str| complete.then(|| self.t.get(key));
        Some(match kind {
            NoticeTextKind::Overdue(level) => NoticeAbout::Overdue(level),
            NoticeTextKind::Hold => {
                NoticeAbout::HoldWaiting(self.now.saturating_add(7.days()).date())
            }
            NoticeTextKind::HoldReminder => {
                NoticeAbout::HoldReminder(self.now.saturating_add(2.days()).date())
            }
            NoticeTextKind::EnrolmentEnding => {
                NoticeAbout::EnrolmentEnding(self.now.saturating_add(30.days()).date())
            }
            NoticeTextKind::EnrolmentRenewed => {
                NoticeAbout::EnrolmentRenewed(self.now.saturating_add(365.days()).date())
            }
            NoticeTextKind::Welcome => {
                NoticeAbout::Welcome(self.t.get("card-sample-1-card-number"))
            }
            NoticeTextKind::PasswordChange => NoticeAbout::PasswordChange,
            NoticeTextKind::Payment => NoticeAbout::Payment(self.payment(PaymentKind::Payment)),
            NoticeTextKind::Writeoff => NoticeAbout::Payment(self.payment(PaymentKind::Writeoff)),
            NoticeTextKind::Advance => NoticeAbout::Advance,
            NoticeTextKind::Due => NoticeAbout::Due,
            NoticeTextKind::AutoRenewal => NoticeAbout::AutoRenewal,
            NoticeTextKind::Checkout => NoticeAbout::Checkout,
            NoticeTextKind::Checkin => NoticeAbout::Checkin,
            NoticeTextKind::Renewed => NoticeAbout::Renewed,
            NoticeTextKind::AskedBack => NoticeAbout::AskedBack,
            NoticeTextKind::HoldPlaced | NoticeTextKind::HoldPlacedToLibrary => {
                NoticeAbout::HoldPlaced(PlacedHoldAbout {
                    to_library: kind == NoticeTextKind::HoldPlacedToLibrary,
                    title: self.t.get("notices-sample-title-1"),
                    pickup: self.library.clone(),
                    card: self.t.get("card-sample-1-card-number"),
                })
            }
            NoticeTextKind::LoanNote => NoticeAbout::LoanNote(LoanNoteAbout {
                title: self.t.get("notices-sample-title-1"),
                barcode: "0001".to_owned(),
                note: self.t.get("notices-sample-note"),
            }),
            NoticeTextKind::Request(notice) => NoticeAbout::Request(self.request(notice, complete)),
            NoticeTextKind::Work(notice) => NoticeAbout::Work(self.work(notice, complete)),
            NoticeTextKind::Suggestion(decision) => NoticeAbout::Suggestion(SuggestionAbout {
                decision,
                title: self.t.get("notices-sample-title-1"),
                author: given("notices-sample-author"),
                reason: given("notices-sample-reason"),
                hold: complete.then_some(match decision {
                    SuggestionDecision::Ordered => SuggestionHold::Placed,
                    _ => SuggestionHold::Offered,
                }),
            }),
            NoticeTextKind::SerialAlert => NoticeAbout::SerialIssue(SerialIssueAbout {
                title: self.t.get("notices-sample-periodical"),
                issue: self.t.get("notices-sample-issue"),
                published: complete.then(|| self.now.date()),
                branch: self.library.clone(),
            }),
            NoticeTextKind::HoldCancelled => NoticeAbout::HoldCancelled(CancelledHoldAbout {
                title: self.t.get("notices-sample-title-1"),
                reason: self.t.get("notices-sample-hold-reason"),
            }),
            NoticeTextKind::Booking(notice) => {
                NoticeAbout::Booking(self.booking(notice, given("notices-sample-hold-reason")))
            }
            NoticeTextKind::Claim
            | NoticeTextKind::Order
            | NoticeTextKind::OrderClaim
            | NoticeTextKind::PartnerRequest => {
                return None;
            }
        })
    }

    /// A booking of three days, a week from now.
    fn booking(&self, notice: BookingNotice, reason: Option<String>) -> BookingAbout {
        BookingAbout {
            notice,
            title: self.t.get("notices-sample-title-1"),
            period: BookedPeriod::days(
                self.now.saturating_add(7.days()).date(),
                self.now.saturating_add(9.days()).date(),
            ),
            reason,
        }
    }

    /// A request between libraries or for a copy, with what is said of it.
    fn request(&self, notice: RequestNotice, complete: bool) -> RequestAbout {
        let given = |key: &str| {
            if complete {
                self.t.get(key)
            } else {
                String::new()
            }
        };
        RequestAbout {
            notice,
            number: 12,
            title: self.t.get("notices-sample-title-1"),
            author: given("notices-sample-author"),
            said: match notice {
                RequestNotice::Arrived
                | RequestNotice::GivenUp
                | RequestNotice::CopyAsked
                | RequestNotice::CopyApproved
                | RequestNotice::CopyBeingMade => String::new(),
                RequestNotice::CopyReady => given("notices-sample-copy-file"),
                RequestNotice::Unavailable | RequestNotice::CopyNotMade => {
                    self.t.get("notices-sample-reason")
                }
                RequestNotice::News => self.t.get("notices-sample-news"),
                RequestNotice::NoteChanged => given("notices-sample-request-note"),
            },
            card: self.t.get("card-sample-1-card-number"),
        }
    }

    /// A work sent to the repository, with what the library says of it.
    fn work(&self, notice: WorkNotice, complete: bool) -> WorkAbout {
        let said = complete || notice != WorkNotice::Approved;
        WorkAbout {
            notice,
            title: self.t.get("notices-sample-title-1"),
            said: if said {
                self.t.get("notices-sample-work")
            } else {
                String::new()
            },
            opens: complete.then(|| self.now.date()),
        }
    }

    /// A payment of two debits, the second paid in part, so that a text shows both amounts of
    /// a line.
    fn payment(&self, kind: PaymentKind) -> PaymentAbout {
        let line = |debit, number: Option<u8>, paid, remaining| PaymentLine {
            debit,
            title: number.map(|number| self.t.get(&format!("notices-sample-title-{number}"))),
            paid: Money(paid),
            remaining: Money(remaining),
        };
        PaymentAbout {
            kind,
            amount: Money(12_50),
            lines: vec![
                line(DebitType::Overdue, Some(1), 4_50, 0),
                line(DebitType::NewCard, None, 8_00, 2_00),
            ],
        }
    }

    /// What is asked of a partner library, for a fictional book.
    fn partner_request(&self, text: &NoticeText, complete: bool) -> NoticeText {
        let asked = crate::interlibrary::partner_mail::About {
            number: 12,
            kind: RequestKind::Loan,
            work: &WorkAsked {
                title: self.t.get("notices-sample-title-1"),
                author: self.t.get("notices-sample-author"),
                ..WorkAsked::default()
            },
            needed_by: complete.then(|| self.now.saturating_add(30.days()).date()),
        };
        asked.written(self.t, (&self.library, &self.contact), text)
    }

    /// The values of an e-mail to a fictional vendor, its lines written with the messages
    /// of the real ones.
    fn vendor_values(&self, kind: NoticeTextKind, complete: bool) -> Vec<(&'static str, String)> {
        let t = self.t;
        let past = shown(t, self.now.saturating_add((-30).days()).date());
        let price = amount_text(t, Amount::clamped(45_000_000));
        let title = t.get("notices-sample-title-1");
        let basket = t.get("notices-sample-basket");
        let line = match kind {
            NoticeTextKind::Claim => t.get_texts(
                "notice-claim-issue-no-issn",
                &[
                    ("title", &t.get("notices-sample-periodical")),
                    ("number", &t.get("notices-sample-issue")),
                    ("date", &past),
                ],
            ),
            NoticeTextKind::OrderClaim => t.get_texts(
                "notice-order-claim-line",
                &[
                    ("title", &title),
                    ("basket", &basket),
                    ("closed", &past),
                    ("remaining", "1"),
                    ("quantity", "2"),
                    ("price", &price),
                ],
            ),
            _ => t.get_texts(
                "notice-order-line-no-currency",
                &[("title", &title), ("quantity", "2"), ("price", &price)],
            ),
        };
        let contact = if complete {
            t.get("notices-sample-contact")
        } else {
            String::new()
        };
        vec![
            ("vendor", t.get("notices-sample-vendor")),
            ("contact", contact),
            ("basket", basket),
            ("issues", line.clone()),
            ("lines", line),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::print_notices::built_in_text;
    use crate::short_notices::built_in_short_text;
    use elzevir_domain::suggestion::SuggestionDecision;

    fn sample(t: &I18n) -> Sample<'_> {
        Sample {
            t,
            screen: t,
            now: "2026-12-10T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            library: "Central".to_owned(),
            contact: BranchContact {
                address: Some("Rua das Flores, 10".to_owned()),
                ..BranchContact::default()
            },
        }
    }

    const EVERY: [PhoneReach; 3] = [
        PhoneReach {
            channel: PhoneChannel::Telegram,
            max_chars: 0,
        },
        PhoneReach {
            channel: PhoneChannel::WhatsApp,
            max_chars: 0,
        },
        PhoneReach {
            channel: PhoneChannel::Sms,
            max_chars: 60,
        },
    ];

    #[test]
    fn every_built_in_text_reads_whole_in_both_languages() {
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for kind in NoticeTextKind::ALL {
                let mail = Previewed::Mail(built_in_text(&t, kind));
                let short = built_in_short_text(&t, kind);
                assert_eq!(kind.has_short_text(), !short.is_empty(), "{kind:?}");
                let short = kind.has_short_text().then_some(Previewed::Short(short));
                for text in std::iter::once(mail).chain(short) {
                    let preview = sample(&t).preview(kind, &text, &EVERY);
                    for message in preview.cases.iter().flat_map(|case| &case.messages) {
                        let all = format!("{:?} {}", message.subject, message.text);
                        assert!(!all.contains(['{', '}']), "{kind:?}: {all}");
                        assert!(!message.text.trim().is_empty(), "{kind:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_return_notice_is_signed_and_an_issue_without_a_date_says_only_that() {
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let text = built_in_text(&t, NoticeTextKind::Checkin);
            assert!(text.body.ends_with("{library}"), "{}", text.body);
            assert!(!t.get("notice-claim-no-date").contains('\n'));
        }
    }

    #[test]
    fn the_dates_are_around_today_and_the_mail_may_be_paper() {
        let t = I18n::english().unwrap();
        let text = Previewed::Mail(NoticeText {
            subject: "{library}".to_owned(),
            body: "{name}\n{items}".to_owned(),
        });
        let overdue = NoticeTextKind::Overdue(elzevir_domain::notice::NoticeLevel::First);
        let preview = sample(&t).preview(overdue, &text, &[]);
        let [case] = preview.cases.as_slice() else {
            panic!("{preview:?}");
        };
        let message = case.messages.first().unwrap();
        assert_eq!(message.channel, "E-mail and paper");
        assert_eq!(message.subject.as_deref(), Some("Central"));
        assert_eq!(
            message.text,
            "Beatriz Fictícia Andrade\n\
             - The Lighthouse Letters (900001), due 2026-12-05\n\
             - Rivers of the Interior (900002), due 2026-12-05"
        );
    }

    #[test]
    fn sms_is_cut_where_whatsapp_and_telegram_are_whole() {
        let t = I18n::english().unwrap();
        let text = Previewed::Short("{library}: {items}. Thank you for your visit!".to_owned());
        let preview = sample(&t).preview(NoticeTextKind::Checkout, &text, &EVERY);
        let messages = &preview.cases.first().unwrap().messages;
        let [telegram, whatsapp, sms] = messages.as_slice() else {
            panic!("{messages:?}");
        };
        assert_eq!(telegram.text, whatsapp.text);
        assert!(whatsapp.text.ends_with("visit!") && !whatsapp.cut);
        assert!(sms.cut && sms.text.ends_with("..."));
        assert_eq!(sms.text.chars().count(), 60);
        let count = whatsapp.text.chars().count();
        assert_eq!(
            sms.length.as_deref(),
            Some(
                format!("Cut: the text has {count} characters and this channel takes 60.").as_str()
            )
        );
    }

    #[test]
    fn a_value_that_may_be_missing_is_shown_missing_only_when_the_text_uses_it() {
        let t = I18n::english().unwrap();
        let kind = NoticeTextKind::Suggestion(SuggestionDecision::Rejected);
        let mail = |body: &str| {
            Previewed::Mail(NoticeText {
                subject: "{title}".to_owned(),
                body: body.to_owned(),
            })
        };
        let used = sample(&t).preview(kind, &mail("By {author}"), &[]);
        let [full, without] = used.cases.as_slice() else {
            panic!("{used:?}");
        };
        assert_eq!(full.messages.first().unwrap().text, "By Clara Imaginária");
        assert_eq!(without.messages.first().unwrap().text, "By not given");
        assert_eq!(without.missing, ["{author}: the notice says “not given”."]);
        let unused = sample(&t).preview(kind, &mail("Hello, {name}"), &[]);
        assert_eq!(unused.cases.len(), 1);
        // A vendor's contact without a name leaves its place empty.
        let order = sample(&t).preview(NoticeTextKind::Order, &mail("To {contact}."), &[]);
        let without = order.cases.last().unwrap();
        assert_eq!(without.missing, ["{contact}: its place stays empty."]);
        assert_eq!(without.messages.first().unwrap().text, "To .");
    }
}
