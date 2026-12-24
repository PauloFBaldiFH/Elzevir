# Provider text exchange

> Status (Paulo, 2026-12-21, [ADR 0028](../../adr/0028-one-assistant-with-typed-tools.md)):
> this document describes the single exchange that capture uses on
> `main` and, from stage E2, the [dialogue with tools](#turns-and-tools),
> the [answer as it is written](#the-answer-as-it-is-written), the
> [model list](#model-list) and the [connection test](#connection-test).
> Stage E3 changes how a profile and its key are provisioned
> ([assistant](../interface/assistant.md#2-configuration-the-ai-center)).
> Each stage updates this document before its code.

IA2a defines the non-streaming text exchange used before a catalog proposal can
reach [native validation](ai-proposals.md). It can also carry other text tasks.
The calling application selects the protocol, supplies trusted instructions and
passes authorized evidence separately. The model is a free-text identifier.
The caller owns authentication, transport, timeouts, cancellation and permission checks.

| Protocol | Outbound JSON | Accepted response |
| --- | --- | --- |
| OpenAI Chat Completions | System and user messages, model, `max_completion_tokens` | Exactly one choice with assistant role, a text string and finish reason `stop`. Any explicit refusal, tool or legacy function call prevents delivery. |
| Anthropic Messages | Top-level system string, one user message, model, `max_tokens` | An assistant message of type `message` with stop reason `end_turn`. Concatenate the text blocks verbatim. Skip `thinking` and `redacted_thinking` blocks, which current models send without being asked. Refuse any other block, including tool use. |

The single exchange uses ordinary JSON with streaming disabled. A truncated answer,
model refusal, empty answer or malformed success envelope produces a typed error.
A non-success HTTP status is handled before inspecting the response body. Errors
never include the request, response, model, endpoint or credential. Provider
usage is optional. Keep input and output counters as reported. In particular,
Anthropic's input counter excludes separately reported cache reads and writes.
Chat Completions includes in its input counter the part it read from its cache
(`prompt_tokens_details.cached_tokens`), so that part is taken out of the input
and kept as a cache read. In both protocols the three input counters then add up
to everything the model read. A cached part larger than the input is ignored.
Absent usage is unknown. Monetary estimates need separate pricing information.

The text-only pilot accepts up to 256 bytes for the model, 8 KiB of instructions,
16 KiB of evidence and an output request of 1 through 4,096 tokens. The encoded
body has a 64 KiB cap including JSON escaping. The complete response envelope
has the same 64 KiB cap, and the native catalog parser independently limits
its JSON payload to 16 KiB. A transport must enforce the response cap during
reading, including responses without a Content-Length. No photos or server
configuration are enabled by this increment.

The protocol fixtures follow the official [OpenAI Chat Completions request](https://github.com/openai/openai-python/blob/43b6ff60b2751dcb25167d6b010e603d31b9b5b0/src/openai/types/chat/completion_create_params.py)
and [response](https://github.com/openai/openai-python/blob/43b6ff60b2751dcb25167d6b010e603d31b9b5b0/src/openai/types/chat/chat_completion.py),
and the official [Anthropic Messages request](https://github.com/anthropics/anthropic-sdk-python/blob/002aeffc6647e6980d34c7107f71862017fd30ff/src/anthropic/types/message_create_params.py)
and [response](https://github.com/anthropics/anthropic-sdk-python/blob/002aeffc6647e6980d34c7107f71862017fd30ff/src/anthropic/types/message.py).

## Turns and tools

Stage E2 adds a dialogue to the same crate, protocols and transport. It is
the ground for the [assistant](../interface/assistant.md). No screen uses it
yet, and it defines no tool of Elzevir's: the caller supplies the tools,
checks permissions, runs them and returns their results.

### The dialogue

1. A dialogue is created for one protocol and one model, with its trusted
   instructions, its closed list of tools and its output limit. None of them
   can change afterwards. Current Claude models refuse a history whose
   instructions, tools or earlier messages were edited.
2. A turn starts with a question and ends with an answer. Between them the
   model may ask for tools any number of times. The caller counts these
   steps and applies the limit of the assistant specification.
3. The dialogue accepts only the next valid move: a question when no turn is
   open, a reply when a request is waiting, and results when calls are
   waiting. Any other move is refused as an invalid request.
4. The assistant's message goes back as it came. For Messages this is the
   whole `content`, reasoning blocks included. For Chat Completions these
   are `role`, `content`, the whole `tool_calls` and, when present,
   `reasoning_content`, `reasoning` and `reasoning_details`. Other response
   fields are left out, because a request does not define them.
5. An open turn can be discarded, for example after an error. Everything
   from its question on leaves the history.
6. Between turns the caller can keep only the last turns. Whole turns leave
   from the front. In Messages, the reasoning blocks of the turns that
   remain are removed too, since they are bound to what was cut. In Chat
   Completions the reasoning stays, because DeepSeek requires it.
7. The dialogue lives in memory only and has no diagnostic representation.

### On the wire

| Part | Chat Completions | Anthropic Messages |
| --- | --- | --- |
| Tool | `tools[]` with `type: function` and `function` of `name`, `description`, `parameters` | `tools[]` with `name`, `description`, `input_schema` |
| Call | `message.tool_calls[]` with `id` and `function` of `name` and `arguments`, a JSON object in a string | `content[]` block `tool_use` with `id`, `name` and `input`, a JSON object |
| Result | One message of role `tool` per call, with `tool_call_id` and `content` | One user message with a `tool_result` block per call, with `tool_use_id`, `content` and `is_error` |
| Answer | Finish reason `stop` | Stop reason `end_turn` |
| Calls | Finish reason `tool_calls`, or `stop` with calls, which some compatible servers send | Stop reason `tool_use` |

- The choice of tool is always the model's. Neither protocol receives
  `tool_choice`, since current Claude models refuse a forced call.
- Chat Completions has no field for a failed tool. The result's text has to
  say it. Messages also receives `is_error`.
- Results answer every waiting call, once each, and are sent in the order
  of the calls.

### Limits

| What | Limit |
| --- | --- |
| Tools in a dialogue | 32, with distinct names |
| Tool name | 1 to 64 ASCII letters, digits, `_` or `-` |
| Tool description | 2 KiB, not blank |
| Tool schema | 4 KiB encoded, an object schema |
| Instructions | 8 KiB |
| Question | 16 KiB |
| Tool result | 16 KiB, not blank |
| Calls in one reply | 8 |
| Arguments of one call | 8 KiB |
| Output requested | 1 to 16,384 tokens, reasoning included |
| Request body | 512 KiB |
| Whole reply | 256 KiB |

### Refusals

A refused reply adds nothing to the dialogue and no call reaches the caller.
Errors carry no content.

| Reply | Error |
| --- | --- |
| Truncated or malformed JSON, wrong role, a repeated field in the envelope or message, a repeated call identifier, arguments that are not an object, no text and no call, calls announced and absent or present and not announced | Invalid reply |
| A tool that is not in the dialogue's list | Unknown tool |
| Over a size or count limit | Too large |
| Output limit reached, paused or otherwise unfinished, including a call in it | Incomplete |
| Refusal or content filter | Refused |
| Legacy function call or another kind of block | Unsupported content |

Whether the arguments fit the tool is the caller's check, against a closed
type for each tool. The schema only guides the model.

The formats were checked on 2026-12-22 against Anthropic's pages on
[tool definitions](https://platform.claude.com/docs/en/agents-and-tools/tool-use/define-tools),
[stop reasons](https://platform.claude.com/docs/en/build-with-claude/handling-stop-reasons)
and [preserved thinking](https://platform.claude.com/docs/en/build-with-claude/preserved-thinking),
the types of [openai-python](https://github.com/openai/openai-python/tree/main/src/openai/types/chat),
and the pages of [DeepSeek](https://api-docs.deepseek.com/guides/thinking_mode/)
and [OpenRouter](https://openrouter.ai/docs/guides/best-practices/reasoning-tokens)
on returning the reasoning. No real provider was called.

## The answer as it is written

A dialogue always asks for the reply by events (`stream: true`). The caller
receives the visible text in pieces, and the finished step at the end.

1. The events are put back together into the whole reply, which then passes
   the same reading, limits and refusals as [above](#refusals). There is no
   second set of rules for events.
2. Pieces of text are provisional. A refusal, a cut or an unknown tool can
   still come after them, and then the exchange fails and adds nothing to
   the dialogue. The caller withdraws what it showed or marks it unfinished.
3. Only visible text is delivered in pieces. Reasoning and calls are not.
4. A server that ignores the request for events and sends the whole JSON
   reply is accepted. Its text comes only with the finished step.
5. Stopping is dropping the exchange. The connection closes, the place in
   the queue is free, and the dialogue stays as it was. It cannot promise
   that the provider stopped billing.

| Event | Handling |
| --- | --- |
| Messages `message_start`, `content_block_start`, `content_block_delta`, `content_block_stop`, `message_delta` | Fill the message. Blocks start in order. A tool's input arrives as pieces of JSON text and is read when the reply ends. |
| Messages `message_stop` | The reply is finished. |
| Messages `error` | `overloaded_error` and `api_error` are unavailable, `rate_limit_error` is the rate limit, `authentication_error` and `permission_error` are access denied. Any other is an invalid reply. |
| Messages `ping` and event types not listed here | Skipped, as the provider's versioning policy asks. |
| A Messages piece of a type not known here | Unsupported content, since the message could not be returned as it came. |
| Chat Completions chunk | Adds `content`, `refusal`, the calls by their `index`, and the reasoning fields. The last `usage` counts. |
| Chat Completions chunk with `error` | Classified by its numeric code as an HTTP status, or unavailable. |
| Chat Completions `[DONE]` | The reply is finished. A stream that ends after a finish reason is also finished, because some servers leave the mark out. |

A stream that ends before that is incomplete. One stream has at most 8 MiB on
the wire, 256 KiB in one event and 256 KiB of reassembled reply.

### Queue

An institution runs up to three dialogues' exchanges at once, and up to six
more wait in order. The caller is told when an exchange has to wait. The
next one is refused as busy. The wait counts in the deadline. Photograph
reading and suggestions keep their own single place and their busy refusal.

### Two spellings of a Chat Completions request

OpenAI's current models take the output limit as `max_completion_tokens` and
send token counts in a stream only with `stream_options.include_usage`.
Mistral documents only `max_tokens` and no `stream_options`, and DeepSeek
only `max_tokens`. A profile therefore has a dialect: `OpenAi`, the default
and what capture always sent, or `Compatible`, with `max_tokens` and no
`stream_options`. The connection test finds the one that works. Stage E3
saves it with the profile.

## Model list

The list comes from the approved endpoint's own server: an address ending in
`/chat/completions` or `/messages` has its list at `/models` in the same
place. Any other address has no list, and the model is typed by hand, which
is always possible. The request follows every transport rule and carries the
credential to the same host only.

Read only the `id` of each entry of `data`, in the provider's order, without
repetition. Names that cannot be a model name are left out. The reply has at
most 4 MiB. At most 2,000 names are kept, and the result says whether the
list is whole. The list proves nothing about what a model can do.

## Connection test

The test runs only when the caller asks. It makes up to four small billable
requests, sends no library data and changes nothing. Each step reports on
its own.

| Step | Sent | Passes when |
| --- | --- | --- |
| Model list | The request above | A list is read. Failure does not stop the next steps. |
| Answer | A fixed question asking for one word | Any text returns. In Chat Completions, HTTP 400 or 422 is tried once more in the other dialect. |
| Tool | A dialogue with one test tool, by events | The model calls it with the fixed word. |
| Image | A synthetic picture with three colored stripes | The text names the three colors in order. |

A step ends as passed, not shown (the model replied without doing it),
failed with its typed error, or skipped. When the answer fails, the tool and
the image are skipped. The typed error tells the key, the network, the
provider and the limit apart, without any text from the provider.

The network has two errors. *Not reached* means that no secure connection
was made (name resolution, address policy, TCP or TLS), so nothing was
sent. *Connection failed* means that the request may have left. A deadline
is a third error and also proves nothing about what left.

## IA2b HTTPS transport

The server constructs one transport per enabled institution with an exact HTTPS
API endpoint, its matching protocol, an API credential, and a total deadline
greater than zero and at most two minutes. Only operator-approved endpoints
belong here. Callers supply model and text for each exchange. The destination
and credential are fixed together. Creating a client sends no request.

The client validates the hostname and certificate using system trust roots.
It accepts DNS names, checks addresses at connection time and connects only
to the checked public addresses. It refuses mixed public/private answers.
It disables proxies, redirects, automatic retries and compression. A redirect
returns its status to the caller. Sensitive headers apply to one request.
Streaming reads stop at the cap even if the server omits Content-Length.
The body of an unsuccessful response is never needed for diagnostics.

One in-flight single exchange is permitted per transport. Dialogues have
a [queue](#queue) of their own. Share the same transport
across the institution's calls. Overlap returns a busy result immediately.
Dropping the exchange future cancels local work and releases its permit.
Timeout or cancellation cannot promise that the provider stopped billing.
Ordinary catalog operations have no dependency on client construction.

## IA2c catalog photographs

A client starts text-only. The institution may explicitly select a free-text
vision model at construction for the same approved destination and credential.
An image request to a text-only client fails locally. There is no fallback
to another model, provider, or text request.

The pilot accepts one to three JPEG photographs in evidence order. Each input
is at most 2 MiB, with at most 4 MiB combined. Reject dimensions above 3,072
on either axis or 4 million pixels per image before pixel decoding. Read the
documented orientation, apply it to the pixels, and encode a new JPEG at quality
85. Only pixel data is sent. Source EXIF, GPS, comments, appended data and file
names are excluded. Visible text or faces in a photo can still be personal
information. The calling workflow must authorize the destination and minimize
what the operator sends.

The normalized JPEGs have the same per-image and combined byte caps. Encode
them as inline image parts after the user's text. Cap the complete body at
6 MiB and retain the 64 KiB response limit. The text and photo paths share
one institution slot. Decoding and encoding run off the async executor. If
the caller cancels during preparation, the bounded work releases the slot
when it finishes and its result is discarded. No provider request starts.

The configured deadline includes the preparation queue, encoding and network.
Conversational and multimodal responses both pass through the existing response
decoder. Catalog acceptance still requires the native proposal validator.

As a sizing check, a synthetic 1,240 × 1,754 RGB title page with a lightly
textured background, printed title, author and ISBN was sent to a loopback TLS
Messages server. At input JPEG quality 90 it occupied 136,891 bytes. The
normalized, base64-encoded Messages request occupied 191,312 bytes.
The unoptimized Linux test took 1.18 seconds including server setup and
peaked at 16,068 KiB RSS for the test process. These measurements cover one
synthetic page and exclude provider inference.

## Offline institution check

The installation operator can check the settings of the current process
with `elzevir diagnose --data-dir DIR --check-ai`. The optional section
belongs to `DIR/elzevir.toml`. The operational `--config` file can select
the directory instead. An example with a fictional destination follows.

```toml
[ai]
enabled = false
provider = "Library gateway"
protocol = "chat-completions"
endpoint = "https://gateway.example.org/v1/chat/completions"
credential = "CATALOG"
vision_model = "library-vision"
text_model = "library-text"
timeout_seconds = 30
```

- With no AI table in the file, the choice belongs to the AI Center
  ([assistant.md](../interface/assistant.md), section 2). Any `[ai]` or
  `[[ai_profiles]]` table takes the whole decision from it, and
  `enabled = false` then leaves assistance disabled. Set it to true
  to check the profile and allow the staff server to use the configured
  vision model after restart. See [staff activation](#staff-activation).
- The provider label identifies the service independently of its wire
  protocol (`chat-completions` or `anthropic-messages`). Model names are
  free text. Supply at least one. The vision model permits photo processing
  and the text model permits gap suggestions. Neither substitutes for the other.
- The endpoint is the exact HTTPS request URL. The total exchange deadline
  defaults to 30 seconds and accepts 1 through 120. The existing byte, token,
  image and single-exchange limits still apply.
- Use a credential alias of 1 through 48 uppercase ASCII letters, digits
  or underscores, starting with a letter. For the example, provision
  `ELZEVIR_AI_CATALOG_ENDPOINT` with the identical URL and
  `ELZEVIR_AI_CATALOG_KEY` with the secret in the service environment.
  Use a separate environment per institution. Pinning the destination on
  the host prevents a restored TOML file from redirecting the credential.
  The process checks the pin before reading the key. Never enter a key in
  TOML, a URL, an argument or a model name. Encrypted backups may include
  the original institution file and its alias. Provision the environment
  separately after restore. Review the provider's retention terms before use.

The [diagnostic](../operations/diagnostics.md) constructs the bounded HTTPS
client and releases it without DNS, HTTP, catalog reads or writes. Its status
is one of `disabled`, `invalid_configuration`, `destination_unapproved`,
`credential_unavailable`, `trust_unavailable` or `ready`. A ready result
means local construction succeeded. With no AI table in the file and a key
saved by the AI Center, the report is `{"ai": "set_on_screen", "key": "saved"}`,
or names in `key` why the key file cannot be used. It does not open the
database, so whether AI is on is seen on the screen. Network policy at connection time, API
access, model availability, billing and the service process environment
remain unverified. The report includes only the status and capability flags.
Normal library configuration reads never resolve this credential.

## Institution audit of catalog assistance

IA4 uses the existing institution writer and audit log for two in-process
commands. The caller supplies the authenticated staff ID and server-held
institution scope. Neither command is available through serialized input.
Each commit requires an existing, enabled account with staff interface and
cataloguing grants. A failure prevents dispatch or release of the result.

1. Before sending any evidence, wait for the committed
   `catalog.capture_authorized` sequence. Record the operation (photographic
   reading of a title page or of subjects, with image count and total input
   bytes, or missing-field request) and separate lowercase SHA-256
   fingerprints of the configured provider label and model name, computed
   over their exact UTF-8 bytes. This lets
   operators match a known profile without copying free text to the log.
2. After the exchange, wait for `catalog.capture_finished` referencing that
   sequence and the same operator. Accept at most one outcome, including
   empty, rejected and failed replies. Retain optional provider counters
   separately, including cache creation and reads. A missing value is unknown.
   No estimates, evidence, URLs, credentials, prompts, responses or error
   strings belong in either event.

The database supplies the actor column and UTC timestamp. Each institution
owns its log. A start without a finish means an unknown outcome, for example
after interruption, revocation or a storage failure. It proves authorization
only. Never automatically resend or assume zero cost. No writer transaction
spans network I/O. Both events leave the catalog, confirmation receipts and
index untouched. Human approval remains a separate `catalog.confirm_capture`
operation. Approved values keep their attribution as specified in
[AI proposals](ai-proposals.md#approved-fields-and-provider-usage).

### Institution capture adapter

The executable package binds the approved HTTPS client to the configured
provider and models. Attaching capture to staff review requires a vision
model. A text model alone leaves the station unchanged. With both models,
only an explicit request for missing values uses the text model. Both
operations share a single client and use the institution scope read from
the same store as the review and its audit writer.

Wait for authorization on a blocking worker before calling the selected
reader once. A second blocking task records its outcome before returning
any values. A missing permission at either commit denies the operation.
Other writer failures make the operation unavailable. An interrupted call
can leave a lone authorization. Never retry or fall back to a different
model.

| Reader result | Recorded outcome | Staff review |
| --- | --- | --- |
| Valid native proposal | proposed | Actor-bound proposal |
| No supported values | empty | Unreadable photos or no suggestion |
| Invalid or unrequested values | rejected | Unavailable |
| Photograph refused, provider busy or not reached: nothing was sent | not_sent | Unavailable |
| Failure after the request may have left | failed | Unavailable |

Preserve reported counters on completed replies, including rejected ones.
Record unknown usage on failure. Local readiness diagnostics construct the
same adapter without contacting a provider or opening an institution store.

### Staff activation

At server startup use the same institution configuration snapshot as the
catalog. Only an enabled profile with a vision model may resolve the host
pin and credential for capture. A missing, disabled or text-only profile
leaves the new-family form and manual cataloging unchanged. The diagnostic
can still check a text-only profile. Restart after changing the profile or
service environment.

Construct one client for the institution without probing the provider.
If the profile fails validation, host approval, credential or TLS setup,
or if the store cannot supply the capture scope, leave the station off.
Emit one `catalog.capture_unavailable` warning without settings or error
text. Operators can run `elzevir diagnose --check-ai` in the same service
environment to check the profile. Existing structural TOML errors, including
unknown keys, still fail configuration loading.

An authorized cataloger sees the photo control in the new-family form.
Opening the form, checking the current reading and signing in never send
evidence or record an exchange. Only an explicit upload with the current
session, cataloguing permission and CSRF token can start a reading. The
existing privacy notice, image limits, review and approval rules apply.
Missing-field suggestions require a text model and their own staff action.
An unavailable or failed exchange leaves manual cataloging usable.

### Staff administration of capture profiles

This section holds for an institution whose `elzevir.toml` has an `[ai]`
or `[[ai_profiles]]` table. Without one, the same address is the
[AI Center](../interface/assistant.md#2-configuration-the-ai-center), and what is chosen
there takes effect without a restart.

An administrator with the system permission opens `/equipe/admin/ia` and
chooses a complete vision and optional text profile or turns capture off.
The page shows the running profile separately from the choice for the next
server start. Changes require explicit confirmation, the current CSRF token
and the version displayed on the page. A stale edit loses with HTTP 409.
No call goes to a provider when opening or saving this page.

The operator provisions the default `[ai]` as above. To offer more choices,
append up to eight `[[ai_profiles]]` tables in the same file, each with
the same fields and its own distinct provider label. For example, to offer
a second model pair on the same host, append the following.

```toml
[[ai_profiles]]
enabled = true
provider = "Library gateway (alternate)"
protocol = "chat-completions"
endpoint = "https://gateway.example.org/v1/chat/completions"
credential = "CATALOG"
vision_model = "alternate-vision"
text_model = "alternate-text"
timeout_seconds = 45
```

The main `enabled` flag is a host veto. Only enabled, structurally valid
vision profiles are offered. The browser receives the public labels, models,
protocol and timeout. URLs, credential aliases and credentials remain on
the host. Resolve the pin and credential only for the selected profile at
startup. The offline diagnostic continues to check the file default and
never opens the database.

Until the first save, use the original file default. Persist only the
selection fingerprint or an explicit off choice and a revision through the
institution writer. Audit the actor, change and expected revision. Bind
the fingerprint to all profile settings except the secret itself. A missing
or changed selection disables capture until reviewed, including after a
restore. Never fall back to another destination. Restart is required for
all changes, including turning capture off. Existing reviews follow the
normal session lifecycle.

### Daily review and authorization limit

On `/equipe/admin/ia`, and by person on `/equipe/admin/ia/uso`
([AI Center](../interface/assistant.md#27-limits-and-consumption)),
administrators can review today's institution-wide
authorizations for photograph batches and suggestion requests, finished
outcomes, missing outcomes and provider-reported input and output tokens.
The library's day belongs to the authorization. A completion must match its actor
and sequence. Show how many exchanges reported counters. Unknown usage
never means zero. The input shown adds the reads and writes of the cache,
with the part read from the cache beside it. Do not infer cost,
or expose model fingerprints or evidence. Only the page of use and limits
names the staff login of each line.

The host may set `ai_daily_limit = 100` at the top of `elzevir.toml`, before
any table. This example allows 100 exchanges per institution per day of the
library's time zone, across staff, profiles and both operations. Omission
leaves the limit to the [AI Center](../interface/assistant.md#27-limits-and-consumption). Zero prevents all new authorizations. Changing this
nonnegative 32-bit integer takes effect at restart without resetting usage.

The writer counts the day's authorizations inside its savepoint, for the
institution and for the operator. On exhaustion it rolls back the attempted
authorization. The staff route returns HTTP 429 with a daily-limit notice
distinct from a busy station. An authorization that ended as `not_sent`
gives its slot back. Any other attempt counts, also after a provider
failure, a cancellation or an interruption. Finishing an authorized request
does not consume a second slot. The limit does not restrict manual cataloging,
local lookups, review or confirmation. It bounds attempts, with no guarantee
about the provider's bill or calls made outside Elzevir.

## Recovery checks (IA13a)

A failed photographic exchange releases the institution's slot. A 503
response contributes no fields. Only another explicit operator submission
may start a new request. The automated exchange check uses a local test
certificate and synthetic evidence, with production trust and address
checks unchanged.

For a repeatable sizing check, run one successful photographic reading
in an isolated test process. Record input JPEG bytes, exact HTTP body
sizes, exchange count, elapsed time and peak process RSS. Include the
test peer in the process measurement, and distinguish this local path
from real provider latency. Neither timing nor RSS is a portable gate.

### Reproducing the synthetic page check

Run `cargo test --locked -p elzevir-ai --lib one_synthetic_catalog_page -- --nocapture`
and use the test executable printed by Cargo for process measurements.
On Linux run that executable alone under a peak RSS monitor with
`one_synthetic_catalog_page --nocapture`. Run each sample in a new
process so earlier tests cannot raise the high-water mark.

On Linux x86-64 with Rust 1.97 and an unoptimized test build, three
single-test runs on a shared runner gave the following results at
`5c7364842`. The synthetic 1,240 × 1,754 grayscale image has patterned
paper and text-like bands encoded at JPEG quality 90. A loopback TLS
Messages peer returns a fixed fictional catalog proposal.

| Observation | Result |
| --- | --- |
| JPEG input | 360,875 bytes |
| HTTP exchanges per reading | 1 |
| Request and reply bodies | 477,762 and 370 bytes |
| Reading latency | 1.069, 1.576 and 1.679 seconds |
| Maximum process RSS across runs | 16,340 KiB |

Latency covers the call to read, normalize, transmit and validate one
batch, including the local TLS exchange. Image generation, test setup,
browser, catalog writer and remote inference are outside the timer.
Peak RSS includes fixture generation and the local peer. This check does
not measure transcription quality, the full server or provider billing.

### Browser check

Use a disposable institution with a synthetic vision profile and a
cataloguer account. Set `ELZEVIR_URL`, `ELZEVIR_LOGIN` and
`ELZEVIR_PASSWORD` in the test environment. With the existing Playwright
and Chromium setup in `e2e`, run `npm run ai-capture` there. The test
opens a manual draft and checks the current session against the server.
It intercepts uploads in the browser, holds one failure until Escape
returns to the draft and checks recovery after a second explicit send.
It then supplies a synthetic comparison in Chromium and checks a delayed
denial, a busy station, an unavailable service and a consumed opportunity.
It also takes what does not differ in a comparison of ten properties, sees
which ones stay open and reads the choices that the page sends.
The server rejects a mismatched CSRF token and a request without the
session cookie. The test checks removal of the evidence and keyboard
recovery in both cases. No suggestion reaches a provider. The Rust tests
cover actual upload authorization and transport separately.
