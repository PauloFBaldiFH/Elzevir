# Handoff: lane 35, wave 4 OPAC (W4-10, W4-09, W4-11, W4-13, W4-12)

- **Goal:** `W4-10` part 1: the language of the request and the record memory by language, without a screen. Done when `crates/elzevir/tests/visitor_language.rs` and the checks of `CLAUDE.md` pass.
- **Done:** domain (`elzevir-domain/src/language.rs`), `I18n` as a cheap clone sharing the brand, one router for each language (`elzevir-web/src/opac_language.rs`), record memory by language, spec `docs/specs/opac/language.md`.
- **Next:** pass the proof and the checks, measure memory and start-up, delete this file, open the pull request. Then part 2 (the choice and the selector).
- **Decisions:** the handlers read `state.inner.i18n` in 800 places, so the language is chosen before them: the routes exist once for each language over the same shared state. The offered languages start as the library's own alone.
- **Dead ends:** none yet.
- **How to check:** `cargo nextest run -p elzevir-domain language`, `cargo nextest run -p elzevir --test visitor_language`.
