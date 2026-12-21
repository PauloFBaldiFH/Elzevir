# Elzevir-Misc Fixtures & Sample Datasets

- Repository (SSH): `git@github.com:PauloFBaldiFH/Elzevir-Misc.git`
- Repository (HTTPS): `https://github.com/PauloFBaldiFH/Elzevir-Misc.git`
- Branch: `main`
- Latest synced commit: `0d5b25d`
- Contents: MARC fixtures, FOLIO/Evergreen/Koha/Biblivre/OpenBiblio/PMB/SLiMS samples, SQL dumps, `.backup`/`.bkp` files, and large release assets (`.zst` + `.sha256`).

## Workspace tests

From the Elzevir root run `bash tools/import-test-fixtures.sh` once before
Clippy, workspace tests or import browser tests. This populates the ignored
`samples-import-tool/` directory from a pinned public revision. It requires
Bash, Git with partial clone support and tar. On Windows use Git Bash.
The script checks the original sample tree and refuses to replace existing
files. Preserve the original line endings even when Git for Windows enables
`core.autocrlf`. Import tests check exact byte offsets and digests.
Run it only in a checkout without that directory.
