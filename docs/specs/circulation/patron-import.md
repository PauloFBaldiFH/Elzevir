# Patron import by source

Standalone import stages a patron record with branch, category, and
enrollment date approved by the operator. The versioned recipe binds the
selection to the member's SHA-256 and maps each column position, including
those explicitly omitted. External key values keep leading zeros.
Operator accounts, passwords, hashes, and authorization to retain history
are outside the mapping targets. An invalid row prevents confirmation of the
set. Preview reports the position and reason without returning personal data.

The writer must check registration permission, enrollment rules, references,
uniqueness, and required fields in the same transaction that creates the
patrons. Confirmation uses the approved revision. A key belongs to the
source and source agency of the patron class. Repeating an already applied
row creates no new record. A card number in use, a conflicting identity, or
a changed record requires review. The audit log retains only totals and
the actor. Anonymization removes private source links.

## Column recipe

`import stage-set --data-dir DIR --operator 2 --origin minha-biblioteca arquivo.tsv`
returns the batch and member digest. The operator chooses existing branch
and category IDs and sets the enrollment date. The example uses a header
and four columns. Column names and file extensions can vary.

```json
{
  "version": 1,
  "source_sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "agency": "cadastro-local",
  "delimiter": "tab",
  "encoding": "utf8",
  "branch": 1,
  "category": 2,
  "enrolled": "2026-01-01",
  "columns": ["external_id", "cardnumber", "surname", "omit"]
}
```

Replace the digest with the one returned by inventory. Delimiters are
`comma`, `semicolon`, and `tab`. Encoding is `utf8` or `latin1`.
In addition to the three required columns, there are `first_name`, `cpf`,
`date_of_birth`, `email`, `phone`, `address`, `expires`, and
`staff_note`. Acceptance of `omit` is explicit by position. Reading
history starts disabled. The upload accepts up to 4,096 patrons and 8 MiB
of source data per confirmation.

On the CLI, `elzevir import register --data-dir DIR --operator 2 LOTE REV --plan receita.json`
shows how many records will be created or recognized. The same command
with `--confirm STAMP` confirms the preview. In Staff, the set review form
accepts the same JSON and offers confirmation after checking the catalog.

A staff member with the patron permission can capture, review, confirm and discard registrations at
`/equipe/importar/leitores`. Cataloguers use `/equipe/importar/autoridades` for authority sources.
Each page lists batches owned by the signed-in operator for that class. The private mixed-source
inventory retains its separate access checks. For either class the local CLI can create a scoped
batch with `import stage-set --class patrons` or `--class authorities`.

For a registration export carried in MARC, replace the table's `delimiter` and
`encoding` with a `marc` object. Choose `xml`, `iso`, or `mnemonic` as its
`transport`. Supply one selector per entry of `columns`, for example
`["001","999$a","999$b","999$p"]` for `["external_id","cardnumber","surname","omit"]`.
These are example institutional assignments. The recipe must account for every
field and subfield in the source. Repeated scalar values and unknown selectors
stop preparation before enrollment. The MARC registration reader accepts UTF-8.

### Registrations selected inside a mixed COPY source

A registration recipe may bind one PostgreSQL text COPY table and its exact
ordered column names in `copy`. Every source column has an explicit native
destination or omission. The reviewed member belongs to a mixed source set
and the operator needs its full private inventory permissions. The native
writer rechecks registration permission, identity, registries and stamp.
An invalid row, a changed layout or an incomplete later table invalidates the
entire preparation. Missing mandatory registration fields require another
source or an explicit correction before confirmation.
