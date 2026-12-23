# ADR 0028: One assistant, with typed tools that Elzevir runs

- **Status:** accepted (Paulo, 2026-12-21). He approved the plan of the
  assistant audit as recommended, which settles its decisions D1 to D6.
  They are recorded under "Paulo's choices". D7, a trial with a real
  provider, is decided when stage E4 is ready.
- **Revises:** the [interaction specification](../UI_BIBFRAME_INTERACTION_SPEC.md),
  section 17.2, item 6, in how the access key reaches the server (Paulo's
  decision of 2026-11-16). Everything else in that item stays in force:
  the key never reaches the browser or the database, the model is free
  text, and only API providers are used.
- **Closes:** the line of increments IA5 to IA13 recorded in the
  [AI roadmap](../architecture/ai-assistant-roadmap.md). What they
  delivered stays on `main`. No new increment is added to that line.
- **Roadmap:** the assistant keeps its own lane outside the evolution
  waves ([doc 03](../architecture/03-reconstruction-strategy.md),
  "Evolution roadmap (v7.5 audit)"). Its stages E1 to E9 are under
  "Stages" below and at the top of the AI roadmap.
- **Basis:** the audit of the assistant delivered to Paulo on 2026-12-22
  (outside the repository). It read the code on `main` at `cb003814`, ran
  the server with the fictional rehearsal package, and tried about fifty
  sentences in the staff interface through a browser.
- **Specifications it governs:** the new [assistant](../specs/interface/assistant.md),
  and, as each stage reaches them, the
  [provider exchange](../specs/catalog/ai-provider-formats.md),
  [AI proposals](../specs/catalog/ai-proposals.md),
  [contextual help](../specs/interface/contextual-help.md), and
  [guided discovery](../specs/catalog/guided-discovery.md).

## Context

Elzevir on `main` has one real use of a language model: reading
photographs at the capture station. One to three photographs go to a
vision model, the answer must fit a closed schema, and nothing is saved
without the cataloger's approval. The transport accepts only HTTPS and
only public addresses, and every use is audited.

Everything else that the interface presents as AI is fixed text and a
grammar of phrases. This was measured by execution, not by reading:

1. **The catalog chat refuses ordinary questions.** Of 16 first questions
   a person at the desk would ask, 3 brought a useful answer, 8 were
   refused and 5 came back empty. Of 12 follow-ups, 9 were refused. The
   Portuguese for "do you have books about slaves?" works in one wording
   and is refused in another.
2. **The line grows by phrase.** About 78 pull requests entered between
   2026-12-03 and 2026-12-21. Guided discovery alone has 22 increments,
   IA7a to IA7v, each adding words to the same grammar. Natural language
   is not reached by adding phrases.
3. **Turning AI on needs a technician.** It takes an edit of
   `elzevir.toml`, two environment variables, and a restart. The
   administration page only chooses among profiles someone prepared on
   the server. Elzevir is meant for libraries with no technician.
4. **The provider layer cannot carry a conversation.** It sends one
   question and reads one answer. It keeps no turns, refuses a tool call
   as unsupported content, does not read the answer as it arrives, and
   serves one request at a time for the institution.

The foundations are sound and are reused: the typed search with fields,
facets and an approximate mode; the registries of staff screens, of
institutional choices, of glossary terms and of personal data; the
permission checks of contextual help, repeated on every read; and the
pattern of the capture station, which authorizes, exchanges, records, and
confirms through a ticket bound to the staff session.

## Decision

### 1. The model proposes, Elzevir executes

There is one assistant for staff. In each turn the model reads the
question and may call tools from a closed list. Elzevir runs each tool
with the operator's own session, checks the permission again, reads the
data, and draws the answer. The model then writes a short text from what
the tool returned to it.

The model never decides who may see or do something, never writes to the
database, never receives SQL access, and never produces HTML. Its text is
handled as text.

The assistant uses the tool calling that both provider protocols already
define. There is no second mode for models without it: the connection
test proves that the chosen model calls a tool, and the administration
screen does not turn the conversation on for a model that fails the test.

### 2. Two disciplines on every tool

