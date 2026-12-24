# Notices in the patron's language (v0)

> Status: v0, evolution roadmap item `W4-10`, part 4 ([language of each visitor](../opac/language.md)). Based on: [notices](notices.md), [message preferences](message-preferences.md), and Koha's `TranslateNotices`, `borrowers.lang` and `letter.lang`.

A patron may get the library's messages in another language than the library's own, among those the OPAC offers.

## 1. Behavior

1. **The patron's choice.** While the OPAC offers more than one language ([language](../opac/language.md), item 1), the message preferences show "Language of the library's messages": on the patron's edit form, for the staff with the patrons permission, and on the patron's own account. It offers the languages of the OPAC, the library's first. Choosing the library's stores no choice, so the patron follows the library if its language changes. `patrons.set_notice_language` writes it (Koha: `borrowers.lang`), and it shows in the patron's History. A patron who chooses nothing goes on getting the library's language: **nothing changes until somebody chooses.**
2. **Where it counts.** Every notice that goes to a patron: by e-mail, to the phone and on paper, those already waiting included, since the text is written on delivery ([notices](notices.md), item 20). While the OPAC stops offering the language, the patron gets the library's, and theirs again if it comes back. What goes to a branch (a hold placed, a note about a loan, the day's notices on paper) or to a vendor (claims and orders) is always in the library's language. The hidden copy for the library ([notices](notices.md), item 18d) is the message the patron got. The mail that goes at once, for a password forgotten or a registration to confirm, is in the language of the page that asked for it ([language](../opac/language.md), item 2).
3. **Which text goes out.** In this order: the library's text in the patron's language; the text the library wrote in its own, whole and with its dates in its own form, because it may say what the built-in one does not (an address, a rule, the hours); the built-in text in the patron's language. The short text for the phone follows the same order on its own.
4. **Dates and names of things.** The lines of the Items, the dates, the amounts and the reasons are in the language of the text that goes out. Titles, the branch's name and what somebody typed stay as they are. On the page of printed notices, a notice in another language is marked with it, for a screen reader.
5. **The library's texts in each language.** On the "Notices" screen, "Language of the texts" leads to the texts of each language the OPAC offers (`?idioma=`), with the same placeholders, limits, refusals and preview ([notices](notices.md), items 34 to 37 and 51 to 55); the fictional reader's data comes in that language and what the screen says about it, in the staff's. Each text says where it comes from: the library's in this language, its text in its own language, or the built-in one. Saving the text as offered, or "Remove this text", stores none. Notices that never go to a patron do not show there. `circ.set_notice_text` and `circ.set_short_notice_text` carry the language, and none for the library's.
6. **Stored.** `patrons.notice_language`, a tag, erased when the patron is anonymized and part of the patron's data export; `notice_text_translations` and `notice_short_text_translations`, one row for each notice and language.
7. **A notice that waits for the library's text.** The notice of a cancelled hold goes out only while the library has a text for it in its own language ([notices](notices.md), item 35). A text in another language does not turn it on.

## 2. Edge cases

- A patron with a language that is not offered: the form shows the library's as theirs, and saving it stores no choice.
- A form that names a language the OPAC does not offer, and a text in another language for a notice that goes to no patron: 400, nothing written.
- Two patrons with different languages in the same run: each gets theirs.
- The library removes its own text while the one in another language stays: that one goes on going out to whoever reads it.
- The notice of an enrolment, of a payment or of a hold placed: like the others, by items 2 and 3.

## 3. Origin in Koha

- `borrowers.lang` (`default` for none), on `members/memberentry.pl` and `opac/opac-messaging.pl`, both only with `TranslateNotices`.
- `C4::Letters::getletter` and `GetPreparedLetter`: the letter of the patron's language, else the one of language `default`.
- `tools/letter.pl`: a tab for each language with `TranslateNotices`.

### Intentional differences

- Koha has a preference, `TranslateNotices`, that turns the whole thing on. Here the languages of the OPAC do: offering one keeps everything as it was, and offering two changes nothing for a patron who chooses nothing. The switch reads the preference to decide whether the patrons' languages come ([language](../opac/language.md), part 5).
- Koha without a letter in the patron's language sends the `default` one, always. Elzevir does the same with a text the library wrote; when the library wrote none, its built-in text exists in each language and goes out in the patron's.
- Koha lets a patron ask for any language installed in the staff interface or the OPAC. Here it is one the OPAC offers, so the library decides in one place.

## 4. Out of scope

- The form of dates, times and amounts chosen by the library ([language](../opac/language.md), the next slice).
- The answers of the Telegram bot, which writes to a chat before it knows whose it is: they stay in the library's language.
- A language chosen on the self-registration form: the patron chooses it on the account afterwards.
