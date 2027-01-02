// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's letters for the switch: the decisions on a suggestion, the basket's order, the
//! claim of late lines and the cancelled hold become the library's notice texts when they say the same thing
//! with Elzevir's placeholders (docs/specs/migration/koha-cutover.md, item 9d).

use std::collections::BTreeMap;

use elzevir_domain::booking_notices::BookingNotice;
use elzevir_domain::interlibrary_notices::RequestNotice;
use elzevir_domain::language::Language;
use elzevir_domain::notice_text::{NoticeText, NoticeTextError, NoticeTextKind, checked_text};
use elzevir_domain::suggestion::SuggestionDecision;

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};
use crate::koha_languages::language_of;

/// A row of `letter` of the acquisitions modules, as the dump has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaLetter {
    /// `id`, Koha's key.
    pub id: u64,
    /// `module`, such as `suggestions`.
    pub module: String,
    /// `code`, such as `ACCEPTED`.
    pub code: String,
    /// `branchcode`, empty for every branch.
    pub branch: String,
    /// `is_html` is set.
    pub html: bool,
    /// `title`, the subject.
    pub title: String,
    /// `content`, the body.
    pub content: String,
    /// `message_transport_type`, such as `email`.
    pub transport: String,
    /// `lang`, `default` for every language.
    pub language: String,
}

/// Why a letter does not come.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum LetterLeftOut {
    /// It is for one branch and goes to a vendor: those have only the library's text.
    Branch,
    /// It is for a branch the Elzevir does not have.
    UnknownBranch,
    /// It is for another transport than e-mail.
    Transport,
    /// It is for one language Elzevir has no interface in, or that Koha did not use.
    Language,
    /// Elzevir has no notice for its code.
    NoNotice,
    /// It is marked as HTML; Elzevir's notices are plain text.
    Html,
    /// A placeholder or directive of Koha's with no counterpart, as the letter writes it.
    Markup(String),
    /// What is left is not a notice text: empty, too long, or a subject of two lines.
    Text(NoticeTextError),
}

/// What the switch brings of the letters, and what it leaves out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LettersPlan {
    /// The texts, with Koha's key, one per notice.
    pub texts: Vec<(u64, NoticeTextKind, NoticeText)>,
    /// The texts of a language, with Koha's key, one per notice and language: none unless
    /// `TranslateNotices` was on (docs/specs/opac/language.md, item 27).
    pub translations: Vec<(u64, NoticeTextKind, Language, NoticeText)>,
    /// The texts of one branch (docs/specs/circulation/notices.md, item 58).
    pub of_branches: Vec<BranchLetter>,
    /// The letters left out, with Koha's key, module and code.
    pub left: Vec<(u64, String, String, LetterLeftOut)>,
}

/// A letter that one branch has of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchLetter {
    /// Koha's key.
    pub id: u64,
    /// `branchcode`.
    pub branch: String,
    /// The notice.
    pub kind: NoticeTextKind,
    /// The language; none for the text of every language.
    pub language: Option<Language>,
    /// The text.
    pub text: NoticeText,
}

/// The modules whose letters the switch reads, all of them: those with no notice are
/// reported as left out.
const MODULES: [&str; 4] = ["suggestions", "orderacquisition", "claimacquisition", "ill"];

/// Whether the switch reads the letter `code` of `module`. Of circulation, those of the copies
/// of articles; of the holds, only the letter of a cancelled hold: the others are among what does not come (`koha_left_behind`).
pub(crate) fn is_read(module: &[u8], code: &[u8]) -> bool {
    MODULES.iter().any(|read| read.as_bytes() == module)
        || (module == b"reserves" && code == b"HOLD_CANCELLATION")
        || (module == b"circulation" && code.starts_with(b"AR_"))
}

/// Reads the rows of `letter` that [`is_read`] keeps into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables.get(&Table::Letters).map_or(&[][..], Vec::as_slice);
    for row in rows {
        let Some(id) = number(text(row, "id").as_deref()) else {
            continue;
        };
        let field = |column| text(row, column).unwrap_or_default();
        plan.letters.push(KohaLetter {
            id,
            module: field("module"),
            code: field("code"),
            branch: field("branchcode"),
            html: text(row, "is_html")
                .as_deref()
                .is_some_and(|flag| flag != "0"),
            title: field("title"),
            content: field("content"),
            transport: field("message_transport_type"),
            language: field("lang"),
        });
    }
}