1. **A tool declares what may return to the model.** Catalog data and
   help about Elzevir may return. Patron data does not: the model receives
   an opaque reference valid for one conversation, counts, and dates, and
   the screen receives the full card.
2. **Cards come from the tool result.** A record, a list, a patron, a
   proposal, or a screen of the system is drawn by a server template from
   validated identifiers. Nothing on the page is built from model text.

A result that enters the conversation is data, never an instruction. No
tool writes and no tool reaches the network, so the worst outcome of text
planted in a record is a wrong answer on the screen.

### 3. Where it lives

- One `assistant` module in `elzevir-app` holds the conversation service,
  the tools as a closed `enum` with typed arguments, and the references
  of a conversation. It is not a plugin system and not a new crate.
- `elzevir-ai` gains turns, tool calls, reading by events, the listing of
  models, and a connection probe, for its two protocols
  (`chat-completions` and `anthropic-messages`). There is no adapter per
  provider brand.
- The layers of `tools/layers.json` do not change. The application
  declares the model port and the binary implements it over `elzevir-ai`,
  as it does for capture.

Four contracts are new: the model port (turns and tools in, events out);
the tool and its outcome, which separates what goes to the model from
what goes to the screen; the secret store, which saves, replaces, removes
and tests a key and never returns it; and the proposal.

### 4. Only a confirmed proposal writes

An operation the assistant prepares becomes a proposal: a card with the
state before and after, bound to the operator and the session, with a
validity, a picture of the state it was built on, and an idempotency key.

Only the button of the card confirms. A typed "yes" executes nothing,
because the model takes no part in confirmation. On confirmation Elzevir
checks the permission and the state again and runs the existing command
through the writer thread, so the business rules and refusals are the
ones the desk already has.

### 5. Configuration without a technician

