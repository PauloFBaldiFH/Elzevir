# Provider text exchange

IA2a defines the non-streaming text exchange used before a catalog proposal can
reach [native validation](ai-proposals.md). It can also carry other text tasks.
The calling application selects the protocol, supplies trusted instructions and
passes authorized evidence separately. The model is a free-text identifier.
The caller owns authentication, transport, timeouts, cancellation and permission checks.

| Protocol | Outbound JSON | Accepted response |
| --- | --- | --- |
| OpenAI Chat Completions | System and user messages, model, `max_completion_tokens` | Exactly one choice with assistant role, a text string and finish reason `stop`. Any explicit refusal, tool or legacy function call prevents delivery. |
| Anthropic Messages | Top-level system string, one user message, model, `max_tokens` | An assistant message of type `message` with stop reason `end_turn`. Concatenate consecutive text blocks verbatim. Refuse non-text blocks, including tool use and thinking. |

Both formats use ordinary JSON with streaming disabled. A truncated answer,
model refusal, empty answer or malformed success envelope produces a typed error.
A non-success HTTP status is handled before inspecting the response body. Errors
never include the request, response, model, endpoint or credential. Provider
usage is optional. Keep input and output counters as reported. In particular,
Anthropic's input counter excludes separately reported cache reads and writes.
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

One in-flight request is permitted per transport. Share the same transport
across the institution's calls. Overlap returns a busy result immediately.
Dropping the exchange future cancels local work and releases its permit.
Timeout or cancellation cannot promise that the provider stopped billing.
Ordinary catalog operations have no dependency on client construction.
