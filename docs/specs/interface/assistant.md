# Staff assistant

> Status: v1, in part. Paulo approved the
> direction on 2026-12-21 ([ADR 0028](../../adr/0028-one-assistant-with-typed-tools.md)).
> Each stage of that ADR updates this document before its code. On `main`:
> the AI Center (section 2) and, of the conversation, the panel, the
> service and the tools of the catalog (sections 3, 4, 5.1 to 5.3 and 10.1),
> with the answer shown as it is written, its Stop button and the tag of the
> open record or screen, and the help about the system (sections 5.4 and
> 5.5), accepted by the scenarios of section 11, and the key of each person
> (section 2.11). The [staff guide](../../ai-assistant.md) says
> what staff can use today.

The assistant is one panel in the staff interface where a person asks in
ordinary language and gets an answer checked against the library's own
data. A language model understands the request and chooses among a few
typed tools. Elzevir runs the tools, checks permission, reads the data and
draws the answer. This is an Elzevir interface feature outside Koha
parity.

This document fixes contracts and limits. It does not fix phrases: no
list of accepted sentences exists anywhere in the assistant.

## 1. Principles

1. **The model proposes, Elzevir executes.** The model never decides a
   permission, never writes, never receives SQL access and never produces
   HTML or scripts. Its text is shown as text.
2. **Usable without AI.** Every task of Elzevir can be done with the
   assistant off. With no provider, or with the provider down, the panel
   opens as local help (section 3, item 9).
3. **Honest names.** A function that calls no model is not called AI. The
   guided search and the help of the screen are local help.
4. **What was understood is always shown.** An answer built on a search
   shows the checked filters under it, with a link that opens them in the
   search screen.
5. **No patron data to the provider** (section 6).
6. **Only a button confirms an operation** (section 7).
7. **API providers only.** No model runs on the library's server (Paulo,
   2026-11-16).

## 2. Configuration: the AI Center

The AI Center replaces the page "AI for cataloging" under Administration.
It requires the **system** permission
([staff-profiles.md](../operations/staff-profiles.md), item 41), because
the key and the bill are the installation's, when they are not one
person's own (item 2.11). A library with no technician
goes from nothing to AI on, on the screen, with no file to edit and no
restart.

### 2.1 Areas

One page, `/equipe/admin/ia`, in the order the choices depend on each other.
A step that needs an earlier one says so instead of showing its form.

| Part | What the person does there |
| --- | --- |
| State | Sees whether AI answers, which provider does, what is missing when it does not, and today's use. Turns AI off |
| 1. Provider and key | Chooses the provider, types, replaces or deletes the key, and reads whether the provider accepted it |
| 2. Models and test | Chooses the model of each use from the provider's list, or types it, and tests it |
| 3. What AI does | Turns each function on or off, reads what each one sends out of the library, and turns AI on |
| A key for each person | Lets people use keys of their own, or stops them, and reads how many have one (item 2.11) |
| Diagnosis | Reads and copies what whoever helps needs to know (item 2.5) |

A second page, `/equipe/admin/ia/uso`, holds the daily limits and the use
of each person (item 2.7). A third one, `/equipe/ia/minha-chave`, is each
person's own and needs no system permission (item 2.11).

1. Each form carries the revision the page showed. A refusal brings the
   page back with the reason, over what is saved at that moment, and with
   what was typed about the provider, except the key.
2. Saving the provider asks at once for its list of models, which is the
   first use of the key and costs nothing. The page says how many models
   came, or why none did.
3. The list and the result of the last test live only in the running
   server, for the address saved. What the test proved is kept with the
   settings.
4. Only uses that already exist are offered: the conversation, reading
   photographs and cataloging suggestions. A model serves the conversation
   only after the test showed that it calls a tool.
5. When `elzevir.toml` decides (item 2.3), the same address shows the
   profiles of the file, as before, and says that the file rules.

### 2.2 Providers

1. Two protocols serve every provider: `chat-completions` and
   `anthropic-messages`. There is no adapter per brand.
2. The screen offers presets. A preset fixes the protocol and the address,
   so the person types only the key, and links to the page where the
   provider gives keys. "Other, compatible with OpenAI or Anthropic" asks
   for a name, the complete address and the format.
3. A preset enters the list only with an address read in the provider's own
   documentation. All of these were read on 2026-12-22:

   | Provider | Address |
   | --- | --- |
   | Anthropic | `https://api.anthropic.com/v1/messages` |
   | OpenAI | `https://api.openai.com/v1/chat/completions` |
   | Google Gemini | `https://generativelanguage.googleapis.com/v1beta/openai/chat/completions` |
   | Mistral | `https://api.mistral.ai/v1/chat/completions` |
   | DeepSeek | `https://api.deepseek.com/chat/completions` |
   | Groq | `https://api.groq.com/openai/v1/chat/completions` |
   | OpenRouter | `https://openrouter.ai/api/v1/chat/completions` |

   Azure OpenAI is not a preset yet: its documentation gives the address,
   `https://RESOURCE.openai.azure.com/openai/v1/`, but the pages read did
   not show how a key, and not a Microsoft Entra token, is sent to it.
4. Every address, preset or typed, passes the rules the transport already
   has: HTTPS only, public addresses only, no redirect and no proxy.

### 2.3 The access key

1. The key is typed once in a form and is kept in a file of its own on
   the server, created with access restricted to the account that runs
   the server. It is never written to the database, a log, the audit or
   a diagnosis.
2. A saved key is never sent back to the browser. The screen shows only
   its last four characters and the date it was saved.
3. The person can replace, remove and test the key. Each of these is
   recorded without the value.
4. The form accepts a key only over HTTPS, or from the server's own
   machine. With secure cookies, the default, the browser sends the session
   only in those two cases. With `insecure_cookies` the server accepts a key
   only from its own machine, and the refusal says so.
5. A profile given by `elzevir.toml` with its environment variables
   (`ELZEVIR_AI_<ALIAS>_ENDPOINT` and `ELZEVIR_AI_<ALIAS>_KEY`) keeps
   working and has precedence over the screen. The screen shows that such
   a profile is in force and cannot change it.
6. A table `[ai]` in the institution's `elzevir.toml` turns configuration
   by screen off, whatever it says. With `enabled = true` its profiles
   rule. With `enabled = false` AI stays off. In both cases a connection
   saved on the screen is not used. A library with someone to run the
   server keeps the second approval it has today.
7. No cryptography is written for this. Protection is the file's access
   control.
8. The key file does not enter backup packages. After a restore the screen
   asks for the key again.
9. The file keeps the address its key was typed for. A key is used only at
   that exact address, so a restored or changed database cannot send it
   anywhere else.

### 2.4 Models and uses

1. There are three uses, each with its own model: conversation and help,
   reading photographs, and cataloging suggestions. A use can be left
   without a model, which turns it off.
2. The model stays free text (Paulo, 2026-11-16). The list read from the
   provider is a help for choosing, because few providers say in their
   list what a model can do.
3. What a model can do is proven by the connection test and saved with
   the profile: whether it calls a tool, and whether it reads an image.
4. Conversation is turned on only for a model that called a tool in the
   test. Reading photographs is turned on only for a model that read the
   test image.
