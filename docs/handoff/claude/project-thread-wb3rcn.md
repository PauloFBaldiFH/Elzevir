# Handoff: W2-30, SIP2 "renew all" and the staff's restriction

- **Goal:** message `65` answered as Koha answers it, the staff's restriction in the screen message of `24` and `64`, N3. Then four slow lists, one pull request each.
- **Done:** recorder, recording, spec, codec, server, replay (23 cases equal to Koha), renewal surfaces test. Clippy, `xtask ci` and `cargo deny` pass.
- **Next:** wait for Paulo's answer on what the terminal says of a restriction a rule made (today: only that the patron is blocked). If he keeps it, write DEV-0023 (`decided_by: Paulo`); if he wants Koha's text, fill `RestrictionCause::Rule` in `texts_for_patron`, drop `without_rule_comment` in the replay and the two references to DEV-0023. Then delete this file and open the pull request, ready.
- **Decisions:** one function renews a loan for `29` and `65`. The terminal shows the text the staff wrote for the patron, never the staff's reason (suspension.md, item 17).
- **How to check:** `cargo test -p elzevir --test sip2_server --test sip2_oracle --test loan_refusal_lines renewal_surfaces`; `cargo test -p elzevir-sip2`.
