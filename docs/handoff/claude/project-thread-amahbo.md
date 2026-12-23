# W3-05, changing many records at once: PR 1

- **Goal:** item `W3-05` of doc 03, first pull request: the change of a property in many
  records as a command in slices, measured with 500 and 5,000 records. Done when the spec
  `docs/specs/catalog/record-batches.md`, items 1 to 25, holds with tests, the bench is in
  `docs/performance/t-med-01-writer-queue.md` and the checks pass.
- **Done:** the specification.
- **Next:** app module `record_batches` (property, values, pure decision, driver), store
  module and migration (number taken only when the pull request opens), history and audit
  declarations, tests, bench loads, documents.
- **Decisions:** rows keep the bin's image reduced to the property of the batch; one
  `CatalogCommand::Batch` variant; a record at another version is left out and listed;
  merges share the domain `records`, so a batch is told by its own table.
- **Dead ends:** none yet.
- **How to check:** `cargo test -p elzevir-app record_batches`,
  `cargo test -p elzevir-store --test record_batches`,
  `cargo bench -p elzevir --bench writer_queue -- "records"`.
