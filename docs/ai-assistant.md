# Staff guide to the AI functions

For an offline installation, leave AI disabled. Sign in with cataloguing
permission, open **Catalog → New family** and enter the description by hand.
The photo button is absent. No model, key or network connection is required
for manual entry.

## Which actions send information?

| Action | Destination and data |
| --- | --- |
| Open or reopen **Read photographs** | The current staff session on the library server. No provider call. |
| **Send for transcription** | The approved vision service receives normalized page images. |
| **Check ISBN** | Local catalog and configured bibliographic sources receive the selected ISBN. |
| Request missing values | Only with a text model. The service receives the chosen ISBN and names of missing fields. |
| Compare, choose values or prepare a preview | Local review. No automatic submission to a model. |
| Open the panel of the **AI assistant** | The current staff session on the library server. No provider call. |
| **Send** a question to the assistant | The provider receives the question, the last six turns of the conversation, what was found in the catalog and in the help and, unless the person takes it off, the open record or the name of the open screen. No patron data that Elzevir holds. |

## Ask the assistant about the catalog or about Elzevir

Whoever has the permission **Assistant** opens it with the **AI**
button of the bar, or `Alt+I`, on any screen.

1. Write what you want to know in your own words, such as "which novels can
   be lent now?", and press Enter. Shift+Enter breaks the line.
   With a record open in the catalog, its title shows above the question
   box, and you can ask "where is this book?". On any other screen its name
   shows there, and you can ask "what is this screen for?". The **×** beside
   it leaves it out of the question.
2. The answer appears as it is written. **Stop** interrupts it and keeps
   what was already written and found. A finished answer brings the records
   it names, with a link to each one, and **The search that was made**,
   with the filters used and a link that opens them in the catalog search.
   Check there when an answer looks odd: a model can misunderstand a
   question or choose the wrong words to search for.
3. Go on with "and by the same author?" or "only the ones available". The
   conversation follows you to the other screens. It ends with **New
   conversation**, when you sign out, or after 30 minutes without a
   question, and it is not saved.

Ask also how to use the system: "where do I register a holiday?", "what is
an Instance?", "do fines count on the days the library is closed?". The
assistant looks in the names of the screens, in the choices of the library,
in the terms of Elzevir and in the procedures of the local help, and links the
screen. It says so when a screen needs a permission that you do not have, and
names the permission. The value of a choice shows only to who may open the
page of the choices.

The assistant only reads the catalog and this help. It does not see patrons,
loans or holds, and it changes nothing. Do not write names or data of patrons in a
question, because everything written goes to the provider. **Local help**, in
the same panel, explains the screen without any provider, and it is what the
button opens while the assistant is off.

An update gives the permission to nobody. Whoever manages the staff accounts
gives it in **Staff profiles**.

## Whose key answers: the library's or your own

A provider charges the account of the key that is used. So Elzevir has two
kinds of key, and the panel always says above the question box which one
answers:

- **The library's.** Everyone with the permission uses it, and the use goes
  to that account. The daily limits of the AI Center hold it back.
- **Your own.** Only you use it. No other person's question goes out with
  it, and the use goes to your account.

To use one of your own, the library has to accept it (**AI Center → A key
for each person**). Then open **My AI key** (`/equipe/ia/minha-chave`), which
is under **Administration** and linked from the panel:

1. Choose the provider and paste your key. The page has a link to where each
   provider gives keys.
2. Type or choose a model and select **Save and test**. Your key answers once
   the model passes.

If your key fails or its credit ends, the assistant says so and stops there: it
never goes on with the library's key by itself. **Delete my key** erases it
from the server, and from then on the library's answers, if there is one.
Delete it on the provider's site too, to cancel it for good. Reading
photographs and cataloging suggestions use only the library's key.

Your key is in a file on the library's server and in no backup. No screen
shows it to anyone, and the AI Center shows only how many people have one. But
whoever controls that computer can reach its files, so register only a key
that you can cancel, with a spending limit set at the provider.

## Read photographs of a book

1. Choose one publication's title or cataloging-in-publication pages. Use
   one to three JPEGs in reading order. The browser makes large ones smaller
   before sending, to at most 2 MiB each and 4 MiB in all, within 3,072 pixels per
   side and four million pixels. With scripts turned off, choose images
   already within these limits.
   Crop out faces, personal notes and borrower details. Removing file
   metadata does not hide what appears on the page.
2. Check the privacy notice before sending. Compare the transcription
   with the physical copy. A valid ISBN does not prove an edition matches.
   If no ISBN or usable match is available, continue manually.
