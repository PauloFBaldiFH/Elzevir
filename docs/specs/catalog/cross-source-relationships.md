# Cross-source relationship preview (1c)

The operator checks how the records in an installation refer to one another
before proposing any write. The report is private and tied to the batch, the
revision, the manifest digest, and the member digests. A record position gives
the member, its 1-based line number, and the byte offset within the member. The
references can be reproduced from the original.

A v2 recipe names the datasets, readers, ordered identity components, and
directed relationships. Each relationship declares a child dataset, a foreign
key, a parent dataset, and the expected cardinality (many-to-one or one-to-one).
An association table can have a composite key and two relationships.
Item → holding and holding → Instance relationships preserve the intermediate
level. Each dataset declares `source_sha256` with the digest of the member in
the inventory or `null` if the role is missing. The evaluator requires that
the digest occur exactly once in the batch. Renaming or reordering files
preserves the recipe and links. When the content changes, the new inventory
must be reviewed and the digest for the relevant role updated. Keys and
relationships are reused. The effective position appears in
`report.identities[].member`, in dataset order. A v1 recipe from the
experimental preview uses relative positions. To migrate it, check each
member against the original inventory, replace `member` with
`source_sha256`, and use version 2. Assignments based only on positions are
rejected, even when the files have the same structure.

The reader accepts one JSON object per line or a TSV envelope with a textual
ID in the first column and a JSON object in the second. Additional fields
remain in the original. Paths use JSON Pointer. Textual identifiers preserve
zeros, significant spaces, and type. Integer components have their own type.
The operator can require that the envelope ID agree with the JSON identity.
A conflict prevents the two forms from serving as evidence of identity.

The preview distinguishes a unique link, a missing parent, an orphan
reference, ambiguity, a conflicting identity, a cardinality violation, and an
unavailable key. It distinguishes missing, null, empty, and invalid
components. Duplicates point to the candidate lines. One-to-one cardinality
considers all lines before declaring a link unique. Counts and examples with
record locations also cover problems outside the requested page.

The optional `folio-v1` profile proposes a recipe based on the structure it
observes. Renamed files are eligible. Competing assignments require review.
An explicit recipe uses the same relationship evaluator. The evidence includes
the plan executed and the selection method. Evaluation covers the originals
from the private batch and leaves the BIBFRAME catalog for the projection stage.

Acceptance criteria: Cornell with 62/107/536 lines and 107+536 resolved
references; 5kItems with 47,745/49,580/0 and 49,580 resolved references; an
independent schema with composite keys, hierarchy, orphans, ambiguity, and
conflict; rejection of changes to revision or bytes, truncated input, and
missing permission. Measure time and memory on both exports.

## Operation and reading the evidence

In Staff, open the private set and use **Check relationships**. Select
FOLIO v1 or paste an explicit JSON recipe. The first line of the page is
configurable. The CLI accepts both modes on the same batch.

```sh
elzevir import relations --data-dir DIR --operator 2 LOTE 1 --profile folio-v1 --from 100
elzevir import relations --data-dir DIR --operator 2 LOTE 1 --plan receita.json
```

Example recipe for an independent export. Component order is part of the key.
The report JSON includes the recipe actually used in `report.plan`, which
can be saved and reviewed using the `--plan` option. The two originals below
contain one UTF-8 object per line, with a final LF.

```jsonl
{"filial":"S","codigo":"01"}
```

```jsonl
{"id":"C1","local":{"filial":"S","setor":"01"}}
```

```json
{
  "version": 2,
  "datasets": [
    {"name":"setores","source_sha256":"d29ae0a1d0d77655f0bfd8839ad17fc9c08c86fc7ee12104022c24c8511ac647","encoding":"json_lines","key":["/filial","/codigo"]},
    {"name":"caixas","source_sha256":"57dcf52b60698a7f60c28b99044854c697171a563a2a688ba2e32c5b018ae7ef","encoding":"json_lines","key":["/id"]}
  ],
  "relations": [
    {"child":"caixas","parent":"setores","foreign":["/local/filial","/local/setor"],"cardinality":"many_to_one"}
  ]
}
```

Identifying a record requires a complete key. A duplicate child key prevents
its link from being attested. In the one-to-one check, all complete references
count as claims, including when other data on the same line needs correction.
A resolved step can end at an orphan ancestor. The page distinguishes those
two outcomes and identifies the ancestor's rule and line. Traversal stops at
branches, cycles, or after 16 additional steps. In an association table, each
role remains available through its own relationship. Rules in the JSON are
numbered from zero. Members and lines start at 1.

The profile scans all records for combinations of typed properties. For
example, `instanceTypeId` and `title` provide evidence of an Instance. The
report shows observed properties and their frequencies per member. A
well-formed member with no recognized signature stays in `unassigned` when
the other members make it possible to recognize the set. Two candidates for
the same role or conflicting signals within the same member require an explicit
recipe. For a batch with mixed formats, the recipe can select only the relevant
members. The full reread also verifies the digests of omitted sources.
Malformed or duplicate JSON lines or properties cause the analysis to be
rejected without echoing their values.

The reader works line by line (up to 256 KiB, 200 thousand lines per pass).
The index contains typed keys of up to 4 KiB, positions, and counts. The limits
are 64 datasets, 64 relationships, eight components per key, 400 thousand
index entries, 48 MiB of cumulative key bytes, and one million relationship
evaluations per pass. Reaching any limit rejects the entire analysis. The
preview shows at most 20 lines per relationship, the global totals, and one
example per outcome. One relationship analysis per institution can run at a
time. The operator can cancel the batch while it is being read. The reader
checks the batch's private cancellation signal at every MiB and revalidates
the manifest at the end. Cancellation waits for the files in the batch to
close before removing the original and the directory. The report is
recalculated on demand and uses only the private staging from 1b.