An administration area, the AI Center, turns AI on, chooses provider and
models, shows consumption, and runs the diagnosis. The access key may be
typed there once. Section 2 of the [assistant specification](../specs/interface/assistant.md#2-configuration-the-ai-center)
holds the rules: the key is kept in a protected file on the server, never
in the database, and is never returned; an environment variable keeps
precedence; a lock in the server file turns configuration by screen off.

### 6. Data that leaves the library

Bibliographic data may go to the provider. Patron data does not go: name,
ID number, address, telephone, contact, and reading history stay on the
library's server. The conversation is not stored. The audit keeps who
asked, when, which tools ran, and how many tokens were used, without the
text.

### 7. Elzevir stays whole without AI

With no provider configured, or with the provider down, the panel opens
as local help, with the guided search and the help of the screen that
exist today, under names that do not claim a model. Nothing else in the
system depends on the provider.

### 8. What is put off

- **Reports** come only through the Report Studio, after the engine of
  [ADR 0027](0027-compiled-report-queries.md) publishes its contracts.
  The assistant has no report engine and sends no SQL.
- **Semantic search** (embeddings and a vector store) is put off. Records
  are short, a second index would have to be kept in step, and the main
  gain comes from the model turning a vague description into titles,
  authors and subjects for the typed search. It returns to the table,
  with a measure, if the scenario suite shows vague descriptions failing
  on works the model does not know.
- **Local models** stay out (Paulo, 2026-11-16).
- **An assistant for the public in the OPAC**, **saved conversations**,
  **an adapter per provider brand**, and **the key vault of the operating
  system** are not part of these stages.

## Options considered

| Criterion | A. Translate to the guided syntax | B. Interpret the intent | C. Converse with tools |
| --- | --- | --- | --- |
| How it works | The model rewrites the sentence in the syntax that exists | The model returns intent and fields as JSON; Elzevir runs and answers with fixed texts | The model calls typed tools, reads the reduced result and answers |
| Calls per question | 1 | 1 | 2 to 4 |
| Natural language | In the question only | In the question only | In the question and the answer |
| Follow-ups | Weak | Medium | Good |
| Several steps | No | No | Yes |
| Data returned to the model | None | None | Only what the tool declares |
| Serves help, patrons and operations | No | In part | Yes |
| Main risk | The syntax caps everything | Rigid answers | Cost and planted instructions |

Option C is chosen, with the two disciplines of section 2, which come
from option B. Option A keeps two grammars and solves nothing beyond
search. Option B alone cannot weigh results against a question, and would
need a second mode for whatever takes two steps.

## Consequences

- **Cost.** A turn makes two to four calls. The audit estimated about
  6,000 input tokens and 500 output tokens for a turn with three calls.
  Stage E4 measures the real numbers. Limits per turn and per day bound
  the spend, and consumption is shown in tokens and exchanges.
- **Quality depends on the chosen model.** The acceptance gate of stage
  E4 is a suite of scenarios judged by criteria: the right tool, the right
  arguments, cited records that exist, and nothing invented when a search
  comes back empty.
- **A trade of security for ease.** Today the provider address must match
  an environment variable, which works as a second approval by whoever
  runs the server. With the key typed on a screen that approval becomes
  optional. The lock in the server file restores it for libraries that
  have someone to run the server.
- **The privacy policy follows the code.** The stage that first sends a
  conversation to a provider changes `PRIVACY.md`, `PRIVACY.pt-BR.md` and
  the table of connections, as the
  [privacy policy specification](../specs/operations/privacy-policy.md)
  requires. This ADR changes none of them.
- **Two migrations** are expected: profiles and usage (E3) and proposals
  (E6). Each number is asked of the lane that holds the migration queue.
  Stage E6 found that proposals need none: they live with the
  conversation, and the command itself refuses a state that is no longer
  the one shown (section 7 of the assistant specification).
- **Capture keeps working.** It shares the transport, so its integration
  tests and browser script are the guard while the provider layer grows.

## Stages

Each stage is a set of complete slices. None adds fixed phrases.

| Stage | Priority | Delivers | Pull requests | Needs |
| --- | --- | --- | --- | --- |
| E1. Decision and specification | P0 | This ADR and the assistant specification | 1 | Paulo's approval |
| E2. Model layer | P0 | Turns, tools, reading by events, model listing and connection probe | 2 | E1 |
| E3. AI Center | P0 | Key by screen, providers, models, functions, limits, consumption, diagnosis and first run | 3 | E2 |
| E4. Conversation about the catalog and the system | P0 | Side panel, conversation service, catalog and help tools, scenario suite | 4 | E2, E3 |
| E5. Patrons and circulation, read only | P1 | Situation of a patron and of an Item, and desk counters, resolved locally | 2 | E4 |
| E6. Proposals and operations | P1 | The proposal mechanism and the first operations | 3 | E4, E5 |
| E7. Assisted cataloging | P1 | More fields read from photographs and subjects matched to authorities | 2 | E2, E3 |
| E8. Reports through the Studio | P2 | Find, open and prepare Studio reports | 2 | E4 and the engine of ADR 0027 |
| E9. Cost and validation with people | P2 | Prompt caching, a budget per person and a session with people who use the system | 1 or 2 | E4 |

## Paulo's choices

Recorded on 2026-12-21, from the decision "approve as recommended".

| Decision | Choice |
| --- | --- |
| D1 | Stop the line of fixed phrases and build the single assistant with typed tools (option C). |
| D2 | The key may be entered on a screen and is kept in a protected file on the server. The environment variable stays and has precedence. An optional lock turns the screen off. |
| D3 | Bibliographic data may go to the provider. Patron data never. The conversation is not stored. |
| D4 | Pull request 1514 stays a draft. Stage E4 takes its record projection and its recheck as the body of the record tool and does not publish its phrases. It is closed, with credit, when that part of E4 is on `main`. |
| D5 | A new permission governs the use of the assistant. |
| D6 | The order of the stages, with reports after the new Studio engine. A pull request may pass the 500-line reference when its tests need it, so each one stays a complete slice. |
| D7 | A trial with a real provider, with Paulo's key and fictional data: open, decided when E4 arrives. |

## Reversal

The assistant grows beside what exists. The route of the phrase chat is
removed only in the last pull request of stage E4, when the new one
passes the scenario suite. Guided search and contextual help stay as the
path without a provider.

Turning the provider off returns the panel to local help. Removing the
key file removes the credential. Nothing in the BIBFRAME core, in
circulation rules, or in the parity areas changes. If the direction is
reversed before stage E4, the model layer of E2 and the AI Center of E3
still serve capture.