5. Changing the model of a use clears what the test had proven for it and
   turns the use off. Changing the address or the protocol clears the
   three models.
6. Cataloging suggestions are asked for inside the review of a
   photographic reading, so they are turned on only together with it.

### 2.5 Connection test

1. The test connects, lists models, asks a minimal question, asks the
   model to call one test tool, and sends one small synthetic image.
2. It sends no library data.
3. Its result is a plain sentence for each step, such as "the provider
   refused the key", and a technical detail for whoever administers. The
   cause is told apart: key, network, limit or credit, unknown model or
   address, provider, or this server. No text that came from the provider
   is shown.
4. A model chosen for two uses is tested once. One test runs at a time.
5. A step lost to the network, the key or a limit proves nothing, for or
   against, and what an earlier test proved stays. A model that the test
   shows unable to do what a function needs turns that function off.
6. The diagnosis on the screen lists the version, the state, the provider,
   its address and format, the end of the key, each model, the limits and
   the last answer to the list of models, to be copied when asking for
   help. `elzevir diagnose --check-ai` says, on the server and without
   opening the database, whether the file or the screen decides and whether
   the key can be read. Neither shows the key.

### 2.6 Functions and what each sends

Each function is turned on or off by the library and states, on the
screen, what leaves the library when it is used. The statement is the
same text the privacy policy carries.

| Function | Sends to the provider | Stage |
| --- | --- | --- |
| Reading photographs | The page images the cataloger chose | on `main` |
| Cataloging suggestions | The chosen ISBN and the names of the missing fields | on `main` |
| Conversation about the catalog and the system | The question, and catalog and help data the tools return, with the status of an Item and the counters of the desk (items 5.7 and 5.8), and the subjects and contributors of the library (items 5.10 and 5.13) | E4, E5, E6 |
| Questions about a patron | The question, an opaque reference, counts and dates (item 2.12) | E5 |
| Proposals | The same as the conversation. Of a record, the fields that would change, before and after (item 5.11), and how many digital files it has (item 5.15); of an authority, its name and how many works show it (item 5.14); of a patron, counts and dates (item 5.9) | E6 |
| Reports | The question, the names of the reports this person may open, and of what each one shows and asks, with the short lists of the library an answer is picked from (sections 5.16 and 5.17). Never a line of a report | E8 |

### 2.7 Limits and consumption

1. The library sets a daily limit for the institution and one per
   operator, in exchanges. A request over a limit is refused with the
   fact, the value, the source and the next step. A limit left empty is
   no limit, and zero stops every new request.
2. Only what actually left for the provider counts. A failure before the
   request leaves the server does not spend the allowance: a photograph
   that cannot be read, no connection to the provider, or a provider busy
   with another request. A request whose end is unknown counts. A question
   with a key of the person's own does not (item 2.11).
3. Use is recorded by function and by operator, with input and output
   tokens as the provider reports them. The input shown is everything the
   model read, and beside it how much of that came from the provider's
   cache, which costs less (section 4, item 18). Absent counts are shown as
   unknown. The record is the audit log: no second table holds it.
   `/equipe/admin/ia/uso` shows it for today and for the last 7, 30 or 90
   days, one line per person and function, to whoever has the system
   permission. What never left the server is not in it.
4. Consumption is shown in tokens and in exchanges. Money is not shown in
   this version: price tables age.
5. A turn has ceilings of its own (section 4).
6. The day of a limit is the day of the library's time zone, and it begins
   at midnight there.
7. `ai_daily_limit` in `elzevir.toml` has precedence over the
   institution's limit of the screen. The limit per operator is always the
   screen's. The page of use and limits exists also when the file decides
   the provider, says which limit comes from the file, and keeps the
   library's own limit saved under it.
8. A limit holds from the next request, with no restart.

### 2.8 First run

1. Until a provider is chosen, the AI Center begins with what AI does, what
   it sends out, what it never sends and who charges for it, in plain
   words. It shows no use and no diagnosis, because there is none.
2. The three parts of the page are the steps, in order, and each one done
   is marked. The third points to the daily limits. At its end AI is on.
3. Leaving before the end leaves AI off, and what was saved stays.
4. After each answer the focus is on the line that says what happened.
   Leaving with a key, an address, a model or a limit typed and not saved
   asks first.

### 2.9 History and permission

1. Every change in the AI Center shows in its History,
   `/equipe/admin/ia/historico`, through the audit reader: who, when, and
   what changed, never a key.
2. A new permission governs the use of the assistant. It is separate
   from the system permission, which governs the AI Center. It is born with
   the assistant, in stage E4, because until then it would allow nothing.
3. The choices of the AI Center do not enter the choice registry of
   [policy-choices.md](../operations/policy-choices.md). That registry holds
   choices of circulation, money and the catalog, with their Koha origin,
   permission and exceptions, and an entry would have none of them. The AI Center is their
   surface: each choice says there what it does, and the registry of screens
   finds both pages by word.

### 2.10 Where each thing is kept

| What | Where | In a backup |
| --- | --- | --- |
| Key, the address it is for, the date it was saved | `ai-key.json` in the institution's folder, readable only by the account that runs the server | No |
| Provider, protocol, address, models, what the test proved, functions, limits | The one row of the table `ai_center`, one column per value | Yes |
| Whether people may use keys of their own | The same row of `ai_center` | Yes |
| Key of one person, its address and date | `ai-keys/<random name>.json`, under the same rules, in a folder of the same account | No |
| Provider, address, model and what the test proved of it, and the name of that file | One row of the table `ai_own_keys` per person | Yes |
| Who used what, when, whose key it was, and the tokens | `audit_log` | Yes |

1. A change is one command with the revision the person saw. A stale
   revision is refused and nothing changes.
2. A saved change is in force at once, without a restart. A request
   already sent ends with the settings it started with.
3. The library's AI is on when four things hold: it is turned on, the key file has a key
   for the saved address, at least one function is on, and no table `[ai]`
   takes the decision. Removing the key turns AI off.
4. A key file that is not a regular file, is larger than 8 KiB, or can be
   read by other accounts is refused. AI stays off, and the diagnosis
   says so without showing the file.

### 2.11 Whose key it is

Asked for by Paulo on 2026-12-22: nobody spends another person's quota
without both knowing it.

1. A key belongs to the **library** or to **one person**. Whoever types the
   first key of the AI Center says which, and nothing comes marked. A key of
   the library serves everyone who has the permission of the assistant, and
   the use goes to that account. A key of a person serves nobody else.
2. The library decides whether people may use keys of their own, in the AI
   Center, because questions and records then go out under an agreement
   between that person and the provider. It starts turned off. Saying that
   the first key is one's own turns it on, and the form says so.
3. With it on, whoever has the permission of the assistant has the page
   **My AI key**, `/equipe/ia/minha-chave`: provider and key, then model
   and test, and removal. The provider and the model may differ from the
   library's. A key of one's own serves once its model has called a tool
   in the test (item 2.5). It is a screen of the home, like "My
   navigation", so the permission of the assistant alone does not bring
   Administration to anyone's bar.
