# Handoff: AI assistant, stage E2, pull request 1 (turns and tools)

- **Goal:** `elzevir-ai` holds a dialogue of turns with tool calls in both
  protocols (ADR 0028, stage E2, first of two pull requests). Done when a
  dialogue of three turns with two tool calls passes in both protocols
  against the simulated provider, bad replies are refused with a typed
  error, there is a fuzz target, and the capture tests pass unchanged.
- **Done:** see the branch history.
- **Next:** specification (`docs/specs/catalog/ai-provider-formats.md`,
  "Turns and tools"), failing tests, `provider/dialogue.rs` and
  `provider/tools.rs`, `HttpsProvider::converse`, fuzz target, checks,
  delete this file, open the pull request ready.
- **Decisions:** the assistant's message is replayed as received, because
  current Claude models and DeepSeek refuse an edited history. The dialogue
  owns instructions and tools so that they cannot change halfway. Forgetting
  old turns removes the reasoning blocks of Messages replies and keeps the
  reasoning of Chat Completions replies. `tool_choice` is left out (auto).
  Events, model listing, probe and queue are pull request 2.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-ai`,
  `cargo test -p elzevir --test ai_capture`,
  `cargo check --manifest-path fuzz/Cargo.toml --bin ai_dialogue`.
