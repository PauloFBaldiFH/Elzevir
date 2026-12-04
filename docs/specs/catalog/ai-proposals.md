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

## Reading catalog photographs (IA3a)

The server-side caller supplies an authorized institution vision client and
one batch of JPEGs for the same publication. A single exchange asks for
bibliographic values visible on its title page or cataloging-in-publication
page, in their original language and order. Application-owned instructions
and a fixed output budget (2,048 tokens) apply to the whole batch. Text
printed on a page is untrusted evidence. The model cannot specify a tool,
a source label, a catalog identity or a follow-up action.

A complete, validated reply yields a photographic transcription proposal for
review. A valid document with no supported values (for example `{}`) means
the model reported no legible bibliographic evidence. A malformed reply,
including one invalid ISBN among valid values, rejects the entire reading.
An incomplete exchange or provider refusal remains an exchange error.
Keep any usage reported with a completed reply, even if validation rejects it.
The caller receives no raw response. Attribution is to the batch as a whole:
a particular page and the correctness of a transcription still require review.

## Comparing a selected ISBN (IA3b)

For a staff-authorized capture, choose one ISBN read from the publication.
Revalidate it before any I/O. Multiple printed ISBNs can refer to different
editions. Looking up one never starts another lookup. Read the institution's
ISBN match keys first. Return up to 20 local Instance IDs and their titles
in ID order, with an explicit indication if more exist. A storage failure
stops the lookup. A hit is a candidate for review, including when only one
Instance currently has the ISBN.

Use the existing draft source port to request the first page of the canonical
ISBN alone. An institution with no enabled sources can still see local hits.
Keep each configured source's name, totals, skipped records and outcome,
including timeout or refusal. Compare each summary's recorded ISBNs with the
selected ISBN after validation and ISBN-10 normalization. Show exact matches,
other valid ISBNs, and unverifiable results separately; retain the title,
author, edition and raw identifiers for side-by-side review. A result may
contain additional ISBNs alongside an exact match. Nothing from the catalog,
the photographs or another source accompanies the outbound ISBN. The result
has no authority to link editions, fill a field or approve a write.

## Field comparison after selecting an edition (IA3c)

The authorized caller selects one local Instance or one result from a named
source in the same transient ISBN lookup. The validated photographic reading
must include the selected ISBN. Re-read a local Instance and check that it
still bears that ISBN. For an external result use its native description from
the lookup, including the Work title and the full sequence of agent kinds and
headings. The summary's Instance title and primary author alone cannot supply
these fields. An absent selection, a stale match or an unmappable source
produces no comparison.

Keep the three photographic fields beside the edition values. Identify the
edition by local Instance and revision, or by configured origin and position
in the returned page. Compare nonblank titles and ordered typed headings
after trimming surrounding whitespace, preserving spelling, accents, case
and punctuation. Compare ISBNs as sets of validated ISBN-13 keys, retaining
the supplied values in display order. A malformed identifier needs review.
Each property can agree, differ, have evidence on one side only, or lack
evidence on both sides. Only absence on both sides is a gap. Disagreements
remain visible to the cataloger. Comparison is deterministic and read-only.

## Optional suggestions for gaps (IA3d)

After an authorized operator requests assistance, the reviewed edition and
photographic fields determine the allowed properties. Only a Work title or
ordered Work contributions absent on both sides can be suggested. A conflict
and one-sided evidence both stay with the cataloger. An ISBN is required for
the comparison and can never be suggested.

The text model receives only the canonical selected ISBN shared by both
descriptions and the allowed property names. The provider receives no photos,
headings, local IDs or source diagnostics. With no eligible request the
exchange returns locally. With a request it uses one bounded text exchange,
up to 1,024 output tokens. The provider may abstain with an empty object.
Treat its answer as an unverified suggestion. Retain usage for completed
replies, including rejected ones. Validate the entire native proposal and
reject all its values if any falls outside the requested properties. Missing
or empty arrays supply no values. No suggestion changes either evidence
source or creates a catalog command.
