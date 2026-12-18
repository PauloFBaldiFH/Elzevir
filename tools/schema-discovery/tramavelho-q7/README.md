# Tramavelho Q7

This synthetic library dataset tests schema discovery across nine tables and
7,150 rows. All patron data is fictional. The dump uses MySQL syntax and
omits key and index declarations. It intentionally includes orphan references,
missing values and inconsistent formatting.

## Run a blind evaluation

1. Give the detector only [input/dump.sql](input/dump.sql). If you load the
   dump, use an empty disposable database. The script drops matching tables.
2. Save its inferred keys, relationships, cardinalities and field assignments.
3. Compare the saved predictions with [evaluation/gabarito.json](evaluation/gabarito.json).
   Both the answer file and the generator reveal the schema.

## Verify reproducibility

From this directory, run these commands in Bash with Python 3.12.
The generator uses only the standard library and a fixed seed. It overwrites
both output files in its working directory, so generate in a fresh directory.

```bash
set -e
root="$PWD"
out=$(mktemp -d)
(cd "$out" && python3 "$root/gerar.py")
cmp input/dump.sql "$out/dump.sql"
cmp evaluation/gabarito.json "$out/gabarito.json"
```