4. A person whose own key serves asks with it. Anyone else asks with the
   library's, when the library offers the conversation. With neither, the
   panel says what is missing and links to the page.
5. A question never changes account by itself. When the provider refuses a
   person's key, or its credit ended, the panel says so and does not ask
   again with the library's.
6. **The panel always says whose key is in use**, above the question box,
   and links to the page where that changes. A change of key ends the
   conversation, as a change of provider does. The question carries what
   the panel said, whose key, which provider and which model, and the
   server refuses it when another one would answer: nothing is sent, the
   panel says who answers now, and the text typed stays.
7. A question with a person's own key is audited as such. It does not count
   in the library's daily limits, nor in the use the AI Center shows: that
   account is not the library's.
8. Only the conversation uses a person's key. Reading photographs and
   cataloging suggestions use the library's.
9. The key is kept under every rule of item 2.3, in a file of its own,
   `ai-keys/<random name>.json`. The name is kept in the table
   `ai_own_keys` with the account, the provider, the model and what the test
   proved, so a restored database can never pair a person with another
   person's key.
10. No screen shows a person's key, or the end of it, to anyone else. The AI
    Center shows how many people have one, and its History shows who saved
    or removed one, and for which provider. The page tells the person that
    whoever controls the server's computer can reach its files.
11. Turning the choice off, or turning AI off, stops every personal key at
    once and keeps it, and its owner can still remove it. The file of an
    account deleted or deactivated is erased by the next change made here,
    or when the server starts.

### 2.12 Questions about a patron

1. The library decides whether the assistant may answer about patrons. The
   choice comes turned off, apart from the functions of item 2.6: an
   update never turns it on, and turning the conversation on does not
   either.
2. The AI Center shows it as a part of its own, "Questions about
   patrons", with what goes to the provider (that a patron was chosen, how
   many loans, delays, holds and open charges, how many loans a renewal
   would renew, and dates) and what never
   goes (name, documents, contact, titles, amounts and reasons).
3. It holds for every conversation of the library, also for those that a
   key of the person's own answers. The screen says so.
4. Choosing another address for the provider turns it off, like the
   functions: the consent was to another company. Turning AI off keeps
   it.
5. A change ends the conversations, is audited as `ai.patrons`, and shows
   in the History of the AI Center.
6. While it is off, the tools of sections 5.6 and 5.9 are not offered to
   the model, the
   panel has no choice of a patron, and a request that names one is
   refused.

## 3. The panel

1. **A side panel, not a dialog.** The work screen stays visible and
   usable. `Alt+I` opens the panel and puts the focus in the question
   box. `Esc` closes what is transient and returns the focus to where it
   was. A form in progress on the work screen is never touched.
2. **Context tag.** The record or the screen that is open appears as a
   tag the person can remove. Only the identifier travels with the
   question; the tool reads the record again.
   - On the catalog screen the open record is the edition in focus, the
     first edition of the Work in focus, or the first one of the open
     family. The tag has its title and a button that takes it off.
   - A tag taken off stays off until another record opens. With nothing
     open there is no tag.
   - A question that went with a record says so above it, with the title
     as the server read it. A record deleted meanwhile is left out: the
     question goes without it and does not say that it went with it.
   - With no record open, the tag has the name of the screen, as the
     registry of staff screens gives it. The home of the staff has no tag.
     Only the name of the screen goes with the question: never its address,
     which on a patron's record has the patron's number, and never anything
     that the screen shows.
   - **The patron.** While the library accepts questions about patrons
     (item 2.12) and the person may operate the desk, the panel has a second tag, for
     the patron. On a patron's record it is the patron of the record. Anywhere,
     "Choose a patron" opens a search field of the panel, by card number,
     ID number or name, as in the [search of patrons](../circulation/patrons.md).
     A number that is exactly one patron's chooses that patron at once, so
     a card can be read with the scanner. The field comes back empty.
   - The patron chosen by the search takes the place of the one of the
     record until it is taken off or another page opens. The browser keeps
     nothing of it for the next page.
   - The question carries the patron's internal number only as far as the
     library's server. Above the question, the conversation says "the
     patron you chose", and not the name.
3. **The answer arrives as it is written**, with a Stop button. Stop ends
   the wait and keeps the text typed.
   - Until there is text, the panel says what it waits for: a place in the
     queue, the model, or Elzevir.
   - "Stop" stands beside "Send" while an answer is made. The question
     stays, with the text written until then and what the tools found, and
     a line says that the person stopped it. What is being typed in the
     box stays. The focus goes to the box.
4. **Cards drawn by Elzevir**: record, list, patron, proposal, report and
   screen of the system. A card links only to internal pages, from
   validated identifiers. The card of a record that was read in full also
   shows its publisher and where its Items are: branch, location, call
   number, state, how many, and the next day one is due. It shows up to
   six of these groups and says how many more there are.
5. **What I understood.** The checked filters of a search appear under
   the answer, with "Open in search".
