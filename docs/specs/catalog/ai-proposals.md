# Bibliographic proposals for review

The IA1 validator accepts one UTF-8 JSON object supplied by the catalog assistant.
A proposal can fill a single gap. It must contain at least one value. Work and
Instance can each occur once. A missing property supplies no evidence.
The parser rejects null, duplicate object keys, unknown keys, positional arrays
in place of objects, trailing data and fields at the wrong entity level.

| JSON location | Accepted value | Native catalog destination after future review |
| --- | --- | --- |
| `Work.title` | One nonblank title string | Preferred Work title, corresponding to the main title of a BIBFRAME Title |
| `Work.contribution` | Ordered array of single-key objects, each mapping Person or Organization to a nonblank heading | Work contributions with the corresponding native agent kind and heading. Position preserves evidence order and implies no role, authority ID or primary entry. |
| `Instance.identifiedBy` | Ordered array of single-key Isbn objects | Instance ISBN identifiers, normalized with the domain ISBN check and deduplicated by refusing repeated canonical values |
| `Work.language` | Ordered array of three lower-case letters, such as `por` | Work languages, by their MARC code list value. See [the wider reading](#the-wider-reading-e7) |
| `Instance.editionStatement` | One string | Edition statement |
| `Instance.provisionActivity` | One object with `place`, `agent` and `date`, each optional | Place, publisher and date of publication |
| `Instance.extent` | One string | Extent |
| `Instance.seriesStatement` | One string | Series statement |

A fictional example is in the [contract test fixture](../../../crates/elzevir-ai/tests/title-page.json).
The byte limit is 16 KiB inclusive before JSON decoding. The schema has at most
four nested containers. Each array accepts up to 32 values. Titles and headings
accept up to 512 UTF-8 bytes and exclude control characters. Surrounding whitespace
in accepted text is preserved. ISBN input accepts up to 256 bytes of ASCII digits,
spaces, hyphens and X/x for the ISBN-10 check digit, as in the native
capture validator. Invalid data rejects the entire proposal.
Diagnostics identify an error category without repeating input.

Every accepted value is a proposal. A later server-side pipeline can attach evidence
to individual values from a known capture or lookup. The input cannot assign its
own provenance, create an authority, supply Item operational data or execute a catalog
command. This parser requires no institution configuration or external provider.
See the [integration plan](../../architecture/ai-assistant-roadmap.md).

## The wider reading (E7)

The first reading had the title, the contributors and the ISBNs. It now has every
property that a title page or a cataloging-in-publication page states about the
edition, so that the cataloger types less.

1. **What is read.** The edition statement, the place, publisher and date of
   publication, the extent and the series statement are transcribed as printed, each
   as one text of up to 512 bytes, under the same text checks as a title. A text
   that is not printed is left out. A blank one refuses the whole proposal.
2. **What is judged.** The language is the only value that the page does not state:
   the model judges it by the text it reads. The screen says "suggested" beside it,
   and not "photograph", in the transcription, the comparison and the preview. A code
   that is not three lower-case letters, or that repeats, refuses the whole proposal.
   The staff see the language by its name.
3. **Comparison.** Each new property is compared like the title, trimmed and with its
   spelling, and the languages as an ordered list. The edition supplies its own
   values: of the local Instance and its Work, or of the source's record by the
   ordinary mapping.
4. **Choice.** Every property still has one decision, and the request that leaves one
   out is refused. A new property that neither side has starts as "leave out", for
   there is nothing to decide. The others start open.
5. **The values that agree.** One button takes, in the choices still open, what does
   not diverge: the value of the photograph, or of the edition where only the edition
   has one. A property whose two sides differ stays open, and so does a language that
   only the model gives, for no edition confirms it. The focus goes to the first
   property still open, or to "Prepare preview" when none is left. It writes nothing:
   the preview still shows every value with its origin, and only its approval creates
   the record.
6. **Preview and approval.** The preview lists the new properties that have a value.
   Their origins go to the audit beside the first three, and their values enter the
   identity of a retry. A confirmation with none of them keeps the identity it had.
7. **Suggestions for gaps stay as they were:** only the title and the contributors,
   asked by the ISBN after the comparison with the library's sources. A suggestion
   with any other property is refused as a whole, because a model that has only an
   ISBN guesses a publisher or a date.
8. **At the boundary.** The new properties are those of the record form, and their
   MARC21 mapping is the existing one: edition `250`, publication `264`, extent `300`,
   series `490`, language `008` and `041`.

Out: approval without review, classification, dimensions and illustrations, and a
reading that creates a record with no edition to compare with.

## Subjects from a photograph (E7)

A table of contents or a back cover says what a book is about. A screen of the record
reads their photographs and offers the subjects that the library already has. It serves
a record of any age, so it stays apart from the station, which only creates records.

1. **Screen.** `GET /equipe/acervo/instancia/{id}/assuntos-por-foto`, reached from the
   card of the edition in the catalog. It takes the **cataloging** permission and exists
   only while the photograph function is on. It shows the title, the subjects that the
   Work has, and a form for one to three JPEG photographs, within the limits of the
   station (2 MiB each, 4 MiB in all), to which the browser brings larger ones
   ("Photographs from a phone"). It works without JavaScript.
2. **What is asked of the model.** Up to eight headings, the most important first, in the
   interface language, as a list of subjects writes them, judged only by what the
   photographs show. The reply is `{"Work": {"subject": ["…"]}}`. Any other property, a
   ninth heading, a blank text or a text outside the checks of a title refuses the whole
   reply. Repeats are read once, case and accents ignored. The request has the page
   images and nothing else: no title, no record number, no list of subjects.
3. **Matching.** Elzevir, and not the model, looks each heading up among the library's
   subjects, by the start of each word, case and accents ignored, with variant forms.
   When nothing is found, a heading with a subdivision ("Brazil -- History") is looked up
   again by what comes before it. Up to five subjects of each heading are shown, the one
   with the same name first. A subject shown once is not repeated.
4. **What the person sees.** Under each heading suggested by the model, the library's
   subjects with what they name, their thesaurus and how many works have them, each with
   its own box. No box comes marked: the model never chooses. One that the Work already
   has is said so, with no box.
5. **A heading with no match is text to check, never a link.** It is listed apart, with
   the search of the authorities by its words. Nothing on this screen creates a subject.
6. **Adding.** One button adds the subjects marked, as linked headings at the end of the
   Work's list, by the ordinary command of cataloging, with the version read at that
   moment. The answer says how many went in, that every edition of the Work shows them,
   and offers the undo of any other edit. A subject that the Work got meanwhile is not
   repeated, and one that left the library refuses the whole request.
7. **Limits and audit.** A reading counts in the daily limits of the institution and of
   the operator, and leaves the same two lines in the audit, with the operation
   `subjects` and the number and size of the photographs. The headings are never stored
   or logged. The completion of such a reading cannot confirm a capture.
8. **Refusals.** No photograph, a file that is not JPEG, too many or too large ones, a
   reading in progress, the daily limit, a provider that does not answer and a reading
   with no subject are each said on the same screen, with what to do next. The server
   reads the rest of a refused form, up to 64 MiB and for 30 seconds, and throws it away:
   a browser that is still sending when the connection closes shows an error of its own
   in the place of the refusal.
   When the provider refused the key, has no credit left, or could not be reached, this
   screen and the capture station say which of them it was. Any other failure of the
   provider keeps the general text.

Out: creating subjects, choosing by the model, classification numbers, and names of
persons as contributors.

## Photographs from a phone (E9)

A phone takes photographs of twelve million pixels or more, and the reader refuses an
image above four million. Without help, the most ordinary photograph would be refused,
and the person would have to know how to make an image smaller.

1. The station and the screen of subjects make a photograph smaller in the browser,
   after the person presses the button that sends it, when it has more than 3,072 pixels
   on a side, more than four million in all, or more bytes than its share of the request:
   2 MiB, or less when three go together (4 MiB divided by them).
2. The smaller image keeps the proportions, is drawn the way up that the camera recorded,
   and is a new JPEG, at the quality 85, 70 or 50, the first that fits. It has none of
   the original's metadata, so the place where it was taken does not even reach the
   library's server.
3. A photograph already within the limits goes as it is.
4. What the browser cannot open goes as it is too, and the server refuses it as before.
   More than three photographs are refused without opening any. The limits of the server
   do not change, and it trusts nothing that the browser did.
5. Leaving the station while the photographs are prepared sends nothing.
6. Both screens say that large photographs are made smaller. With scripts turned off, the
   screen of subjects states the limits instead.

## Safe review text and diagnostics (IA13c)

Both photographic readings and gap suggestions must pass the same
validator after JSON decoding. Refuse line and paragraph separators
(U+2028–2029), explicit directional embeddings, overrides and their
terminator (U+202A–202E) and directional isolates (U+2066–2069).
These controls can change the apparent order or layout of evidence.
A field made solely of whitespace and any combination of soft hyphens,
Arabic letter marks, zero-width spaces, join controls, direction marks,
word joiners or byte order marks also fails the nonblank check.

Reject the whole proposal with the existing content-free error. Never
strip characters from an accepted value. Ordinary right-to-left text,
joined letters, combining marks and punctuation remain valid. Review any
refusal manually against the source. This check cannot establish the
meaning or truth of a transcription.

Formatting an AI proposal or its individual contribution for debugging
must not reveal a title, heading or ISBN. The typed accessors and native
conversion still carry the original evidence for authorized review.
Refusals after a completed exchange retain the reported usage.

## Reading catalog photographs (IA3a)

The server-side caller supplies an authorized institution vision client and
one batch of JPEGs for the same publication. A single exchange asks for
bibliographic values visible on its title page or cataloging-in-publication
page, in their original language and order. Application-owned instructions
and a fixed output budget (2,048 tokens) apply to the whole batch. Text
printed on a page is untrusted evidence. The model cannot specify a tool,
a source label, a catalog identity or a follow-up action.

A complete, validated reply yields a photographic transcription proposal for
review. A valid document with no supported values (for example `{}`) means
the model reported no legible bibliographic evidence. A malformed reply,
including one invalid ISBN among valid values, rejects the entire reading.
An incomplete exchange or provider refusal remains an exchange error.
Keep any usage reported with a completed reply, even if validation rejects it.
The caller receives no raw response. Attribution is to the batch as a whole:
a particular page and the correctness of a transcription still require review.

## Comparing a selected ISBN (IA3b)

For a staff-authorized capture, choose one ISBN read from the publication.
Revalidate it before any I/O. Multiple printed ISBNs can refer to different
editions. Looking up one never starts another lookup. Read the institution's
ISBN match keys first. Return up to 20 local Instance IDs and their titles
in ID order, with an explicit indication if more exist. A storage failure
stops the lookup. A hit is a candidate for review, including when only one
Instance currently has the ISBN.

Use the existing draft source port to request the first page of the canonical
ISBN alone. An institution with no enabled sources can still see local hits.
Keep each configured source's name, totals, skipped records and outcome,
including timeout or refusal. Compare each summary's recorded ISBNs with the
selected ISBN after validation and ISBN-10 normalization. Show exact matches,
other valid ISBNs, and unverifiable results separately; retain the title,
author, edition and raw identifiers for side-by-side review. A result may
contain additional ISBNs alongside an exact match. Nothing from the catalog,
the photographs or another source accompanies the outbound ISBN. The result
has no authority to link editions, fill a field or approve a write.

## Field comparison after selecting an edition (IA3c)

The authorized caller selects one local Instance or one result from a named
source in the same transient ISBN lookup. The validated photographic reading
must include the selected ISBN. Re-read a local Instance and check that it
still bears that ISBN. For an external result use its native description from
the lookup, including the Work title and the full sequence of agent kinds and
headings. The summary's Instance title and primary author alone cannot supply
these fields. An absent selection, a stale match or an unmappable source
produces no comparison.

Keep the three photographic fields beside the edition values. Identify the
edition by local Instance and revision, or by configured origin and position
in the returned page. Compare nonblank titles and ordered typed headings
after trimming surrounding whitespace, preserving spelling, accents, case
and punctuation. Compare ISBNs as sets of validated ISBN-13 keys, retaining
the supplied values in display order. A malformed identifier needs review.
Each property can agree, differ, have evidence on one side only, or lack
evidence on both sides. Only absence on both sides is a gap. Disagreements
remain visible to the cataloger. Comparison is deterministic and read-only.

## Optional suggestions for gaps (IA3d)

After an authorized operator requests assistance, the reviewed edition and
photographic fields determine the allowed properties. Only a Work title or
ordered Work contributions absent on both sides can be suggested. A conflict
and one-sided evidence both stay with the cataloger. An ISBN is required for
the comparison and can never be suggested.

The text model receives only the canonical selected ISBN shared by both
descriptions and the allowed property names. The provider receives no photos,
headings, local IDs or source diagnostics. With no eligible request the
exchange returns locally. With a request it uses one bounded text exchange,
up to 1,024 output tokens. The provider may abstain with an empty object.
Treat its answer as an unverified suggestion. Retain usage for completed
replies, including rejected ones. Validate the entire native proposal and
reject all its values if any falls outside the requested properties. Missing
or empty arrays supply no values. No suggestion changes either evidence
source or creates a catalog command.

## Native capture approval (IA4 contract for review)

The first write supported by native capture will be the creation of a Work
and its first Instance. Selecting a local match offers a link to the existing
catalog editor. Updating that record or attaching another Instance uses its
ordinary workflow and permissions.

**Review.** The application keeps a bounded, expiring review on the server,
bound to institution, operator and staff session. It contains the IA3
comparison, the ISBN match snapshot and any validated gap reply. Discarding
or expiring it has no catalog effect. The browser receives an opaque review
key, revision and display values. No provider call occurs during approval.

**Selection.** For each of Work title, ordered Work contributions and
Instance ISBNs, staff explicitly keep photographic evidence, keep the
selected edition's evidence, accept an available gap suggestion, enter a
replacement, or omit the field. Require a decision even on disagreement.
A list decision covers the whole displayed sequence. Preserve order and
agent kind. Treat a manually edited sequence as operator supplied.
Resolve evidence choices from the server snapshot. Reject duplicate or
unknown field decisions and choices for missing evidence. Run the normal
catalog validators, including the required Work title. If an operator
changes the ISBNs, repeat matching for the final identifiers and show the
result before confirmation.

**Confirmation.** Show the final values and the origin of each choice.
Scope every access to the operator and institution and apply the ordinary
staff write authorization and request-forgery checks at submission. Reject
expired or superseded reviews. Recheck local matches for the final ISBNs
inside the writer's transaction. A new match or changed reviewed revision
requires fresh review. A match list truncated by the lookup cannot be used
to confirm creation. For a known match, require an explicit decision to
create a distinct edition after inspecting it. ISBN alone never selects an
update target.

**Commit and retry.** Bind a server-issued confirmation ID to the reviewed
revision, actor, institution and final choices. In one writer transaction
apply the validated family creation, record the approved origins and actor,
enqueue the ordinary catalog effects and store the confirmation outcome.
An authorized identical retry returns the created IDs even after a lost
response. Reuse with different choices fails. Check the stored outcome
before checking for a new duplicate caused by the original commit.
Concurrent submissions of the same confirmation can create one family.
After the review expires, an unknown confirmation cannot start a write.

**Compatibility and ownership.** The current staff create handler calls
`creating::new_record`, optionally restores the MARC source via
`drafts::approved`, and dispatches `Edit::NewRecord`. IA4 should reuse the
native change validators and writer creation logic. Introduce the review
decision in the application first, then separately implement atomic
confirmation in the store. The existing create call alone cannot establish
retry identity or persist field-level approval evidence. Keep the manual
draft key, source paging and original MARC path intact. For native capture,
attribute selected values to the photograph, configured edition, model
suggestion or operator as applicable. Keep raw photos, prompts and provider
payloads out of the confirmation receipt and audit. Selecting a value from
an external edition does not make its MARC record the original of the new
composite description.

| Acceptance case for the implementation | Observable result |
| --- | --- |
| Conflict, omitted value, manually reordered contributors | Only reviewed values appear in the final preview, with the correct origins. |
| Revoked permission, another session, stale revision or forged evidence choice | Submission fails before any catalog write. |
| A competing creation adds a matching ISBN after preview | Writer requests fresh review. No second family is created by that submission. |
| Double click, lost response, or retry with changed decisions | One creation and one set of effects. An identical authorized retry returns the receipt. A changed request conflicts. |
| Failure before commit, cancellation or expiry | No family, approval receipt or catalog effects survive. |
| Manual MARC approval with the assistant disabled | The ordinary create path still retains the original source bytes. |

### Application preview

`CaptureReview::select_fields` resolves one typed decision per property from
the reviewed evidence and the validated gap reply retained by its caller.
It returns the values normalized by `creating::new_record` with a separate
origin for each selected property. An edited contributor list has one
operator origin and retains its order and agent kinds. The preview infers
neither relator codes nor a primary entry. Use omission to discard a list;
empty replacements and blank list entries require correction. A missing
Work title and an invalid ISBN produce ordinary catalog validation errors.
The writer must still review matches for the final ISBNs and enforce the
confirmation contract before any preview becomes a catalog record.

### Reviewing matches for the final identifiers

After field selection, collect the preview's ISBNs, normalize ISBN-10 and
ISBN-13 equivalents and keep each key once. The local read compares all
keys in one SQLite snapshot. Show a matching Instance once, in ID order,
even when several keys match. Retain its title, Instance ID and revision,
and parent Work ID and revision. Retain the searched keys even for an empty
result. Changing a key with no matches can still change the decision under
review. Apply the existing 20-candidate limit across the entire result.

Use the same observation when checking the writer's transaction. Two
observations agree only if both are complete and their keys and candidates
agree. Equality permits the next confirmation check. A known match still
requires the operator's explicit distinct-edition decision.

### Transactional confirmation

The institution writer accepts a server-prepared capture command with a
16-byte confirmation ID, institution binding, session-bound review ID,
review revision, operator and expiration. The staff integration must
authenticate the session, issue unpredictable IDs, check the current review
revision and authorize submission before dispatch. The internal command is
excluded from generic serialized command input.

Inside the savepoint, check the live staff account and cataloguing grant.
An existing receipt returns its Work and Instance IDs for the same approved
decision. A conflicting fingerprint refuses the request. On a first write,
check expiry, the reviewed local edition and Work revisions, and the final
ISBN matches. Use the ordinary catalog insertion, audit entity links and
reindex effect. Store the field origins in the command audit and commit the
receipt in that same savepoint. A failed receipt insert rolls back the
catalog creation. An authorized replay discards its redundant audit entry.

### Session-bound approval

The staff session holds one immutable prepared command for native capture.
A new review starts at revision one with a random 128-bit review ID. An edit
names the previous ID and revision and issues a new confirmation ID. All
revisions share the original ten-minute deadline. Idle session expiry,
logout and loss of the cataloguing grant invalidate access. Each operation
checks both staff permissions and the session's anti-forgery token.

Preparation runs outside the session lock. Before installing the result,
check the session and revision again, including whether a grant was revoked
and restored during preparation. Render the catalog values, origins and
ISBN matches from that installed revision. Approval freezes it under the
same lock and returns the exact command to dispatch. A concurrent edit
must win before the freeze or request fresh review. Retrying the approval
returns the same command until expiry. Discard applies before dispatch.
After a definitive writer result the server may release the frozen command;
an ambiguous result keeps it available for retry. Login sessions and
uncommitted previews are transient across a server restart.

### Staff revision page

A configured capture producer hands the trusted selection to
`AppState::prepare_capture_page` using the staff request cookie and anti-forgery
token. It receives the review URL after the session installs the exact revision.
A GET on that URL shows the normalized Work title, typed and ordered contributions,
ISBNs, origins and matching editions. The page and its actions use private,
non-cacheable responses. The browser submits the revision URL and token.
With local matches the operator must also tick the distinct-edition decision.

Approval and discard are POST actions. A successful approval redirects to the
created family. The committed command remains replayable if that response is
lost, until another review replaces it or it expires. A 503 preserves the frozen
command and renders a retry form. A definitive writer conflict closes the
revision and asks for a fresh preview. Discard before dispatch returns to the
catalog without calling the writer. These routes are enabled by installing
the institution's capture writer on the web state.

Inside the authorized preparation callback, the producer calls
`CaptureReview::match_selection` to resolve the operator's field choices and
query the institution catalog once using the normalized final ISBNs.
A replacement or omission therefore changes the lookup keys. A catalog read
failure leaves the previous revision available and reports temporary
unavailability. Incomplete results cannot become a confirmation. The producer
can inspect the returned matches and bind the decision to that same observation
with `MatchedSelection::confirm`. The writer rechecks it at commit.

### Selecting an ISBN from photographic evidence

After authorization, the capture producer resolves the operator's zero-based
choice against the ISBN list in the server-held transcription. Preserve the
printed order. An empty list, an absent position, or an invalid ISBN at that
position stops the operation before either read port is called. Search once
for the canonical selected key. Keep the transcription together with the
result page so selecting a local or external edition compares it with the
same photographic evidence. A browser action must identify the current staff
review as well as the position when the intake screen is connected.

### Staff transcription lifetime

A staff session holds one validated transcription for ten minutes, bound to
the institution and a random reading ID. Keep only the native fields. Require
both staff grants and the anti-forgery token before starting the asynchronous
reading and again before accepting its result. A new reading requires explicit
discard of the old one. Revoke access on logout, permission loss or expiry.

The server checks the reading ID and institution before resolving an ISBN
position and after the lookup. Neither the provider nor the lookup holds the
session lock. A late completion cannot undo a discard, a newer reading, a
permission change or installation of the final review. A failed lookup leaves
the transcription available within its original lifetime.

### Staff photographic intake

When the institution enables a vision reader, the new family block offers
a photo station independently of configured draft sources. The operator
selects one to three JPEGs of the same publication and explicitly sends
them for transcription. Display the external processing notice before
submission. Back and Escape restore the existing form with its edits.

The staff browser posts multipart fields named `photo` in order to
`/equipe/acervo/captura/fotos` with the catalog CSRF header. Authorize
before consuming the upload. Limit the request to 4 MiB plus 64 KiB of
framing, the images to 4 MiB combined and 2 MiB each, and the upload to
30 seconds. Admit one upload and reading per institution at a time.
Reject other parts and check JPEG signatures. Full decoding, orientation,
metadata removal and provider budgets belong to the vision adapter.

Return only the validated transcription and its opaque reading ID. The
station resumes the same staff session's pending reading on reopening.
Discard requires the matching ID, session and CSRF header. Keep responses
private and uncached. A failed upload, unreadable page or provider outage
leaves the catalog unchanged. Never retry a provider call automatically.

### Keyboard recovery and isolation (IA13a)

While a photo request disables its initiating control, keep keyboard
focus on Back. Escape must still restore the edited manual form. Leaving
the station does not undo an authorization or cancel a remote charge.
A late reply must not reopen the station or take focus from the editor.
Reopening consults the current session. An outage must leave a usable
file chooser and require a fresh explicit submission.

Two running institutions may use the same profile and staff login names.
Neither a session cookie nor its CSRF token can cross the institution
boundary. An authorization on one must not affect the other's audit or
daily allowance. Verify with synthetic evidence only.

### Discarding a reviewed transcription (IA13e)

Before sending a discard, use the comparison's existing confirmation if
a property has a selection or a retained replacement contains text, even
when its selector has returned to the empty option. Cancel sends nothing
and keeps the comparison intact. An untouched reading needs no prompt.

After confirmation, prevent editing and repeated submission until the
server responds. Keep focus on Back. Escape may return directly to the
manual draft without a second prompt. A late response must leave the
editor alone. On a temporary failure in the open station, restore the
choices for review and explicit retry. Successful discard or loss of
access clears the reading. The manual family draft is independent.

### Staff ISBN check

When a photo reader has the institution's catalog port, offer one explicit
action per printed ISBN. A POST to
`/equipe/acervo/captura/fotos/{id}/isbn/{position}` supplies only the
reading ID and zero-based position with the catalog CSRF header. Use the
existing session lookup and the institution's draft sources. Hold the
photo slot through blocking I/O, including when the browser disconnects.
A busy station returns 429. An absent catalog port returns 404.

Display the canonical query, local candidates and each source's first page
as described in [IA3b](#comparing-a-selected-isbn-ia3b). Keep source
diagnostics private. A failed local read permits a manual retry. Release
results when leaving the station. The reading keeps its original deadline.
Checking an ISBN never selects an edition or changes the catalog.

### Staff edition comparison

Each successful ISBN check replaces the reading's previous candidate page.
Issue a fresh random 128-bit page ID even for the same ISBN. The page stays
in the same staff session under the original ten-minute deadline. Budget
1 MiB per page for candidate text and entries, including the mapped source
fields. An oversized page returns 503 without replacing the last page. Discard,
expiry, loss of access and preparing a final preview invalidate it. Leaving
the panel clears the browser's results. Reopening resumes the transcription.

POST to `/equipe/acervo/captura/fotos/{page}/comparar` with the catalog CSRF
header and one JSON selection of at most 256 bytes. A local choice names
`kind: "local"` and a zero-based `position`. An external choice uses
`kind: "source"`, the configured `source` index and the record `position`.
Resolve both against the exact page. Check access and page ownership before
and after comparison. Use the [application comparison](#field-comparison-after-selecting-an-edition-ia3c)
to reread a local Instance or compare the original mapped source fields
without repeating a remote query.

Return 409 for a stale page, 422 for an unavailable edition and 503 on
catalog failure. Allow a fresh check without another photo upload. Show
the selected edition's origin and each side's ordered values, including
the agent kind. Never choose field values, call the model or write a record.

### Staff field choices and preview

When the institution supplies the capture catalog, final match reader and
writer together, the comparison returns a random ID for the exact evidence
displayed. Keep only the latest comparison in the staff reading, under its
existing deadline. A new comparison or ISBN page invalidates previous
choices. Read-only configurations keep their comparison without controls.

POST up to 16 KiB of JSON to `/equipe/acervo/captura/fotos/{comparison}/previa`
with the catalog CSRF header. A `choose` object requires exactly one choice
for each of `title`, `contributions` and `isbns`. Accept `photograph`, `edition`,
`omit` or a typed `replace` value. Use native agent kinds and ordered lists.
The application validates the selection and matches the final ISBNs once.
Never accept an origin, version, approval ticket or match list from the browser.

With local matches, return the complete list and a random decision ID.
Hold the typed choices and snapshot together. To proceed as a distinct
edition, submit only `distinct` with that ID. A new selection invalidates
the previous decision. Never prepare from an incomplete result. Invalid
choices return 422, stale evidence 409 and temporary read failures 503.

Successful preparation replaces the reading with the existing session
revision. Return its private URL, also available by reopening the station
after a lost response. Only the separate approval page can dispatch the
command. Neither matching nor preparation contacts the model or draft sources.

### Staff requests for missing values

With a separately configured text reader and a reviewable edition, offer
one explicit request when the [gap rule](#optional-suggestions-for-gaps-ia3d)
finds a missing Work title or missing contributions. Show which ISBN would
be shared. Comparing, editing and preparing a preview never ask for suggestions.

POST an empty body to `/equipe/acervo/captura/fotos/{comparison}/sugerir`
with the catalog CSRF header. Resolve the exact comparison in the operator's
session. Pass the actor to the server adapter for authorization and accounting.
The only bibliographic input is the typed gap request. Reserve the station
slot and consume this comparison's opportunity before awaiting the reader
outside the session lock. A disconnected client cannot cause an automatic
retry. Recheck access, institution, comparison and expiry after the exchange.

Return 404 when disabled, 429 for a busy station, 409 for stale or already
used comparisons, 422 for a comparison without gaps and 503 for an unusable
exchange. A successful abstention carries no values. Keep validated values
only with the comparison. Reject a reply containing an ISBN or a property
outside the request as a whole. Allow the choice `suggestion` only for a
returned property. Resolve it on the server through both paths to preview,
including the distinct-edition decision. A request invalidates a pending
duplicate decision.

Keep the operator's choices on a busy station, an unavailable provider or
a consumed suggestion opportunity (409). Preview still validates the
comparison. On 401 or 403 for the current request, remove the reading,
candidates, comparison and field choices from the page, announce the stale
review and focus Back. A reply to an abandoned comparison must never
clear its successor. Escape returns to the separate manual family draft.

### Approved fields and provider usage

The assisted approval path receives server-held proposals from the
[institution audit](ai-provider-formats.md#institution-audit-of-catalog-assistance).
Keep each validated proposal with its committed completion sequence, staff
ID and institution in memory. Accept no sequence from a browser. During
approval, check the ticket against the proposal owner and scope, compare
the photographic evidence with the review and resolve the operator's
choices against the retained suggestion. Use the reviewed match snapshot
and the usual distinct-edition decision.

Keep the existing per-property origins. Only when a selected value came
from assistance, add an `assistance` object to the writer's confirmation
audit. Its keys match the selected origin labels `Photograph` and
`Suggestion`. Each value is the corresponding `catalog.capture_finished`
sequence. For example, a title from a photo and an operator-entered list
of contributors link only to the photo. A value taken from an edition,
omitted or replaced by hand never acquires a provider link, even when its
text equals the proposal. The staff preview receives no audit sequences.

Include the selected links in the retry identity. Preserve the original
identity and audit shape for confirmations without links. Before creating
a family, the writer must find each proposed result and its matching
authorization for this actor and operation in the institution database.
A failure rolls back the entire confirmation. Identical authorized retries
still return the original family. Neither raw evidence nor a new copy of
selected values belongs in the audit. This step covers the application
and writer boundary. Passing the retained proposals through staff sessions
and turning on the provider remain separate integrations.

### Session ownership of audited capture

The optional audited station accepts committed photographic proposals and,
when configured, committed gap suggestions. Check the proposal's actor and
institution before displaying or retaining its fields. A mismatched response
fails with 503 and releases no evidence. Existing plain capture adapters
continue to work. Never combine an audited reply with an unaudited source
of provider suggestions or silently fall back to an unaudited approval.

The live staff session holds the photo with its reading and a suggestion
only with its exact comparison. A new comparison drops the old suggestion.
An abstention contributes no fields. Discard, expiry, revocation and stale
responses follow the same rules as ordinary photographic capture. Use
the retained evidence for a direct preview and for the explicit decision
to create a distinct edition. Take the original match snapshot through
approval without a second lookup. Only approval dispatches the command.
A retry after an uncertain write retains the same links and fingerprint.

Keep the existing HTTP requests, responses and review page. Never accept
audit identifiers from the operator or disclose them to the browser.
Provider activation in the server remains a separate integration.