/// The notice of a module and code.
///
/// Koha: the `suggestions` letters of `C4::Suggestions::ModSuggestion`, `ACQORDER` of
/// `C4::Letters::SendAlerts` for `orderacquisition` and `ACQCLAIM` for `claimacquisition`,
/// `HOLD_CANCELLATION` of `Koha::Hold::cancel` for `reserves`, those of
/// `Koha::ILL::Request` for `ill`, and those of `Koha::ArticleRequest::notify` for
/// `circulation`.
#[must_use]
pub fn notice_of(module: &str, code: &str) -> Option<NoticeTextKind> {
    let decision = |decision| Some(NoticeTextKind::Suggestion(decision));
    let request = |notice| Some(NoticeTextKind::Request(notice));
    let booking = |notice| Some(NoticeTextKind::Booking(notice));
    match (module, code) {
        ("suggestions", "ACCEPTED") => decision(SuggestionDecision::Accepted),
        ("suggestions", "REJECTED") => decision(SuggestionDecision::Rejected),
        ("suggestions", "ORDERED") => decision(SuggestionDecision::Ordered),
        ("suggestions", "AVAILABLE") => decision(SuggestionDecision::Available),
        ("orderacquisition", "ACQORDER") => Some(NoticeTextKind::Order),
        ("claimacquisition", "ACQCLAIM") => Some(NoticeTextKind::OrderClaim),
        ("reserves", "HOLD_CANCELLATION") => Some(NoticeTextKind::HoldCancelled),
        ("bookings", "BOOKING_CONFIRMATION") => booking(BookingNotice::Made),
        ("bookings", "BOOKING_MODIFICATION") => booking(BookingNotice::Changed),
        ("bookings", "BOOKING_CANCELLATION") => booking(BookingNotice::Cancelled),
        ("ill", "ILL_PICKUP_READY") => request(RequestNotice::Arrived),
        ("ill", "ILL_REQUEST_UNAVAIL") => request(RequestNotice::Unavailable),
        ("ill", "ILL_REQUEST_UPDATE") => request(RequestNotice::News),
        ("ill", "ILL_REQUEST_CANCEL") => request(RequestNotice::GivenUp),
        ("ill", "ILL_REQUEST_MODIFIED") => request(RequestNotice::NoteChanged),
        ("circulation", "AR_REQUESTED") => request(RequestNotice::CopyAsked),
        ("circulation", "AR_PENDING") => request(RequestNotice::CopyApproved),
        ("circulation", "AR_PROCESSING") => request(RequestNotice::CopyBeingMade),
        ("circulation", "AR_COMPLETED") => request(RequestNotice::CopyReady),
        ("circulation", "AR_CANCELED") => request(RequestNotice::CopyNotMade),
        ("ill", "ILL_PARTNER_REQ") => Some(NoticeTextKind::PartnerRequest),
        _ => None,
    }
}

impl KohaPlan {
    /// The letters as notice texts, and those left out with why, in Koha's order.
    #[must_use]
    pub fn letters_plan(&self) -> LettersPlan {
        let mut plan = LettersPlan::default();
        for letter in &self.letters {
            let language = Some(letter.language.as_str())
                .filter(|code| self.notices_by_language && *code != "default")
                .and_then(language_of);
            let answer = match language {
                _ if !letter.branch.is_empty() => {
                    branch_letter(letter, language).and_then(|letter| {
                        let same = |known: &BranchLetter| {
                            (&known.branch, known.kind, known.language)
                                == (&letter.branch, letter.kind, letter.language)
                        };
                        if plan.of_branches.iter().any(same) {
                            return Err(LetterLeftOut::Language);
                        }
                        plan.of_branches.push(letter);
                        Ok(())
                    })
                }
                None => letter_text(letter).map(|(kind, text)| {
                    plan.texts.push((letter.id, kind, text));
                }),
                Some(language) => translated_letter(letter).and_then(|(kind, text)| {
                    let mut written = plan.translations.iter();
                    if written.any(|(_, known, spoken, _)| (*known, *spoken) == (kind, language)) {
                        return Err(LetterLeftOut::Language);
                    }
                    plan.translations.push((letter.id, kind, language, text));
                    Ok(())
                }),
            };
            if let Err(why) = answer {
                plan.left
                    .push((letter.id, letter.module.clone(), letter.code.clone(), why));
            }
        }
        plan
    }
}

