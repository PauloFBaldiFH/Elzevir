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
