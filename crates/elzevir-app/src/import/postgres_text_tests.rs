// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a statement of a text dump ends, and what is refused. All names and
//! rows are fictional.
use super::super::{Inventory, inventory};

const ROWS: &str = "COPY public.t (a) FROM stdin;\n1\n\\.\n";

fn read(sql: &str) -> Inventory {
    inventory(sql.as_bytes()).unwrap_or_else(|error| panic!("{error}\n{sql}"))
}

fn refusal(sql: &str) -> String {
    inventory(sql.as_bytes()).unwrap_err().to_string()
}

#[test]
fn statements_are_stepped_over_whole() {
    // Each holds text that would be a COPY block if it ended too early.
    for statement in [
        "CREATE FUNCTION f() RETURNS int AS $$ BEGIN\nCOPY x (y) FROM stdin;\nEND; $$;",
        "CREATE FUNCTION f() RETURNS text AS $_a1$ $$;\nCOPY x (y) FROM stdin;\n$_a1$ LANGUAGE sql;",
        "CREATE FUNCTION f() RETURNS text AS '\nCOPY x (y) FROM stdin;\n' LANGUAGE sql;",
        "COMMENT ON TABLE t IS 'it''s;\nCOPY x (y) FROM stdin;\n';",
        "COMMENT ON TABLE t IS E'a''b\\';\nCOPY x (y) FROM stdin;\n\\\\';",
        "COMMENT ON TABLE t IS 'ends in a backslash\\';",
        "COMMENT ON COLUMN t.\"odd;\nname\" IS NULL;",
        "/* one /* two */ ;\nCOPY x (y) FROM stdin;\n*/ CREATE SCHEMA s;",
        "CREATE VIEW v AS SELECT 1 -- a note; with 'one quote\n ;",
        "CREATE RULE r AS ON INSERT TO v DO INSTEAD (DELETE FROM a;\n DELETE FROM b);",
        "CREATE FUNCTION f(x int) RETURNS int\n    LANGUAGE sql\n    BEGIN ATOMIC\n \
         SELECT CASE WHEN x > 1 THEN 2 ELSE 3 END;\n SELECT 4;\nEND;",
        "CREATE OR REPLACE PROCEDURE p() BEGIN ATOMIC INSERT INTO a VALUES (1); END;",
        "SELECT pg_catalog.setval('public.s', 7, true); SET row_security = off;",
        "SELECT * FROM pg_catalog.pg_restore_relation_stats('version', '180000'::integer);",
        "UPDATE pg_catalog.pg_index SET indisclustered = true WHERE false;",
        "ALTER TABLE ONLY public.t ADD CONSTRAINT c CHECK ((a <> 'x;'::text));",
        "BEGIN; COMMIT;",
        "GRANT ALL ON TABLE t TO cost$center;",
    ] {
        let found = read(&format!("{statement}\n{ROWS}"));
        assert_eq!(found.tables.len(), 1, "{statement}");
        assert_eq!(found.tables["public.t"].rows, 1, "{statement}");
    }
}

#[test]
fn a_long_body_is_stepped_over_and_a_long_declaration_is_refused() {
    let body = "x;\n".repeat(40_000);
    read(&format!(
        "CREATE FUNCTION f() RETURNS text AS $$\n{body}$$;\n{ROWS}"
    ));
    let columns = "a text,\n".repeat(20_000);
    assert!(refusal(&format!("CREATE TABLE t (\n{columns});\n")).contains("statement limit"));
}

#[test]
fn declarations_are_taken_with_what_follows_their_columns() {
    let found = read(
        "CREATE TABLE a.parent (\n    id integer DEFAULT 1,\n    k text DEFAULT ';)'::text\n)\n\
         PARTITION BY LIST (k);\n\
         CREATE UNLOGGED TABLE a.\"Child\" (id integer)\nINHERITS (a.parent)\n\
         WITH (autovacuum_enabled='false');\n\
         SELECT pg_catalog.lo_create('16411');\nSELECT pg_catalog.lo_create('16412');\n",
    );
    let names: Vec<_> = found.tables.keys().map(String::as_str).collect();
    assert_eq!(names, ["a.Child", "a.parent"]);
    assert_eq!(found.large_objects, 2);
}

#[test]
fn restricted_mode_is_the_only_psql_command_taken() {
    let restricted = format!("\\restrict aB1\n{ROWS}\n\\unrestrict aB1\n");
    assert_eq!(read(&restricted).tables["public.t"].rows, 1);
    let error = refusal(&format!("{ROWS}\\connect private\n"));
    assert!(
        error.ends_with("line 4: unsupported psql command \\connect"),
        "{error}"
    );
    assert!(refusal(&format!("SELECT 1 \\gexec\n{ROWS}")).contains("\\gexec"));
    assert!(refusal(&format!("CREATE VIEW v AS\n\\restrict a\n;{ROWS}")).contains("\\restrict"));
}

#[test]
fn what_could_change_the_rows_is_refused_by_name() {
    for (statement, reason) in [
        ("INSERT INTO t VALUES (1);", "without --inserts"),
        ("UPDATE t SET a = 'private';", "UPDATE"),
        ("DELETE FROM t;", "DELETE"),
        ("TRUNCATE t;", "TRUNCATE"),
        (
            "WITH x AS (SELECT 1) INSERT INTO t SELECT * FROM x;",
            "WITH",
        ),
        ("DO $$ BEGIN DELETE FROM t; END $$;", "DO"),
        ("ROLLBACK;", "ROLLBACK"),
        ("SELECT private();", "unsupported query"),
        (
            "SELECT pg_catalog.set_config('search_path', 'private', false);",
            "set_config",
        ),
        (
            "SET standard_conforming_strings = off;",
            "standard_conforming_strings",
        ),
        ("SET SESSION client_encoding TO 'LATIN1';", "UTF-8"),
        ("SET NAMES 'LATIN1';", "UTF-8"),
        ("SET search_path = public, pg_catalog;", "search_path"),
        ("RESET ALL;", "RESET"),
        ("ALTER TABLE ONLY public.\"a b\" RENAME TO private;", "name"),
        ("ALTER TABLE public.t SET SCHEMA private;", "name"),
        ("ALTER SCHEMA public RENAME TO private;", "name"),
        ("DROP SCHEMA public CASCADE;", "DROP"),
        ("CREATE TABLE q AS SELECT 1;", "declaration"),
        ("CREATE TABLE public.t (a int);", "repeated"),
    ] {
        let error = refusal(&format!("{ROWS}{statement}\n"));
        assert!(
            error.contains("line 4: ") && error.contains(reason),
            "{statement}: {error}"
        );
        assert!(!error.contains("private"), "{error}");
    }
    // Before any table, as `pg_dump --clean` writes them.
    read(&format!(
        "DROP TABLE IF EXISTS public.t;\nDROP SCHEMA lab;\n{ROWS}"
    ));
}

#[test]
fn an_open_literal_or_text_after_a_copy_is_no_dump() {
    assert!(refusal(&format!("{ROWS}COMMENT ON TABLE t IS 'private\n")).contains("end of input"));
    assert!(refusal(&format!("{ROWS}CREATE SCHEMA s\n")).contains("end of input"));
    let error = refusal("COPY public.t (a) FROM stdin; SELECT 1;\n1\n\\.\n");
    assert!(error.contains("text after COPY"), "{error}");
}