/// The text of a letter of one branch, read as the library's is.
fn branch_letter(
    letter: &KohaLetter,
    language: Option<Language>,
) -> Result<BranchLetter, LetterLeftOut> {
    let library = KohaLetter {
        branch: String::new(),
        ..letter.clone()
    };
    let (kind, text) = match language {
        Some(_) => translated_letter(&library)?,
        None => letter_text(&library)?,
    };
    if !kind.of_a_branch() {
        return Err(LetterLeftOut::Branch);
    }
    Ok(BranchLetter {
        id: letter.id,
        branch: letter.branch.clone(),
        kind,
        language,
        text,
    })
}

/// [`letter_text`] of a letter of one language, read as the one of every language is.
fn translated_letter(letter: &KohaLetter) -> Result<(NoticeTextKind, NoticeText), LetterLeftOut> {
    letter_text(&KohaLetter {
        language: "default".to_owned(),
        ..letter.clone()
    })
}

/// The notice and text a letter becomes, or why it does not come.
fn letter_text(letter: &KohaLetter) -> Result<(NoticeTextKind, NoticeText), LetterLeftOut> {
    let kind = notice_of(&letter.module, &letter.code).ok_or(LetterLeftOut::NoNotice)?;
    if !letter.branch.is_empty() {
        return Err(LetterLeftOut::Branch);
    }
    if letter.transport != "email" {
        return Err(LetterLeftOut::Transport);
    }
    if letter.language != "default" {
        return Err(LetterLeftOut::Language);
    }
    if letter.html {
        return Err(LetterLeftOut::Html);
    }
    let text = NoticeText {
        subject: translated(kind, &letter.title)?,
        body: translated(kind, &letter.content)?,
    };
    checked_text(kind, &text)
        .map(|text| (kind, text))
        .map_err(LetterLeftOut::Text)
}

/// A piece of a letter.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece<'a> {
    /// Text as written.
    Text(&'a str),
    /// A placeholder, `<<table.column>>` or `[% object.field %]`: as written, its syntax
    /// and its name.
    Placeholder(String, Syntax, &'a str),
}

/// Which of Koha's two placeholder syntaxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Syntax {
    /// `<<table.column>>`.
    Angles,
    /// Template Toolkit's `[% object.field %]`.
    Template,
}

/// The pieces of `text`: placeholders where they close, text everywhere else.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let next = [("<<", ">>", Syntax::Angles), ("[%", "%]", Syntax::Template)]
            .into_iter()
            .filter_map(|(open, close, syntax)| {
                let (before, after) = rest.split_once(open)?;
                let (inner, tail) = after.split_once(close)?;
                Some((before, inner, tail, open, close, syntax))
            })
            .min_by_key(|(before, ..)| before.len());
        let Some((before, inner, tail, open, close, syntax)) = next else {
            pieces.push(Piece::Text(rest));
            break;
        };
        if !before.is_empty() {
            pieces.push(Piece::Text(before));
        }
        pieces.push(Piece::Placeholder(
            format!("{open}{inner}{close}"),
            syntax,
            inner.trim(),
        ));
        rest = tail;
    }
    pieces
}

/// Elzevir's placeholder for Koha's, in the notice `kind`.
fn counterpart(kind: NoticeTextKind, syntax: Syntax, name: &str) -> Option<&'static str> {
    if matches!(
        kind,
        NoticeTextKind::Request(_) | NoticeTextKind::PartnerRequest
    ) {
        return of_a_request(syntax, name).filter(|ours| kind.placeholders().contains(ours));
    }
    if matches!(kind, NoticeTextKind::Booking(_)) {
        return of_a_booking(syntax, name).filter(|ours| kind.placeholders().contains(ours));
    }
    let suggestion = matches!(kind, NoticeTextKind::Suggestion(_));
    let cancelled = matches!(kind, NoticeTextKind::HoldCancelled);
    let order = matches!(kind, NoticeTextKind::Order);
    let vendor = matches!(kind, NoticeTextKind::Order | NoticeTextKind::OrderClaim);
    match (syntax, name) {
        (Syntax::Angles, "branches.branchname") | (Syntax::Template, "branch.branchname")
            if suggestion || cancelled =>
        {
            Some("library")
        }
        (Syntax::Angles, "branches.branchphone") | (Syntax::Template, "branch.branchphone")
            if suggestion || cancelled =>
        {
            Some("phone")
        }
        (Syntax::Angles, "branches.branchemail") | (Syntax::Template, "branch.branchemail")
            if suggestion || cancelled =>
        {
            Some("email")
        }
        (Syntax::Angles, "branches.branchurl") | (Syntax::Template, "branch.branchurl")
            if suggestion || cancelled =>
        {
            Some("site")
        }
        (_, "biblio.title") if cancelled => Some("title"),
        // Koha writes the reason's code here; Elzevir writes its name.
        (Syntax::Angles, "reserves.cancellation_reason")
        | (Syntax::Template, "hold.cancellation_reason")
            if cancelled =>
        {
            Some("reason")
        }
        (Syntax::Angles, "suggestions.title") | (Syntax::Template, "suggestion.title")
            if suggestion =>
        {
            Some("title")
        }
        (Syntax::Angles, "suggestions.author") | (Syntax::Template, "suggestion.author")
            if suggestion =>
        {
            Some("author")
        }
        (Syntax::Angles, "suggestions.reason") | (Syntax::Template, "suggestion.reason")
            if suggestion =>
        {
            Some("reason")
        }
        (Syntax::Angles, "aqbooksellers.name") | (Syntax::Template, "bookseller.name")
            if vendor =>
        {
            Some("vendor")
        }
        (Syntax::Angles, "aqcontacts.name") if vendor => Some("contact"),
        (Syntax::Angles, "aqbasket.basketname") | (Syntax::Template, "basket.basketname")
            if order =>
        {
            Some("basket")
        }
        _ => None,
    }
}

