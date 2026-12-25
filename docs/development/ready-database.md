# The ready database of the tests

Most tests open a new library, and a new database runs every migration since the first
one. On 2026-12-24 that took about 2.5 seconds in each of some 3,400 tests, more than
half of all the test time of a pull request.

With the `ready-database` feature of `elzevir-store` and the environment variable
`ELZEVIR_READY_DATABASE_DIR`, the first test that needs a new database creates it with
every migration and keeps it in that folder. The others start from a copy. What a
migration draws at random for each library (the scope in `capture_institution`) is drawn
again in each copy. A migration that draws something else has to be added to
`own_identity` in `ready_database.rs`, and the first test below fails until it is.

```sh
ELZEVIR_READY_DATABASE_DIR=$(mktemp -d) cargo nextest run --workspace --all-targets \
  --features elzevir-store/ready-database
```

**Use a new folder for each build.** The database in the folder is found by the number of
its last migration only, so after a change in a migration an old folder gives an old schema.

## Where it is used

- **Pull requests:** the three test parts of `ci.yml`, each with a new folder.
- **After the merge:** `main.yml` runs the same tests on Linux ARM64 and on Windows without
  it, so there each test still creates its database by the migrations.
- **Never in the program:** the code is compiled only for tests or with the feature, which
  no release or package build turns on, and does nothing without the variable.

## What is proven

`crates/elzevir-store/src/ready_database_tests.rs` runs in every pull request. It creates
one database by the migrations and two by copy, and compares the settings, the whole
schema in order, and every row of every table. It also shows that a database that exists
is never replaced.
