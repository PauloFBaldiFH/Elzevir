# IA7k · Whole headings in guided discovery

Goal: let staff distinguish a full contributor name, subject or publication value from a longer one, using the OPAC's existing exact rows.
Done: #1308 merged with seven Main checks passing. Rechecked 30a95e55a (Main queued), #1311 and #241. No path overlaps. Leave Studio and shared translations with #1311.
6abccb93d opened #1316. Specified explicit full-field markers and the limits of exact matching.
Next: reproduce and cover the operator journey.
Decisions: accept only fields with a public exact key. Preserve literal values, exclusions, dates, role and the existing title syntax. No new endpoint, index or provider.
Dead ends: none.
How to check: discovery parser, real Tantivy, browser and fuzz checks, then workspace gates.