3. Where offered, compare an edition and explicitly choose the title,
   contributions and ISBNs. Correct or omit unsupported values. Check
   duplicates before deciding whether this is a distinct edition.
4. Review the final preview. **Create Work and Instance** submits the
   decision for the ordinary permission and catalog checks. Opening a
   preview never creates a record. After an interrupted confirmation,
   check the catalog before trying again.

## Enable or disable a service

Whoever has the system permission does this under **Administration**, in
**AI Center** (`/equipe/admin/ia`), with no file to edit and no restart:

1. Choose the provider and paste its access key. The page has a link to
   where the provider gives keys, and says whether the key was accepted.
   The first time it asks whose the key is. "Only mine" saves it as your own
   and leaves the library without one (see
   [whose key answers](#whose-key-answers-the-librarys-or-your-own)).
2. Choose a model for each use and select **Save and test**.
3. Mark what AI may do and save. The page then says that AI is on.

**AI use and limits** (`/equipe/admin/ia/uso`) shows who used what and sets
the daily limits, of the library and of each person. **Diagnosis**, at the
end of the page, is what to copy when asking for help.

**Turn AI off** stops it at once and keeps the choices. **Delete the key**
erases the key from the server. Keep the key out of e-mail, screenshots
and tickets: the page shows only its ending. Backups do not carry it, so
type it again after a restore on another machine.

### Through the server's file

Whoever installs the server may decide in its place, and then the page
only shows what the file says. An administrator and the host operator should
agree on the destination, retention terms, model and allowance first. Follow the
[profile example](specs/catalog/ai-provider-formats.md#offline-institution-check)
in the institution's `elzevir.toml`. Put the exact endpoint pin and key
in the service environment. Keep secrets out of the file, command line,
screenshots and tickets. Set a conservative `ai_daily_limit` before the
first TOML table. Omission leaves requests unlimited.

Run `elzevir diagnose --data-dir DIR --check-ai` in the service environment.
It checks the file default locally. A `ready` result cannot verify the
administrator's selection, provider availability, billing or credentials
at the remote service.

In **AI Center** (`/equipe/admin/ia`), choose a provisioned profile
or turn capture off. Restart the institution server, then check the active
profile on that page. A text-only profile cannot read images. After a
restore, provision the environment separately and review the profile again.
A changed or missing saved profile leaves capture off until reviewed.

## Recover without losing manual edits

- **Waiting or connection lost.** Use Back or Escape to return to the
  draft. This cannot recall a request already sent. Reopen the station
  in the same session before sending again. One validated reading can
  remain available for ten minutes. Discard it before starting another.
- **Discarding a transcription.** If you selected a value or typed a
  replacement, the station asks before discarding the reading. Cancel
  to keep reviewing. After confirmation, Escape returns to the manual
  draft and the discard continues. If the service fails while the
  comparison is open, check your edits before trying again.
- **Reading refused.** Check the printed page before entering values by
  hand. A single unsafe heading or invalid ISBN can invalidate the whole
  proposal. For example, the assistant refuses embedded controls that
  reorder letters on screen. Right-to-left writing itself is supported.
  A refused reply can still consume an authorization.
- **Busy or daily limit reached.** Wait for the other reading to finish,
  or continue manually. The administrator can check today's usage and
  unfinished requests. Limits reset at midnight in the library's time
  zone. A request that never left the server does not count. One that
  failed later does. Missing token counts mean unknown usage.
- **No access or stale review.** If the server denies a suggestion request,
  the station clears the reading and comparison, including replacement
  values. Press Escape to return to the separate manual draft. Check the
  active institution, sign in again if needed and verify cataloguing
  permission. Reopen the current review. A discarded or expired reading
  must be prepared again.
- **Button missing or service unavailable.** Check the active profile,
  the host enable flag, the vision model and the service environment.
  Review [diagnostic outcomes](specs/catalog/ai-provider-formats.md#offline-institution-check).
  Use manual entry while the service is unavailable.

## Search with staff help

Focus the staff search box and press **Alt+I**. For a filter preview,
try `by "Mira" about "Rivers" between 1980 and 2000`. Review each
condition before opening the public catalog. Its search URL can enter
browser history.

While the assistant prepares filters or looks for works, repeated
presses of Enter do not send the request again. Choose **Stop waiting**
to keep your text and search mode. You can edit the text or press
Enter to try again. Editing or switching modes also stops the wait.
The server may still finish a search it has started. Pressing Escape
closes help and discards the request.

- To [try several values](specs/catalog/guided-discovery.md#alternative-values-in-the-first-field-ia7l),
  put that field first. Try `about "Rivers" or "Lakes" by "Mira" since 2000`.
  Both subjects require Mira as a contributor and a publication year
  of 2000 or later. Name the subject field once. Check the **or** row
  before opening the catalog. Each value uses one of the eight rows.
  For more than one exact heading, try `exact subject "Rivers" or "Lakes"`.
- To [exclude a field](specs/catalog/guided-discovery.md#explicit-exclusions-ia7h),
  try `by "Andrade" except published in "Belém"`. This keeps works by
  Andrade while removing editions published in Belém. Start with a
  required field. Each `except` or `and not` applies to one later field.
  Check the exclusion in the preview before opening the catalog.
- If you are [unsure of a spelling](specs/catalog/guided-discovery.md#uncertain-spelling-ia7m),
  try `approximate title "Jardin" exact author "Vale, Ana"`. The title
  can match *Jardim de inverno*. The contributor still has to match the
  whole heading. Check **Approximate** beside the title in the preview.
  You can also ask for `approximate author "Machdo"` or
  `approximate subject "botanika"`. Words of up to three characters
  get no spelling tolerance. If a long word prevents the preview,
  use a shorter clue. Each word must fit in 39 UTF-8 bytes in this mode.
- For [a whole heading](specs/catalog/guided-discovery.md#exact-names-subjects-and-publication-values-ia7k),
  try `exact author "Vale, Ana" exact subject "History"`. This excludes
  longer entries such as “Vale, Ana Paula” and “History of Brazil”.
  Keep the words in catalog order. Check **Exact field** beside each
  requested field before opening the catalog. Use `by "Vale, Ana"` or
  `about "History"` to search for the words more broadly.
- To match a whole title, try `titled exactly "North Wind"`. For the
  beginning, use `whose title starts with "North Wind"`. For adjacent
  words anywhere in the title, use `whose title contains the phrase "North Wind"`.
  Check the [matching mode](specs/catalog/guided-discovery.md#title-matching-ia7f)
  next to Title before opening the catalog. The ordinary `titled "North Wind"`
  finds both words in any order.
- If you know the [call number](specs/catalog/guided-discovery.md#whole-item-call-numbers-ia7u),
  try `call number "004.2 M57" by "Mira"`. Enter the whole shelf mark,
  including spaces and punctuation. Check availability in the catalog.
  For a classification prefix, use the classification field below.
- To [find a classification](specs/catalog/guided-discovery.md#classification-numbers-and-prefixes-ia7t),
  try `classification "869.3"` for the whole number. Use
  `classification "869.3*" by "Mira"` to include longer numbers starting
  with the same characters. Check the star in the preview before opening
  the catalog. This searches the main classification of the Work.
- To [find a serial by ISSN](specs/catalog/guided-discovery.md#looking-up-a-supplied-issn-ia7s),
  try `issn "2434-561X" or "0378-5955" since 1990`. Check both numbers
  against the serial if the preview is refused. The public identifier
  field finds catalog records. Check subscription status separately.
- To [look up an ISBN](specs/catalog/guided-discovery.md#looking-up-a-supplied-isbn-ia7r),
  try `isbn "0-8044-2957-X" by "Mira"`. The assistant checks each
  ISBN before offering a link to the public identifier field. To search both lengths,
  type `isbn "080442957X" or "9780804429573"`. If the preview is
  refused, check both numbers against the book, including the final digit
  or X. For a misprinted number, use manual catalog search. Verify the
  edition in the results because other identifier types share this field.
- If you remember a detail of the story, try `in notes "lighthouse" by "Mira"`.
  The [Notes field](specs/catalog/guided-discovery.md#remembered-details-in-notes-ia7q)
  searches both summaries and notes. Check the field before opening the catalog.
- To [find an article or chapter](specs/catalog/guided-discovery.md#finding-parts-by-host-title-ia7j),
  try `titled "Torre" in the host "Boletim"`. Check **Title** for the
  part and **Host item** for the journal or book. If you only remember
  the journal, try `host title "Boletim"`. Check each result because
  different publications may share the same title.
- To narrow the search to an edition, try
  `published by "North Press" published in "Porto" in the series "Tides"`.
  Use `by` for a contributor and `published by` for a publisher. You can
  combine [these fields](specs/catalog/guided-discovery.md#publisher-place-and-series-ia7d)
  with title, contributor, subject and one publication period.
- To find a name among contributors and subjects, try
  `person "Vale" organization "North Institute" event "River Forum"`.
  The [person field](specs/catalog/guided-discovery.md#names-in-the-public-catalog-ia7e)
  also covers families. Use `by` to limit a name to contributors.
  Choose up to eight different fields and one publication period.
- To narrow a [publication interval](specs/catalog/guided-discovery.md#compact-publication-intervals-ia7p),
  try `about "Rivers" 1992–1997`. A hyphen works too. Both years count.
  Keep dates inside the quotes when they belong to a title.
- For [a publication decade](specs/catalog/guided-discovery.md#publication-decades-ia7o),
  try `about "Rivers" in the 1990s`. Check that the preview shows
  1990–1999. Use four digits to avoid guessing the century.
  For a single year, use `about "Rivers" in 1990`.
- To include the starting or ending year, try `about "Rivers" since 1998`
  or `by "Mira" through 2005`.
- To [exclude both endpoints](specs/catalog/guided-discovery.md#excluding-both-publication-endpoints-ia7v),
  try `by "Mira" after 1990 and before 2000`. Check that the preview
  starts at 1991 and ends at 1999. Use `between 1990 and 2000` to
  include both years.
- For a strict cutoff, try `by "Mira" before 2000`. The preview ends
  at 1999. With `after 2000`, it starts at 2001. The
  [supported wording](specs/catalog/guided-discovery.md#one-sided-publication-years-ia7c)
  includes Brazilian Portuguese.

For a half-remembered title, switch to remembered
words and try `lighthouse island`. You can also
[list the clues](specs/catalog/guided-discovery.md#lists-of-remembered-words-ia7n)
as `lighthouse, island` or `lighthouse, island, and storm`.
Every word is required. Use up to six words and remove any extra comma
if a list entry is empty. Check the supporting fields against
the linked public record. Both modes run locally.

When several works fit, [a button under a title](specs/catalog/guided-discovery.md#refining-ambiguous-remembered-words-ia7g)
can add a distinguishing word. For example, if you searched for `island`
and see *Island of Glass* and *Island of Birds*, choose **Add “Glass”**.
Review or edit the words, then press **Enter** to search again. This
starts a fresh public search, which can also find other works. At six
words, replace a clue to try a different one.

A verified result can appear without an **Add** button. The assistant
[skips titles with address or markup characters](specs/catalog/guided-discovery.md#checking-suggested-words-against-displayed-labels-ia13h)
when choosing a new word. It also avoids words in another displayed
credit. You can still open the record or type a different clue.

If [two works have the same title](specs/catalog/guided-discovery.md#distinguishing-works-with-the-same-title-ia7i),
the button can use a word from the first credited name shown beside it.
For example, for two works called *Vento de inverno*, choose **Add “Holanda”**
to add that clue. Press **Enter** to search again. The word can match
other fields too, so check the linked record before choosing a work.

- [Correct remembered words](specs/catalog/guided-discovery.md#correcting-remembered-words-ia13g)
  in the same field. For example, if you typed `wind or sea`, search
  for `wind` and `sea` separately. Entering both words together requires
  both to match. Editing clears the message. Press **Enter** to retry.
- If search is unavailable, wait
  and submit again. A temporary outage preserves your text.
- If access has expired, the next denied submission clears the dialog's
  request and links. Press **Escape**, check the active account and
  sign in again if necessary. Open help afresh and re-enter the request.
  Closing one tab does not sign out other tabs. Close help before
  leaving a shared workstation and sign out explicitly.

## Check a digital deposit with staff help

Cataloguers can open [local help](specs/interface/contextual-help.md#digital-deposit-desk-ia5c)
on the deposit screen. Press **Alt+I** in the header for publication
requirements. For a specific task, move focus to a control first.

- In **Add logical file**, check which role and access to choose.
- In an existing file card, review what happens when replacing or
  withdrawing a version.
- In **Collections**, check how to associate an existing or newly
  created collection. Association preserves file permissions.

Press **Escape** to return to the same control. Help does not inspect
the deposit or verify that it is ready to publish. It sends only the
topic with your staff credentials. The link opens the staff repository
listing in a separate tab.

## Other assistance

Local functions include [guided public discovery](specs/catalog/guided-discovery.md),
[guided circulation comparisons](specs/operations/reports.md#guided-circulation-report-ia6a),
[identifier review](specs/catalog/batch.md#verified-subset-ia9c),
[calendar-based news](specs/interface/news-and-pages.md#calendar-closure-suggestion-ia10a)
and [rule explanations](specs/circulation/rules.md#explaining-precedence-ia12a).
[Authority comparisons](specs/catalog/authority-sources.md#reviewing-a-source-page-ia11a)
use the current page from a configured source. They cannot establish
identity. These tools use their own access checks and do not require the
vision profile. None of them approves a catalog
record by itself. The assistant answers questions about the catalog and
about Elzevir and changes nothing: see its
[specification](specs/interface/assistant.md), and the
[roadmap](architecture/ai-assistant-roadmap.md) for the stages to come.
