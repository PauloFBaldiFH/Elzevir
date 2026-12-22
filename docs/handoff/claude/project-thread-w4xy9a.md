# Handoff: AI assistant, stage E2, pull request 2 (events, listing, probe)

- **Goal:** `elzevir-ai` reads a dialogue's reply as it is written, lists
  the provider's models, probes connection and capabilities, and queues
  dialogues briefly (ADR 0028, stage E2, second and last pull request).
- **Done:** pull request 1 (#1546) is on `main`. See the branch history.
- **Next:** specification, `provider/events.rs`, queue in
  `provider/transport/dialogue.rs`, `transport/models.rs`,
  `transport/probe.rs`, tests, fuzz target `ai_events`, checks, delete this
  file, open the pull request ready.
- **Decisions:** events are reassembled into the whole reply, which goes
  through the same checks as before. A dialogue always asks for events and
  accepts a server that answers whole. Capture keeps its single slot and its
  busy refusal. `ChatDialect` holds the two spellings of the output limit.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-ai`,
  `cargo test -p elzevir --test ai_capture`.