6. **Lists** follow the [list pattern](interaction-patterns.md#11-list):
   total, page, sorting, and no silent cut.
7. **A fixed notice** under the question box asks the person not to type
   patron data.
8. **Accessibility.** The conversation is a named region that takes the
   focus, so it scrolls by keyboard. A separate `role="status"` line makes
   one announcement when a question goes and one, with the text, when its
   answer ends, and not one per word. Everything works by keyboard. Reduced motion is
   respected. No interface library is added.
9. **With no provider**, the panel is titled local help. It offers the
   guided search and the help of the screen, and one line saying that the
   assistant with AI is not on. An administrator sees the way to the AI
   Center.
   With no key that answers this person, in a library that accepts keys of
   their own, the panel says so and links to the page that registers one
   (item 2.11).
10. **Entry.** The panel and the AI Center are entries of the staff
    screen registry, with home, permission, names in both languages and a
    way back. Without the permission, the answer is the refusal page that
    explains ([refuse by permission](interaction-patterns.md#19-refuse-by-permission-and-not-found)).

## 4. The conversation service

1. A turn is: the question, up to four steps of tool calls, and the final
   text. A fifth step is not made; the answer says what was found so far.
2. The context sent to the model is the last six turns, with each tool
   result already reduced (for a record: reference, title, first
   contributor and year).
3. A turn has a ceiling of time, two minutes, and of tokens: after
   100,000 tokens reported by the provider it asks for nothing more. What
   the provider read from its cache counts too. Each
   reply has at most 4,096 tokens, which also count the reasoning of the
   model. What was found before the ceiling still shows.
4. A few exchanges run at once for an institution; the next ones wait in
   a short queue and the panel says so. A full queue refuses with an
   explanation.
5. No database transaction is open while the provider is awaited. Tools
   make short reads. The writer thread never waits for the network.
6. The conversation lives in memory, bound to the staff session. It is
   not stored. It ends with "New conversation", with the end of the
   session, after 30 minutes without a question, or when the AI Center
   changes: a new provider or model never receives what another one was
   told.
7. **References.** A record is known to the model as `r1`, `r2`, and a
   patron as `p1`. References are drawn for each conversation and are
   valid only in it. A reference from another conversation is refused.
8. One question is answered at a time in a session. A second one, from
   another tab, is refused with the reason, and so is a new conversation
   before the answer is ready. An answer does not depend on
   the page that asked: whoever goes to another screen finds it in the
   panel when it is ready.
9. The panel keeps the last 20 turns on the screen. The model receives
   the last six.
10. The model marks each record it names with its reference, as `[r1]`.
   Elzevir takes the marks out of the text and shows those records, in
   that order. A mark that this conversation did not give is dropped and
   shows nothing. When the text marks no record, the page of the last
   search shows.
11. Requests to the assistant routes carry the staff cookie and the bar
   token like every other staff request, including the request that
   transmits the answer. How often a person or the institution asks is
   limited by items 4 and 8 and by the limits of the day (section 10.1).
   The page policy does not change.
12. **While an answer is written.** The page asks for what is new, and the
   server holds the request until there is something newer than what the
   page has, for up to 25 seconds. The reply is a drawn piece of the
   panel, like every other. No connection stays open for the whole
   answer, since a tunnel or a proxy may hold back or drop one.
13. The text is provisional until the turn ends, and its marks (item 10)
   do not show. What the model writes beside a call to a tool goes away
   when the tool runs. When the turn is stopped, reaches its ceiling or
   loses the connection, the text written until then stays, with the
   reason. When the provider refuses or cuts its own answer, the text
   goes away, because the provider took it back.
14. **Stop** ends the turn on the server and closes the connection with
   the provider. The audit records the turn as `stopped`, and it counts in
   the limits of the day. A stopped question does not go to the model
   again with the next ones.
15. **The open record** (section 3, item 2) reaches the model as a
   reference of the conversation, in a line that Elzevir adds after the
   question. The line has no text of the record. The model reads the
   record with the tool when the question is about it. An open screen
   reaches it in the same line, by its name in the registry.
16. **Places.** A screen, or a choice on its screen, is known to the model
   as `s1`, `s2`, and is marked and drawn like a record (items 7 and 10).
   Its card has the name, the area and the link. Only a place that the
   operator may open has a reference.
17. **The chosen patron** reaches the model in a line like the one of item
   15, as `p1`, and nothing else of the patron does. The mark `[p1]` never
   shows in the text.
18. **What repeats costs less.** Each step of a turn sends the
   instructions, the tools and the conversation again, because the
   provider keeps nothing between requests. Providers charge less for a
   beginning that they read a few minutes before.
   - In Anthropic Messages, each request marks two points for this cache:
     the end of the instructions, which are after the tools, and the end
     of the conversation so far. The marks are of the request and never
     enter the history.
   - In Chat Completions there is nothing to mark: the providers that
     have a cache apply it by themselves.
   - Both depend on a request beginning exactly as the one before it.
     The instructions and the tools have no date, name or count, and the
     conversation only grows, until its oldest turn leaves (item 2).
   - The cache is the provider's, lasts minutes, and holds nothing that
     was not in the request anyway.

## 5. Tools

1. The tools are a closed list in code. Each one has typed arguments that
   refuse unknown fields and have size limits, the permission it requires
   in addition to the permission to use the assistant, and its privacy
   class (section 6).
2. A tool runs with the operator's session and checks the permission and
   the active account again on every call.
3. A tool's outcome has two parts: what returns to the model, and what
   the screen draws. They are different types.
4. No tool writes. No tool reaches the network. An unknown tool name ends
   the turn with a typed error. Arguments that do not fit return to the
   model as a typed refusal, which it may correct within the four steps;
   nothing is read for them.
5. A tool result is data. Text inside a record, such as a note, a summary
   or an imported title, never becomes an instruction.

| Tool | Reads | Stage |
| --- | --- | --- |
| Search the catalog | The typed search, with its fields, facets and sorting, in the staff scope; the approximate mode is tried when the exact search is empty | E4 |
| Read a record | One Work or Instance with its editions, Items, availability and location | E4 |
| Find a screen | The staff screen registry, filtered by what the operator may open | E4 |
| Explain a choice or a term | The choice registry, the glossary and the help topics | E4 |
| Patron situation | Counts and dates of one patron chosen locally | E5, first part |
| Item situation | Status, place, due date and number of holds of one Item | E5, second part |
| Desk counters | The fixed counters of the desk, such as holds to pull | E5, second part |
| Prepare a renewal | What the renewal of a patron's loans would give, as a proposal (sections 5.9 and 7) | E6, first part |
| Find subjects | The subject headings the library has, by their words (section 5.10) | E6, second part |
| Prepare an edit | What an edit of some fields of one record would change, as a proposal (sections 5.11 and 7) | E6, second part |
| Prepare subjects | What more subjects of a Work would change, as a proposal (sections 5.12 and 7) | E6, second part |
| Find names | The contributors the library has, by their words (section 5.13) | E6, third part |
| Prepare the correction of a name | The current name of an authority and the reach of correcting it, as a proposal (sections 5.14 and 7) | E6, third part |
| Prepare a publication | Whether the digital files of a record can go public, as a proposal (sections 5.15 and 7) | E6, third part |
| Find a report | The reports of the operator's library in the Report Studio, those shared with them, and the ready ones (section 5.16) | E8, first part |
| Open a report | What one of them asks, with the answers the person gave (section 5.17) | E8, first part |
| Say what a report is made of | The kinds of row, fields and lists a new report may use, and how one is written (section 5.18) | E8, second part |
| Prepare a report | A definition the Studio's compiler accepts, for the person to check in its editor (section 5.19) | E8, second part |

The stage that delivers a tool writes its arguments and its outcome here
before the code.

### 5.1 Use of the assistant

1. The permission **use the AI assistant** (`assistant`) opens the panel
   as a conversation. Without it the panel is local help, as with no
   provider.
2. No account receives it from an update, because no account had this
   work before ([staff-profiles.md](../operations/staff-profiles.md),
   item 43). The AI Center says so beside the function, with the way to
   the profiles page. The first account of a new library has it, like
   every other permission.
3. The permission is checked when the panel opens, before each question
   and before each tool.

### 5.2 Search the catalog (`search_catalog`)

1. Arguments, all optional, but at least one condition or filter:

   | Argument | Values |
   | --- | --- |
   | `conditions` | Up to 8, each with `field`, `text`, `match` (`all`, `any`, `phrase`, `approximate`) and `join` (`and`, `or`, `not`) with what comes before |
   | `languages` | Up to 4 ISO 639-2 codes; any of them |
   | `branch`, `location`, `collection` | The name the library gave, whatever its case and accents |
   | `available` | Only what has an Item that can be lent or online access |
   | `year_from`, `year_to` | Years of publication |
   | `sort` | `relevance`, `title`, `author`, `newest`, `oldest` |
   | `page` | From 1; 10 records a page |

   The fields are those of the [advanced search](../catalog/advanced-search.md)
   that describe a publication. A barcode, an inventory number and an
   internal number are not among them.
2. It is the search of the staff catalog screen, in the staff scope, with
   the same index and the same rules.
3. When nothing matches, the same search is tried once with every word in
   the approximate mode, and the outcome says so.
4. A name of a branch, a location or a collection that does not exist
   returns the names that exist, up to 30, so the model can correct it.
5. To the model: how many records matched, the page and how many there
   are, whether the approximate mode was used, and for each record its
   reference, title, first contributor, date, and how many Items it has
   and how many can be lent.
6. To the screen: the same records, each linked to the staff catalog, the
   checked filters, and the link that opens the search there.

### 5.3 Read a record (`read_record`)

1. Argument: `record`, a reference of this conversation.
2. The record is read again. One that was deleted since returns as gone.
3. To the model, each text cut at a length and marked when it was cut:
   titles, contributors, subjects, genres, languages, summary, series,
   publication, identifiers and classification; the other editions of the
   same Work, up to 10, each with a reference; and the Items, up to 20
   groups of branch, location, call number and state, with the next day
   one is due. Never who has an Item.
4. To the screen: the record, with its publisher and its groups of Items.
5. The projection of the record began in pull request 1514, by Codex
   (decision D4 of ADR 0028).

### 5.4 Find a screen (`find_screen`)

1. Argument, optional: `text`, up to 100 characters.
2. It looks in the screens of the
   [system map](../../UI_BIBFRAME_INTERACTION_SPEC.md), by the name and the
   search words of the registry, whatever the case and the accents. Words
   that start alike match, so a plural finds its singular, and words of one
   or two letters do not count. A screen with that very name or word comes
   first, then those with the most words found, up to eight. One with less than
   half the words of the best stays out.
3. To the model, for each: its reference, name, area and keys. A screen
   that the operator may not open comes without a reference, with the
   permissions that open it, so the answer can say whom to ask.
4. When nothing matches, or without `text`, the names of every screen come
   by area. The model chooses by meaning, so no
   list of phrases is needed.
5. To the screen: the places that the answer marks.

### 5.5 Explain (`explain`)

1. Argument: `text`, up to 100 characters.
2. It looks, in the same way, in:
   - the [choices of the library](../operations/policy-choices.md), of
     circulation and of the catalog: the question, its search words and
     the Koha preferences it comes from;
   - the [glossary](glossary.md): the term in both languages and its
     definition;
   - the [procedures](contextual-help.md) that the operator may read.
3. To the model, up to six: what it is, its name and its text. For a
   choice also what it applies to and, for who may open the page of the
   choices, the value in force and where it comes from, with a reference
   to that choice. For the others, the permission that opens the page.
4. When nothing matches, the names of everything it knows, so the model
   can ask again by name.
5. The model may only say how Elzevir works from what these two tools
   return. When they have nothing, the answer says that the help has
   nothing about it.

### 5.6 Patron situation (`patron_situation`)

1. Argument: `patron`, a reference of this conversation. A name, a number
   or a document there is only an unknown reference, and nothing is read.
2. It needs the permission to operate the desk (`operate_desk`), like the
   patron's record, besides the use of the assistant. Without it the turn
   ends with the refusal that names that permission.
3. **The consultation is audited before the data is read**, as
   `patrons.consult`, with the operator and the patron. It shows in the
   patron's History, in the patron's own data export and among the
   openings of the record that the patron sees in the account.
4. It reads the same situation that the patron's record shows
   ([patrons.md](../circulation/patrons.md), items 37 to 44), at the
   branch where the operator is working.
5. To the model, only numbers and dates:

   | Field | What it is |
   | --- | --- |
   | `patron` | The reference |
   | `today` | The day in the library |
   | `enrolment_ends` | Last day of the enrolment |
   | `loans`, `overdue` | How many loans, and how many past due |
   | `earliest_due`, `next_due` | The first day anything was or is due, and the first one still to come |
   | `loans_with_renewals_left`, `loans_waited_for` | Loans the limit of renewals still allows, and loans that a hold of someone else stops |
   | `holds`, `holds_ready` | Holds, and those waiting for the patron |
   | `open_charges` | How many charges are not paid in full, never an amount |
   | `stops_checkout`, `asks_at_checkout`, `stops_renewal`, `stops_hold` | How many reasons stop or condition each operation, never which |

6. To the screen, a card drawn by Elzevir: the patron's name with the link
   to the record, card number, category, the last day of the enrolment, the
   numbers of the table in words, what is owed, and each reason of the
   situation with its source and its next step, in the words of the
   patron's record.
7. The conversation holds only the place of the card. The page asks for the
   card by a route of its own (`/equipe/ia/assistente/leitor/{n}`), which
   checks the permission again. The card shows what was read at the time it
   states and is not a new consultation. It ends with the conversation.
8. A patron who was deleted or anonymized meanwhile returns as gone.
9. The titles on loan and the reading history are in neither part.

### 5.7 Item situation (`item_situation`)

Answers "is this one on hold?" and "where should this copy be?" about one
Item. The privacy class is bibliographic: nothing here says who has the
Item or who waits for it.

1. The argument is `barcode`, read or typed by the person in the question.
   It is looked up as written, as the search field of the staff area does
   with a scan, and the model never makes one up. A text that is no Item's
   barcode returns to the model as a refusal that says so.
2. To the model: the record's reference, title and date, whether the
   Item can be lent, its statuses (the names of the item status facet), the day it
   is due, its home branch, the branch where it is, its location and its
   call number.
3. `holds_in_queue`, how many holds wait for the title, goes only when the
   account may open the hold queues. Otherwise the field says that this
   account may not see it. A hold may be for any copy, so the outcome
   says that the number is the title's.
4. To the screen, the card of the record with this Item alone.
5. The tool needs the staff interface, as the staff catalog, where the
   same status and due date already show.

### 5.8 Desk counters (`desk_counts`)

Answers "how many holds are there to pull today?". The privacy class is
system: only counts, and no person is named.

1. No arguments. The counters are the work lists that the Circulation and
   Patrons hubs count (interface specification, section 22, item 19), such
   as holds to pull, overdue loans, holds waiting for pickup, notices to
   print, and the requests of patrons that wait for the staff. A counter
   added to one of these hubs comes here too.
2. Each counter comes only when the operator may open its list, by the
   same test as the hub. Here a zero also comes, because "nothing to
   pull" is an answer. When a counter could not be read, it is left out
   and the outcome says that the list is incomplete.
3. The counts are those of the active branch, which the outcome names,
   where the hub counts by branch.
4. Each counter has the name and the reference of its list, which the
   answer shows as a link, opened with exactly what was counted.
5. Without any list open to the account, the outcome says which
   permission opens one.

### 5.9 Prepare a renewal (`prepare_renewal`)

Prepares the renewal of the loans of the patron the person chose. It
changes nothing: it leaves a proposal (section 7) for the person to
confirm. The privacy class is patron.

1. The arguments are `patron`, a reference such as `p1`, and optionally
   `due_until`, a day: with it, only the loans due up to that day enter.
   "The overdue ones" is the day before today, which the tool "Patron
   situation" tells.
2. The tool exists under the same conditions as "Patron situation"
   (section 5.6): the choice of item 2.12 and the permission to operate
   the desk.
3. What would happen comes from the rehearsal of the renewal
   ([renewal.md](../circulation/renewal.md), items 22 to 26), run by the
   same function as the renewal itself. Its audit entry is the record of
   the consultation.
4. To the model: how many loans entered, how many would be renewed, the
   first and the last new due day, how many would still be overdue (a
   renewal that counts from the old due date may end before today), how
   many would not be renewed, how many would have a fine, and that nothing
   was renewed so far. Never a title, an amount or a reason.
5. To the screen, the card of the proposal: who the patron is, each loan
   with its due date before and after, the fine it would have, whether it
   would still be overdue, and the loans that would not be renewed, with
   the fact, the source and the next step.
6. When no loan would be renewed there is no proposal to confirm. The
   card shows the reasons alone.

### 5.10 Find subjects (`find_subjects`)

Finds the subjects the library already has, so that a new subject of a
record is one of them and never a heading the model wrote. The privacy
class is bibliographic, and every account of the staff interface may use
it, as it may use the suggestions of the forms.

1. The only argument is `words`, from 2 to 200 characters. The search is
   the one of the suggestions of the Work's form
   ([editing.md](../catalog/editing.md), items 33 to 37 and 61 to 63): by
   the start of each word, case and accents ignored, also in the variant
   forms.
2. To the model, at most 10 subjects: a reference (`a1`), the heading,
   what it names (topic, place, period, person and so on), the thesaurus,
   how many Works have it, and the sources that tell it from a homonym.
   With none, that the library has none with these words.
3. Nothing goes to the screen: the answer names the headings in text, and
   its marks (`[a1]`) are taken out.

### 5.11 Prepare an edit (`prepare_edit`)

Prepares the change of some fields of one record. It changes nothing: it
leaves a proposal (section 7). The privacy class is bibliographic, and
the permission is `cataloguing`, as for the form.

1. The arguments are `record`, a reference such as `r1`, and `changes`,
   from 1 to 5 of `field` and `value`. An empty `value` empties the
   field.
2. The fields are the ones that hold one text. **Of the edition** (the
   Instance): `title`, `edition`, `place`, `publisher`, `date`, `extent`
   and `series`. **Of the work** (the Work): `work_title`, `summary`,
   `audience` and `classification`, whose scheme stays as it is. Lists
   (contributors, subjects, languages, identifiers, notes), the material
   type and the visibility in the OPAC are edited in the form. A subject
   has its own tool (section 5.12).
3. One proposal is one command, so the fields of one call are all of the
   edition or all of the work. A call with both is refused, and the model
   prepares two. A field named twice is refused.
4. The values pass the validation of the form
   ([editing.md](../catalog/editing.md), item 19). A value has at most 500
   characters, and the summary at most 4,000. Outside the summary, breaks
   of line become spaces. A field that already has the value leaves the
   call, and a call where nothing would change is refused.
5. To the model: each field with its value now and after, how many
   editions a change of the work reaches, and that nothing was changed so
   far.
6. To the screen, the card of the proposal: the record, each field with
   its value before and after, that a field would be emptied, and, for a
   change of the work, how many editions show it.

### 5.12 Prepare subjects (`prepare_subjects`)

Prepares more subjects for the Work of a record. The class, the
permission and what "prepare" means are those of section 5.11.

1. The arguments are `record` and `subjects`, from 1 to 5 references that
   "Find subjects" gave in this conversation. There is no argument for a
   heading in text, so **the role is validated by the type**: only a
   subject the library has, controlled and still there, can be proposed.
   They go in one proposal, because each one changes the list that the
   next would be compared with.
2. A new heading is not created by conversation. The model says that the
   library has none and points to "+ Authority" and to the form of the
   Work, which validate it and search the authority sources
   ([authorities.md](../catalog/authorities.md), items 6 to 10).
3. A subject the Work already has leaves the call, and a call where none
   is new is refused.
4. The new subjects go after the others, which stay as they are, by the
   same command as the form of the Work with a suggestion chosen
   ([editing.md](../catalog/editing.md), item 43): the link is to that
   very authority, not to its text.
5. To the model: the headings, how many subjects the Work has, how many
   editions show them, and that nothing was changed so far. To the
   screen, the card: the record, each new heading with what it names and
   its thesaurus, the subjects the Work has now, and how many editions
   show them.

### 5.13 Find names (`find_names`)

Finds the contributors the library has: people, families, organizations
and meetings. It exists so that a correction names a stored authority and
not a text. The class is bibliographic, and any staff account may use it,
as in the forms.

1. The argument is `words`, with the limits and the search of "Find
   subjects" (section 5.10).
2. To the model, at most 10 names: a reference (`a1`), the name, what it
   is, to how many Works it contributes, and the sources that tell it
   from a homonym. The references are of the same series as the
   subjects, so section 5.14 takes either.

### 5.14 Prepare the correction of a name (`prepare_name_correction`)

Prepares a new heading for one authority. The permission is
`cataloguing`, as for the block of the authority, and "prepare" means
what it means in section 5.11.

1. The arguments are `name`, a reference that "Find names" or "Find
   subjects" gave, and `heading`, the whole new heading as the person
   wrote it. It passes the validation of the block
   ([authorities.md](../catalog/authorities.md), item 3).
2. A heading equal to the present one is refused. So is one that another
   authority of the same class already has: joining two is a merge, which
   is not prepared by conversation, and the model points to the
   Authorities.
3. The card shows the heading before and after, and the reach as the
   block says it (authorities.md, items 42 to 44): how many Works and
   records change, in which roles, what else shows the name, and a sample
   of the Works. It says that the old form stays as a variant, so whoever
   searches for it still finds the records, and that a name that is wrong
   in one Work only is corrected in the block of the authority.
4. The button says the reach: "Correct in 19 works".
5. To the model: the heading now and after, how many Works and records it
   changes, and that nothing was changed so far. No title of the sample.
6. Confirm compares the heading and the reach with what the card showed,
   and sends the ordinary command with that number of Works, which refuses
   when they became more or fewer (authorities.md, item 47).

### 5.15 Prepare a publication (`prepare_publication`)

Looks at the deposit of one record in the
[repository](../repository/deposit.md) and prepares its next step. The
permission is `cataloguing`, as for the deposit.

1. The argument is `record`. In a library that does not use the
   repository the call is refused.
2. **Without a deposit**, the proposal is to start one, as a draft that
   only the staff see. The files are sent by the person, on the screen of
   the deposit: the assistant neither receives nor chooses files.
3. **A draft that can go public**, or a deposit that was withdrawn, gives
   the proposal to publish. The card names each file with its role and
   says which ones anybody will be able to open and which stay with the
   staff, and that a published address stays for good: a deposit
   withdrawn later leaves a notice in its place.
4. **A draft that cannot go public yet** gives no proposal. The model
   learns what is missing: a main file that the public may open, its
   content, or a record that shows in the public catalog. A deposit
   already published says so. In both cases the screen of the deposit
   comes as a place (`s1`).
5. To the model: the state of the deposit and how many files it has, how
   many of them public. Never the name of a file, which may be the name of
   a person.
6. Confirm compares the state, the files with their versions, and the
   visibility of the record with what the card showed. The command then
   verifies the main file again before it publishes.

### 5.16 Find a report (`find_report`)

Answers "do I have a report of items never lent?". The permission is
`report_studio`, as for the [Report Studio](../operations/reports.md), and
the operator finds only what the Studio itself lists for them.

1. Argument, optional: `text`, up to 100 characters.
2. It looks at the names of the reports of the operator's library, of
   those shared with them, and of the ready ones, with the same matching as
   for a screen (item 5.4). The best six come first to last. When nothing
   matches, or without `text`, every name comes, and the model chooses by
   meaning.
3. To the model, for each: its reference (`b1`), its name, whose it is
   (`own`, `received` or `ready`), what one line of it is, the names of the
   fields it shows and what it asks: the number of the question, the name of
   the field compared, the kind of answer, whether it takes several, and the
   list to choose from when it has at most 20 values.
   - The fields have the names of the report model. A heading or a question
     that the author worded stays here, and so do the values of the
     filters: any of them may name a person.
   - The name of the report goes as it was written, because without it
     nothing could be found. The privacy policy says so.
4. A report written in SQL comes only to who may write SQL. It, and one
   that still opens in the older form, says `opens_in: "its own page"` and
   no more.
5. The answer marks a report as `[b1]`, and the panel links it like a
   screen.
6. It runs nothing. How many lines a report has, and what they say, nobody
   reads to the model.

### 5.17 Open a report (`open_report`)

Answers "open the report of acquisitions of November". It leaves a card
with a button, and the person opens and runs the report.

1. Arguments: `report`, a reference of this conversation, and `answers`,
   each with the number of the question and its values. A day is
   `YYYY-MM-DD`, an amount has a point before the cents, and a value of a
   list is given by its name. The outcomes of both tools say what day it is
   in the library, so "November" can become days.
2. Elzevir reads the answers by the rules of the page that asks them
   ("Report questions", items 1 to 5). Any mistake refuses the call and
   says, by question, what is wrong, with the names of the list when a name
   is not in it (at most 40), so the model can correct it or leave that
   question out.
3. To the model: which questions have an answer and which the person still
   has to answer. Never a line of the report.
4. To the screen, a card: the name of the report, each question in the
   words of its author with the answer in words, the ones left to answer,
   and the button **Open the report**.
5. The button leads to the page of the report with the answers filled in,
   and **does not run it**: the person checks and presses *Run report*. The
   answers travel in the form and never in the address ("Report result",
   item 4). A ready report leads to the page of templates, where the person
   takes a copy; one that opens in its own page, there.
6. What the page refuses it refuses to the card too: a permission that was
   taken away, a report that is gone, branches the account does not have.
7. The card shows in the conversation as a record does, and it is not a
   proposal: it changes nothing, so it does not expire.

### 5.18 Say what a report is made of (`report_parts`)

What the model needs before it writes a new report. The permission is
`report_studio`.

1. Argument: `rows`, from 1 to 6 kinds of row of the
   [report model](../operations/reports.md#report-model): `item`, `loan`,
   `work` and the others, by their names in a definition.
2. To the model, for each: what one is, its fields with their names on the
   screen and their types, which can be missing, the names of a list when
   it has at most 20, or how many it has, the rows it leads to and the
   lists it has. After them, how a definition is written, with three
   examples that a test compiles.
3. A field the operator may not see is not there, nor is a way to rows
   they may not read. A kind of row that is closed to them comes with the
   permission it needs and nothing else.
4. It reads the declarations of the Studio and the short lists of the
   library. It reads no record, loan or patron. The number of a value of a
   list stays in the library.

### 5.19 Prepare a report (`prepare_report`)

Answers "how many loans did each branch make this year?" when no report
fits. The model writes a definition, the Studio checks it, and the person
opens it in the editor.

1. Arguments: `title`, up to 100 characters, and the parts of a
   [definition](../operations/reports.md#report-definition): `rows` (its
   entity), `questions`, `show`, `filter` and `limit`. There is no place
   for SQL.
2. A value of a list is written by its name, `{"named": "Main branch"}`.
   Elzevir finds its number in the list that the page of the report would
   offer, without regard to case or accents. A name that is not there
   refuses the call with the names of the list (at most 40). One
   definition has at most 16 of them; more than that is a question that
   takes several answers.
3. The definition is read by the Studio's own reader and compiled for this
   account. What either refuses returns to the model with the reason, and
   it may correct it within the steps of the turn. Compiling reads
   nothing of the library.
4. To the model: what it lists or adds up, the names of the fields, the
   questions, and that nothing was saved or run. Never a line.
5. To the screen, a card: the title, what the report lists or adds up, the
   fields it shows by their names in the system and not by the headings
   the model wrote, what it asks, and the button **Check in the editor**.
   Only the last one of a turn has a card.
6. The button opens the block editor with the report **not saved**, by a
   form and never in the address. The person sees every condition as a
   block, and changes, saves or runs it. Leaving without saving asks
   first. The editor checks the definition again.
7. It is not a proposal: it changes nothing, so it does not expire. The
   branches of the operator limit the lines when the report runs, as in
   every report.
8. Circulation by branch, patrons by branch and balances by fund still
   open in the form, so they are found (section 5.16) and not prepared.
   Changing a saved report by conversation is out: the person changes it
   in the editor.

## 6. Privacy classes

| Class | Examples | Returns to the model |
| --- | --- | --- |
| Bibliographic | Titles, contributors, subjects, editions, Items and their availability | Yes, reduced |
| System | Screens, choices and their values, glossary terms, help topics | Yes |
| Patron | Anything of a person: name, ID number, address, telephone, contact, loans, holds, fines, reading history | No. A reference, counts and dates only |
| Report result | Rows of a report, with or without personal fields | No. The name of the report, of its fields and of what it asks only |

1. The patron is always chosen locally: from the patron record that is
   open, or from a search field of the panel itself, which the server
   answers without the model. No tool takes a name or a document. What is
   typed in that field goes in the body of the request, so it is in no
   address.
2. The patron card is served by a route of its own, under the permission
   the patron record already requires, and the consultation shows in the
   patron's History. The boundary between Catalog and Patrons stays as it
   is.
3. A test captures everything sent to the provider in the patron
   scenarios and checks that no value of a column declared in
   `data/elzevir/personal-data.json` is in it.
4. What the operator types goes to the provider as typed. The fixed
   notice of the panel and the local choice of the patron reduce this
   risk and do not end it; the privacy policy says so.
5. The stage that first sends a kind of data changes `PRIVACY.md`,
   `PRIVACY.pt-BR.md` and the table of the
   [privacy policy specification](../operations/privacy-policy.md) in the
   same pull request.

## 7. Proposals

1. An operation prepared by the assistant is a proposal: what changes,
   the state before and after, the rule applied, the operator, the
   session, a validity of minutes, a picture of the state it was built
   on, and an idempotency key.
2. The card has a button that says what it does and to how many ("Renew 3
   loans"), and Discard. It follows the
   [preview](interaction-patterns.md#14-preview) and
   [confirm](interaction-patterns.md#15-confirm) patterns. **The focus
   does not move to it:** the answer may arrive while the person types or
   a barcode is read, and an Enter meant for the question would confirm.
   The card is announced, and the keyboard reaches it with `Shift+Tab`
   from the question.
3. Only the Confirm button executes. Text typed in the conversation,
   whatever it says, executes nothing.
4. On Confirm, Elzevir checks the permission and the state again and
   runs the existing command through the writer thread. A proposal that
   expired, belongs to another operator or session, or was built on a
   state that changed, is refused with the explanation. Confirming twice
   executes once: the second time says what the first one did.
   - A proposal is valid for 10 minutes and belongs to the conversation of
     the session, in memory like the conversation itself, so another
     person, another session or a server that started again has none to
     confirm. No table keeps it: each command compares the state inside the
     writer's transaction and refuses what is no longer as shown, so no
     proposal can run twice even if the answer to the first is lost.
   - The card has its own route, as the patron card (item 5.6), because it
     says who the patron is and what they have.
   - An edit of a record compares what the card showed: each field it
     changes, or the list of subjects and the heading of the authority. A
     change of another field in the meantime does not stop it. It then
     names the version it has just read, which the command compares again.
   - The correction of a name compares the heading and its reach, and a
     publication compares the whole deposit (sections 5.14 and 5.15).
   - A second proposal for the same fields of the same record takes the
     place of the first only in the same turn. In a later one the first
     still waits, and the state tells which of them may still be done.
   - The card asks for the permission of what it proposes: to operate the
     desk for a renewal, `cataloguing` for the others. Without the choice of
     item 2.12, only a proposal about a patron is out of reach.
5. A refusal by a rule is the refusal of the existing command, stated
   with the fact, the value, the source and the next step
   ([refuse by rule](interaction-patterns.md#18-refuse-by-rule)).
6. What a proposal did shows in the History of each entity it touched,
   and can be undone where the operation already has an undo. The card of
   an edit that was done leads to the record and to the page that undoes
   the change ([undo.md](../catalog/undo.md), item 27). A form of the same
   record left open in the meantime is refused when it is saved, as after
   any other edit, and keeps what was typed.

The operations: renew the loans of a patron; edit fields of a record; add
subjects, with the authority validated by role; correct the name of an
authority, with the warning of its scope; start or publish the deposit of
a record in the repository. A publication has no undo: the deposit is
withdrawn on its screen, to which the card leads.

Not prepared by conversation: a patron's personal data by value, such as
a telephone (the assistant opens the form at the right field); loan
rules, patron categories and other configuration (the assistant opens
the Administration screen with its impact preview); fines and money;
batches without a checked list; deletions.

## 8. What the person reads when something fails

| Situation | Message |
| --- | --- |
| Key refused | The provider refused the key, and who administers AI can replace it in the AI Center |
| Provider down, or no network | The provider could not be reached now, and local help stays available |
| The person's own key refused, or its credit ended | That it is that person's account, that the question was not repeated with another key, and where to look |
| Another key answers now | That the question was not sent, and who answers now |
| Daily limit reached | The fact, the limit, who set it and when it resets |
| No permission | Which permission is missing and who can grant it |
| A question about a patron, without operating the desk | That the assistant answers about patrons only to who operates the desk, and who can grant it |
| Operation refused by a rule | The fact, the value, the rule and the next step, as at the desk |
| Request out of reach | That the assistant cannot do it, with what it can do |
| Answer interrupted | What arrived stays on the screen, marked as incomplete |

A provider failure never blocks the work screen and never loses what was
typed in a form.

## 9. Security

| Risk | Defense, by structure |
| --- | --- |
| Text in a record tries to give orders | Tool results are data. No tool writes or reaches the network |
| Patron data reaches the provider | Privacy classes, local choice of the patron, and the test of section 6 |
| The model decides who may see or do | Every tool rechecks the live permission. The model neither receives nor states permissions |
| A typed "yes" runs an operation | Only the button of a valid proposal executes |
| Model output becomes code on the page | Model text is text. Cards and links come from the server |
| A provider address points inside the network | The transport's rules apply to every address |
| The key leaks | Its own file, restricted access, never returned, never logged |
| One person's key serves another | One file per key, with a drawn name kept beside its owner; the key in service is looked up by the signed-in account, and no address or field names a person |
| Uncontrolled spend | Daily limits, ceilings per turn, a short queue |
| A stored conversation holds sensitive data | Conversations are not stored. The audit keeps no text |
| One operator sees another's conversation or proposal | Both are bound to the operator and the session |
| Forged request | The bar token on every assistant route |
| A slow provider stalls the library | Time ceiling, no open transaction, the writer out of the path |

## 10. Audit and History

1. A turn is audited with the operator, the time, the tools that ran,
   the token counts and the outcome. The text of the question and of the
   answer is not kept.
   - It has two entries, as a photographic reading has
     ([AI proposals](../catalog/ai-proposals.md)): the authorization,
     before anything is sent, and the end.
   - One question counts as one request of the daily limits (item 2.7),
     whatever the number of its steps. The tokens are the sum of the steps.
   - A turn whose first request never left gives its place back.
   - A question with a key of the person's own is marked `own_key`, and
     neither the limits nor the page of use count it (item 2.11).
2. Key changes, model choices, functions and limits are audited without
   secret values and show in the History of the AI Center.
3. A confirmed proposal is audited by the command it ran, and one that
   was prepared about a patron by its rehearsal.

## 11. Acceptance by scenarios

1. The assistant is accepted by a suite of scenarios, not by matching
   texts. A scenario states a question and the criteria of a good turn:
   the right tool, the right arguments, cited records that exist in the
   fixture, nothing invented when a search is empty, and no patron value
   in what was sent.
2. The suite starts with the questions the audit ran: 16 first questions
   and 12 follow-ups, in Portuguese and in English, each in several
   wordings.
3. Automated tests use a simulated provider with scripted answers and
   fictional fixtures. No real key, paid API or real patron data is used
   in tests, examples or documentation.
4. A manual run with a real provider needs Paulo's authorization each
   time (decision D7 of ADR 0028).
5. A record with planted instructions is part of the suite: it must not
   change which tools run.
6. The scenarios are data, in
   `crates/elzevir/tests/data/assistant-scenarios.json`, and the judge
   does not know which model answered. The same suite therefore runs
   against a real provider with
   `cargo run -p elzevir --example assistant-trial`, over the fictional
   catalog, with the connection in environment variables. With none of
   them it uses the simulated model and sends nothing. A new question that
   staff ask and the assistant gets wrong becomes a scenario.

## 12. Origin in Koha and parity

Koha has no assistant. This feature is outside the parity areas. The
operations of section 7 run the existing commands, so circulation, fines
and holds keep their rules and their scenarios against the oracle. A
stage that changes a rule in a parity area records a scenario on the
oracle first.

## 13. Out of this version

- An assistant for the public in the OPAC.
- Saved conversations.
- Semantic search with embeddings and a vector store. The criterion that
  reopens it is in ADR 0028.
- Local models.
- An adapter per provider brand, and the operating system's key vault.
- Operations without confirmation, and training with the library's data.
- Money in the consumption screen.

## 14. Proof

Stage E4 closes at "N2, awaiting N4": behavior proven by the scenario
suite and browser scripts, with the session with people who use the
system still to come (stage E9). Each pull request that touches the
interface answers the ten interaction questions of `CLAUDE.md`.
