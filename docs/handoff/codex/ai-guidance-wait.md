# IA13f · Waiting for guided discovery

Goal: prevent repeated submissions and allow staff to stop waiting while keeping the request editable.
Done: cf84eea56 verified #1266 and all Main jobs. Started at 4c7067609. No overlap with panel PRs #1265 and #241.
e2aa7925d specified pending requests, localized messages, focus and cancellation.
The new browser test recorded three sends instead of one. HTTP lacked localized wait messages.
3847cd5a2 covered duplicate submissions and stale replies. Added localized procedure messages, busy state, stop and manual retry.
764534113 implemented the wait state. 25 targeted tests passed. Extended browser coverage with Tab and Escape while pending. Passed in English and pt-BR.
92927b1ef passed the bilingual browser checks including refinement on real public fixtures. Clippy rejected mutable JSON indexing. Use an explicit object map.
Next: rerun workspace checks on this revision and close this handoff.
Decisions: keep the staff procedure and the input open. Cancel only the browser request. Search access and OPAC behavior stay unchanged.
Dead ends: none.
How to check: cargo nextest run -p elzevir --test ai_capture -E 'test(contextual_help)', e2e/ai-guidance.mjs and the workspace gates.