/// The counterpart in the messages about a request to another library, whichever of them has
/// it (docs/specs/circulation/interlibrary-loan.md, item 95).
///
/// Koha: `Koha::ILL::Request::get_notice`.
fn of_a_request(syntax: Syntax, name: &str) -> Option<&'static str> {
    Some(match (syntax, name) {
        (Syntax::Angles, "branches.branchname") | (Syntax::Template, "branch.branchname") => {
            "library"
        }
        (Syntax::Angles, "branches.branchphone") | (Syntax::Template, "branch.branchphone") => {
            "phone"
        }
        (Syntax::Angles, "branches.branchemail") | (Syntax::Template, "branch.branchemail") => {
            "email"
        }
        (Syntax::Angles, "branches.branchurl") | (Syntax::Template, "branch.branchurl") => "site",
        (Syntax::Angles, "illrequests.illrequest_id" | "article_requests.id")
        | (Syntax::Template, "illrequest.illrequest_id" | "article_request.id") => "number",
        (Syntax::Angles, "borrowers.cardnumber") | (Syntax::Template, "borrower.cardnumber") => {
            "card"
        }
        (Syntax::Angles, "illrequests.notesopac") | (Syntax::Template, "illrequest.notesopac") => {
            "note"
        }
        (Syntax::Template, "article_request.urls") => "files",
        (_, "reason") => "reason",
        (Syntax::Angles, "article_requests.title")
        | (Syntax::Template, "article_request.title")
        | (_, "ill_bib_title") => "title",
        (Syntax::Angles, "article_requests.author")
        | (Syntax::Template, "article_request.author")
        | (_, "ill_bib_author") => "author",
        (_, "additional_text") => "message",
        (_, "ill_full_metadata") => "work",
        _ => return None,
    })
}

/// The counterpart in the messages about a booking.
///
/// Koha: `Koha::Booking::_send_notice`, which gives the letter the booking alone.
fn of_a_booking(syntax: Syntax, name: &str) -> Option<&'static str> {
    if syntax != Syntax::Template {
        return None;
    }
    Some(match name {
        "booking.pickup_library.branchname" => "library",
        "booking.pickup_library.branchphone" => "phone",
        "booking.pickup_library.branchemail" => "email",
        "booking.pickup_library.branchurl" => "site",
        "booking.biblio.title" => "title",
        "booking.start_date | $KohaDates" => "first",
        "booking.end_date | $KohaDates" => "last",
        "booking.cancellation_reason" => "reason",
        _ => return None,
    })
}

/// Whether the notice names its patron.
fn names_the_patron(kind: NoticeTextKind) -> bool {
    match kind {
        NoticeTextKind::Suggestion(_)
        | NoticeTextKind::HoldCancelled
        | NoticeTextKind::Booking(_) => true,
        NoticeTextKind::Request(_) => kind.placeholders().contains(&"name"),
        _ => false,
    }
}

/// The parts of a branch's address in Koha, which Elzevir keeps as one text.
const ADDRESS_PARTS: [&str; 7] = [
    "branchaddress1",
    "branchaddress2",
    "branchaddress3",
    "branchcity",
    "branchstate",
    "branchzip",
    "branchcountry",
];

