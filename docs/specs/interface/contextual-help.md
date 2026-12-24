# Staff contextual help

> Status (Paulo, 2026-12-21, [ADR 0028](../../adr/0028-one-assistant-with-typed-tools.md)):
> the local procedures below stay as the help of the
> [assistant](assistant.md) when no provider is configured. The catalog
> chat by fixed phrases (IA5d) left when stage E4 passed its scenario
> suite: conversation is the assistant's.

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
| settings | [AI Center](assistant.md#2-configuration-the-ai-center) | System | AI Center |
| report-request | [Describe a circulation report](../operations/reports.md#guided-circulation-report-ia6a), including a refused request | Studio, circulation and branch assignment | Edit circulation by branch |
| report-editor | [Editable circulation comparison](../operations/reports.md#editable-circulation-comparison), guided or manual | Same as report-request | Describe a circulation report |
| report-preview | [Explaining displayed counts](../operations/reports.md#reading-a-circulation-preview-ia6b) | Same as report-request | Describe a circulation report |
| deposit | [Starting and publishing a deposit](../repository/deposit.md#staff) | Cataloguing and enabled staff repository desk | Repository listing |
| deposit-file | [File role and access](../repository/deposit.md#staff) | Same as deposit | Repository listing |
| deposit-version | [Uploading and withdrawing versions](../repository/deposit.md#staff-operations-stage-4c) | Same as deposit | Repository listing |
| deposit-collection | [Associating a collection](../repository/deposit.md#staff) | Same as deposit | Repository listing |
| call-profiles | Focus in the call number profiles. [Guide](../../call-numbers.md#1-make-a-profile) | Catalog settings | Catalog settings |
| call-tables | Focus in the author tables. [Guide](../../call-numbers.md#2-install-an-author-table) | Same as call-profiles | Catalog settings |
| call-generate | Focus in an item grid that has call number profiles. [Guide](../../call-numbers.md#give-a-number-to-a-new-item) | Cataloguing | Catalog |
| call-check | Open check of call numbers. [Guide](../../call-numbers.md#check-the-numbers-the-library-already-has) | Same as call-generate | Items as a list |
| call-batch | Review of a change of numbers, its page, or the list of changes. [Guide](../../call-numbers.md#change-many-numbers) | Same as call-generate | Changes to call numbers |
| call-labels | Open labels to replace. [Guide](../../call-numbers.md#replace-the-labels) | Same as call-generate | Labels to replace |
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
