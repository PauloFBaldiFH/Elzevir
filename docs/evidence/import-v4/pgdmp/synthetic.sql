-- Fictional rows for the reader of the PostgreSQL custom archive.
CREATE SCHEMA lab;
CREATE TABLE lab.titles (id integer PRIMARY KEY, title text, note text);
CREATE TABLE lab."Copies" (id integer, title_id integer REFERENCES lab.titles(id), "Barcode" text);
CREATE TABLE lab.empty_table (id integer, value text);
CREATE TABLE public.files (id integer, content oid);
INSERT INTO lab.titles VALUES
  (1, 'Dom Casmurro', NULL),
  (2, 'Vidas secas', ''),
  (3, E'Line\nbreak\tand tab', E'back\\slash \\N \\.'),
  (4, 'Ação, coração e pão', E'\\.'),
  (5, 'COPY lab.titles (id) FROM stdin;', '-- not a comment');
INSERT INTO lab.titles SELECT n, 'Título fictício ' || n, repeat('texto ', n % 7) FROM generate_series(6, 400) n;
INSERT INTO lab."Copies" SELECT n, 1 + n % 400, 'T' || lpad(n::text, 6, '0') FROM generate_series(1, 300) n;
INSERT INTO public.files SELECT n, lo_from_bytea(0, convert_to('fictional file ' || n, 'UTF8')) FROM generate_series(1, 3) n;
CREATE FUNCTION lab.answer() RETURNS integer LANGUAGE plpgsql AS $$ BEGIN RETURN 42; END; $$;
CREATE VIEW lab.shown AS SELECT title FROM lab.titles;