/// Whether a placeholder names a part of the branch's address.
fn address_part(syntax: Syntax, name: &str) -> bool {
    let part = match syntax {
        Syntax::Angles => name.strip_prefix("branches."),
        Syntax::Template => name.strip_prefix("branch."),
    };
    part.is_some_and(|part| ADDRESS_PARTS.contains(&part))
}

/// How many pieces after `index` go on with the address that starts there: its other parts,
/// with nothing between them but spaces, line ends and signs.
fn address_after(pieces: &[Piece<'_>], index: usize) -> usize {
    let mut end = 0;
    for (at, piece) in pieces.iter().enumerate().skip(index + 1) {
        match piece {
            Piece::Placeholder(_, syntax, name) if address_part(*syntax, name) => end = at - index,
            Piece::Text(between)
                if between
                    .chars()
                    .all(|c| c.is_whitespace() || ",;.-/()–".contains(c)) => {}
            _ => break,
        }
    }
    end
}

/// Whether a placeholder names the patron's first name or surname.
fn patron_part(syntax: Syntax, name: &str, part: &str) -> bool {
    match syntax {
        Syntax::Angles => name.strip_prefix("borrowers.") == Some(part),
        Syntax::Template => name.strip_prefix("borrower.") == Some(part),
    }
}

/// `text` with Koha's placeholders written as Elzevir's, or the first one without a
/// counterpart.
fn translated(kind: NoticeTextKind, text: &str) -> Result<String, LetterLeftOut> {
    let text = lines_block(kind, text)?;
    let pieces = pieces(&text);
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while let Some(piece) = pieces.get(index) {
        match piece {
            Piece::Text(written) => {
                if let Some(markup) = stray_markup(written) {
                    return Err(LetterLeftOut::Markup(markup));
                }
                out.push_str(written);
            }
            Piece::Placeholder(written, syntax, name) => {
                let (syntax, name) = (*syntax, *name);
                if names_the_patron(kind)
                    && patron_part(syntax, name, "firstname")
                    && let Some(skip) = surname_after(&pieces, index, syntax)
                {
                    out.push_str("{name}");
                    index += skip;
                } else if kind.placeholders().contains(&"address") && address_part(syntax, name) {
                    out.push_str("{address}");
                    index += address_after(&pieces, index);
                } else if let Some(placeholder) = counterpart(kind, syntax, name) {
                    out.push('{');
                    out.push_str(placeholder);
                    out.push('}');
                } else {
                    return Err(LetterLeftOut::Markup(written.clone()));
                }
            }
        }
        index += 1;
    }
    Ok(out)
}

/// How many pieces after `index` make the surname that follows the first name with only
/// spaces between, in the same syntax.
fn surname_after(pieces: &[Piece<'_>], index: usize, syntax: Syntax) -> Option<usize> {
    let mut next = index + 1;
    if let Some(Piece::Text(between)) = pieces.get(next) {
        if !between.chars().all(|c| c == ' ' || c == '\t') {
            return None;
        }
        next += 1;
    }
    match pieces.get(next) {
        Some(Piece::Placeholder(_, surname_syntax, name))
            if *surname_syntax == syntax && patron_part(syntax, name, "surname") =>
        {
            Some(next - index)
        }
        _ => None,
    }
}

/// `text` with each `<order>...</order>` block as `{lines}` for an order or a claim.
fn lines_block(kind: NoticeTextKind, text: &str) -> Result<String, LetterLeftOut> {
    if !matches!(kind, NoticeTextKind::Order | NoticeTextKind::OrderClaim) {
        return Ok(text.to_owned());
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("<order>") {
        let Some((_, tail)) = after.split_once("</order>") else {
            return Err(LetterLeftOut::Markup("<order>".to_owned()));
        };
        out.push_str(before);
        out.push_str("{lines}");
        rest = tail;
    }
    out.push_str(rest);
    Ok(out)
}

/// The first piece of Koha's markup left in plain text: an unclosed placeholder, a
/// directive's end, or the `<order>` tags outside a block.
fn stray_markup(text: &str) -> Option<String> {
    ["<<", ">>", "[%", "%]", "<order>", "</order>"]
        .into_iter()
        .filter_map(|markup| text.find(markup).map(|at| (at, markup)))
        .min()
        .map(|(_, markup)| markup.to_owned())
}

#[cfg(test)]
mod tests;
