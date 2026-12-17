# Handoff: dev build button

## Goal

A button under Actions ("Dev build", `workflow_dispatch`) that compiles `elzevir` for
Windows x86_64 and ARM64 and Linux x86_64 and ARM64 and publishes the packages under a
fixed `dev-build` pre-release, so the download links never change. Done when the
workflow is on `main`, the build job passes on all four runners, and the installers
skip the non-SemVer `dev-build` tag.

## Done

- Spec: `docs/specs/operations/distribution.md`, "Test builds", and the installers'
  `latest` rule.
- Workflow `.github/workflows/dev-build.yml`.
- `install.sh` and `install.ps1` take the first SemVer tag of the release list
  (and of the feed), with tests in `tools/tests/test_installers.py`.

## Next

1. Check the build job on all four runners (temporary push trigger, publish skipped).
2. Remove the temporary trigger and this file, mark the PR ready.
3. After the merge, run the workflow once from `main` and check the release page.

## Decisions

- Rolling pre-release with a fixed non-SemVer tag instead of a versioned release:
  a click needs no version bump, and `elzevir update` already ignores tags outside
  SemVer. The installers had to learn the same rule, because with no stable release
  they took the first release of the list, which would be `dev-build`.
- Linux packages are static musl for both architectures, so they run on any distro.
- Assets are replaced with `--clobber`, never deleted first, so links never 404
  during a run; stale names are removed after the upload.
- Not published before the installer fix is on `main`.

## Dead ends

None.

## How to check

```sh
python3 -B -m unittest discover -s tools/tests -p 'test_installers.py'
bash -n install.sh
```
