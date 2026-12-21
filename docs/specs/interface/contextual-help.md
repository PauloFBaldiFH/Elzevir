# Staff contextual help

The staff bar opens a local procedure for the current task on click or
Alt+I. Opening help never sends an image, a field value, a search term,
a record identifier, error text or a page URL. It makes no model call and
runs no action. This is an Elzevir interface feature outside Koha parity.

## Documented topics

The English and Brazilian Portuguese Fluent messages summarize these rules.
Keep both packs and these references together when the procedures change.

| Topic | Context and source | Additional permission | Operator link |
| --- | --- | --- | --- |
| search | Staff home, catalog or focused bar search. [Advanced search](../catalog/advanced-search.md) | None | Advanced search |
| advanced | Open advanced panel. [Rows and filters](../catalog/advanced-search.md) | None | Advanced search |
| photos | Open photo station. [Staff activation](../catalog/ai-provider-formats.md#staff-activation) | Cataloguing and active station | Catalog |
| daily | Station reports HTTP 429 with the daily limit header. [Authorization limit](../catalog/ai-provider-formats.md#daily-review-and-authorization-limit) | Same as photos | Catalog |
| settings | [Capture profiles](../catalog/ai-provider-formats.md#staff-administration-of-capture-profiles) | Administration and installed settings | AI settings |
| report-request | [Describe a circulation report](../operations/reports.md#guided-circulation-report-ia6a), including a refused request | Studio, circulation and branch assignment | Edit circulation by branch |
| report-editor | [Editable circulation comparison](../operations/reports.md#editable-circulation-comparison), guided or manual | Same as report-request | Describe a circulation report |
| report-preview | [Explaining displayed counts](../operations/reports.md#reading-a-circulation-preview-ia6b) | Same as report-request | Describe a circulation report |
| deposit | [Starting and publishing a deposit](../repository/deposit.md#staff) | Cataloguing and enabled staff repository desk | Repository listing |
| deposit-file | [File role and access](../repository/deposit.md#staff) | Same as deposit | Repository listing |
| deposit-version | [Uploading and withdrawing versions](../repository/deposit.md#staff-operations-stage-4c) | Same as deposit | Repository listing |
| deposit-collection | [Associating a collection](../repository/deposit.md#staff) | Same as deposit | Repository listing |
| other | No documented procedure yet | None | Staff home |

A focused block takes priority over the screen. A daily refusal takes
priority over general photo instructions. A busy response is different.
Show the localized procedure as text. Open the fixed internal link only on
request, in a separate tab to preserve edits. Escape or Close restores focus.
Discard pending replies when closing or navigating. Avoid stacking dialogs.

## Read boundary

GET `/equipe/ia/ajuda/{topic}` accepts a closed topic from the table.
Require the staff cookie (401) and matching bar token in
`x-elzevir-csrf` (403), including on a tab left open across a login change.
Recheck the active account, identity, staff access and topic grant against
both the session and the live directory. Deny lost rights (403), unknown
or unavailable topics (404) and directory failures (503). Never echo input,
cache the response or reuse earlier guidance after a failed request.

## Digital deposit desk (IA5c)

Re-evaluate the current main element and keyboard focus on each invocation.
On the start screen or in the deposit header, explain how to prepare a
draft, check public visibility and publish. Alt+I inside the new file
card explains the role and access choices. Inside an existing file card,
explain version replacement and the consequences of withdrawal. In the
collections card, explain how association affects discovery and access.
The focused staff search keeps its own procedure.

Check cataloguing permission in both the session and the active account.
An authorized request without a staff desk gets 404. Only offer the fixed
staff link `/equipe/repositorio`, which rechecks access and redirects to
the repository listing. Never construct a deposit or download link.
Send only the topic, session cookie and bar token. Do not inspect the
record title, current state, file input or form values. No operation runs
on opening or dismissing help. Keep pending edits and restore focus.

## Circulation Studio (IA5b)

Choose the topic from the current main element each time help opens.
The request form takes the request topic even after a refusal. In the
version 101 editor, use the preview procedure if the explanation exists
unless focus is inside the editor controls. The focused staff search still
takes priority. Other report sources keep their original fallback.

- The request procedure gives a supported example with a relative period
  and one condition. Offer manual editing in a new tab for other requests.
- The editor procedure distinguishes saved columns and predicates from
  runtime dates and the integer parameter. The user explicitly runs a preview.
- Explain the scope of displayed subtotals, truncation and empty results.
  Help describes how to check the last preview, without reading its contents.

Recheck the same active identity, grants and current nonempty branch scope
as the guided form. No export or SQL permission is required. Loss of the
last assignment denies help (403). No report service means 404. Errors
checking assignments return 503. Recheck the session after the lookup.
Never include an expression, request, date, branch, result, URL or error
message from the page in the request. Links use fixed destinations that
authorize the operator again. Never submit a report when opening help.

## Session changes in an open dialog (IA13b)

The operator may sign out in a second tab while a search procedure is
open. A 401 or 403 on the current guided submission ends that procedure.
Remove the procedure text, its destination and the entire guided form,
including any preview and the typed request. Show the localized access
failure in the dialog's status region and focus Close. Escape returns to
the opener. Preserve the underlying page and any edits outside help.
Never retry automatically. A new opening requests fresh authorization.

Closing help, leaving the page or navigating in place clears the text,
destination and form and cancels pending work. A late reply cannot
change a new dialog. Only accept root-relative staff destinations under
`/equipe` for procedures. A malformed link makes guidance unavailable.

## Waiting for a guided search (IA13f)

For search and advanced help only, include localized `waiting` messages
in the authorized procedure reply. Announce whether the operator is
preparing filters or finding possible works. Leave the request and mode
editable. While the request is pending, mark the submit button busy,
disable it and ignore additional submissions, including repeated Enter.
Offer a separate **Stop waiting** button reachable from the keyboard.

Stopping aborts the browser request and clears its results, returns
focus to the text, and announces that the operator can edit or retry.
Keep the mode, text, help procedure and underlying page. No automatic
retry. This does not guarantee that a server search already in progress
will stop. A new submission uses the ordinary authorization checks.

Only the current request may finish the busy state or update the
dialog. Edits and mode changes cancel pending work and clear the status.
Closing or navigating discards the request. Delayed replies cannot
replace a newer result, end a newer wait or affect a reopened dialog.
A current denial still follows the session change rules above.

## Catalog conversation (IA5d)

From search or advanced help, choose **Catalog chat**. Keep the guided
form intact when switching. Focus the chat input. Nothing leaves the
dialog until the operator sends a message. State that this is a local
public catalog lookup, ask for clues only and give a working example.

- Start with literal [remembered words](../catalog/guided-discovery.md)
  or ask `Do you have books about winter?` or `Tem livros sobre inverno?`.
  A final question mark is optional. With active clues, add words with
  `and wind` or `e vento`. Reject missing context, ambiguous continuations,
  filters and unsupported input. Do not silently start over or relax terms.
- Offer up to three numbered Works with the same OPAC links, first credit
  and per-word evidence as remembered words. A reply such as `the second
  one` or `o segundo` selects only from the immediately preceding list.
  Repeat the public search and verify the ordered Work and Instance pairs.
  Invalidate a changed list. A reference never authorizes a lookup by ID.
- Show accepted operator messages, the active clues and only the latest
  answer. A failed refinement or no match leaves earlier clues available.
  Never reuse stale links. Clear the input on success. Allow correction,
  stopping a request and starting over. Clear chat on exit, navigation,
  detected access loss or five minutes of inactivity. Ignore late replies.
  Another tab, a reopened dialog and a new session start empty.
- POST `/equipe/ia/conversa` accepts up to 4096 bytes of JSON. Treat all
  context as untrusted. Recheck the same staff identity and CSRF as
  remembered words before and after each lookup. Send no transcript,
  result labels, page context or account data. Respond with no-store.
  Each message is at most 256 characters. The combined search keeps the
  existing six-word limit, one public search and twelve-hit review budget.
  Never persist a conversation or contact a provider. The ordinary record
  route enforces public visibility again when opened.

### Details of a selected edition (IA5e)

With one result or after an ordinal selection, offer **Tell me more**
(`Fale mais`). Send that question only on explicit activation and never
overwrite a draft. Accept it as typed text too. Support **What is the
summary?**, **What are the subjects?**, **Who published it?** and
**When was it published?** and their Brazilian Portuguese equivalents.
Return only the requested public fields, or all four for the general
question. Keep the current evidence, edition link and clues.

- Require active clues and a prior result. Repeat the same bounded
  public search. With multiple matches, verify the ordered pairs and ask
  which one. For a single choice, require the exact Work and Instance
  pair among the verified results even if its position changed. Otherwise
  return 409 and clear the conversation. Never substitute another edition.
  A rejected question (422) removes the old answer but keeps the last
  successful selection for correction. Recheck it on the next request.
- Use the current public record from that search. Show its literal summary
  (up to 480 characters), subjects, publisher and publication date (up to
  160 characters per field). Mark excerpts with an ellipsis and missing
  values explicitly. Treat all values as text, never commands or HTML.
  Never send these details back as context or keep them in a transcript.
