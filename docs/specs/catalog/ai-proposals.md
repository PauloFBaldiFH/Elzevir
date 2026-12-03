# Bibliographic proposals for review

The IA1 validator accepts one UTF-8 JSON object supplied by the catalog assistant.
A proposal can fill a single gap. It must contain at least one value. Work and
Instance can each occur once. A missing property supplies no evidence.
The parser rejects null, duplicate object keys, unknown keys, positional arrays
in place of objects, trailing data and fields at the wrong entity level.

| JSON location | Accepted value | Native catalog destination after future review |
| --- | --- | --- |
| `Work.title` | One nonblank title string | Preferred Work title, corresponding to the main title of a BIBFRAME Title |
| `Work.contribution` | Ordered array of single-key objects, each mapping Person or Organization to a nonblank heading | Work contributions with the corresponding native agent kind and heading. Position preserves evidence order and implies no role, authority ID or primary entry. |
| `Instance.identifiedBy` | Ordered array of single-key Isbn objects | Instance ISBN identifiers, normalized with the domain ISBN check and deduplicated by refusing repeated canonical values |

A fictional example is in the [contract test fixture](../../../crates/elzevir-ai/tests/title-page.json).
The byte limit is 16 KiB inclusive before JSON decoding. The schema has at most
four nested containers. Each array accepts up to 32 values. Titles and headings
accept up to 512 UTF-8 bytes and exclude control characters. Surrounding whitespace
in accepted text is preserved. ISBN input accepts ASCII digits, spaces, hyphens and
X/x for the ISBN-10 check digit. Invalid data rejects the entire proposal.
Diagnostics identify an error category without repeating input.

Every accepted value is a proposal. A later server-side pipeline can attach evidence
to individual values from a known capture or lookup. The input cannot assign its
own provenance, create an authority, supply Item operational data or execute a catalog
command. This parser requires no institution configuration or external provider.
See the [integration plan](../../architecture/ai-assistant-roadmap.md).
