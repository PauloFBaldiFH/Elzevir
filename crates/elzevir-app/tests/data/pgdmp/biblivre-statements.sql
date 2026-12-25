--
-- PostgreSQL database dump
--

\restrict FICTICIO

-- Dumped from database version 17.7
-- Dumped by pg_dump version 17.7

SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET transaction_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

--
-- Name: global; Type: SCHEMA; Schema: -; Owner: postgres
--

CREATE SCHEMA global;


ALTER SCHEMA global OWNER TO postgres;

--
-- Name: single; Type: SCHEMA; Schema: -; Owner: postgres
--

CREATE SCHEMA single;


ALTER SCHEMA single OWNER TO postgres;

--
-- Name: unlink(); Type: FUNCTION; Schema: global; Owner: postgres
--

CREATE FUNCTION global.unlink() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
	PERFORM pg_catalog.lo_unlink(OLD.blob);
	RETURN OLD;
EXCEPTION WHEN OTHERS THEN
	RETURN OLD;
END;
$$;


ALTER FUNCTION global.unlink() OWNER TO postgres;

--
-- Name: update_translation(character varying, character varying, character varying, integer); Type: FUNCTION; Schema: global; Owner: postgres
--

CREATE FUNCTION global.update_translation(character varying, character varying, character varying, integer) RETURNS integer
    LANGUAGE plpgsql
    AS $_$
DECLARE
	p_language ALIAS FOR $1;
	p_key ALIAS FOR $2;
	p_text ALIAS FOR $3;
	p_user ALIAS FOR $4;

	v_schema character varying;
	v_current_value TEXT;
	v_global_value TEXT;
	v_user_created BOOLEAN;
	v_query_string character varying;
BEGIN
	v_schema = current_schema();

	IF v_schema <> 'global' THEN
		-- Get the global value for this key
		SELECT INTO v_global_value text FROM global.translations
		WHERE language = p_language AND key = p_key;

		-- If the new text is the same as the global one,
		-- delete it from the current schema
		IF v_global_value = p_text THEN
			-- Fix for unqualified schema in functions
			EXECUTE 'DELETE FROM ' || pg_catalog.quote_ident(v_schema) || '.translations WHERE language = ' || pg_catalog.quote_literal(p_language) || ' AND key = ' || pg_catalog.quote_literal(p_key);
			-- The code below will only work with multiple schemas after Postgresql 9.3
			-- DELETE FROM translations WHERE language = p_language AND key = p_key;
			RETURN 1;
		END IF;
	END IF;

	-- Get the current value for this key

	-- Fix for unqualified schema in functions
	EXECUTE 'SELECT text FROM ' || pg_catalog.quote_ident(v_schema) || '.translations WHERE language = ' || pg_catalog.quote_literal(p_language) || ' AND key = ' || pg_catalog.quote_literal(p_key) INTO v_current_value;
	-- The code below will only work with multiple schemas after Postgresql 9.3
	-- SELECT INTO v_current_value text FROM translations WHERE language = p_language AND key = p_key;

	-- If the new text is the same as the current one,
	-- return
	IF v_current_value = p_text THEN
		RETURN 2;
	END IF;

	-- If the new key isn't available in the global schema,
	-- then this is a user_created key
	v_user_created = v_schema <> 'global' AND v_global_value IS NULL;

	-- If the current value is null then there is no
	-- current translation for this key, then we should
	-- insert it
	IF v_current_value IS NULL THEN
		EXECUTE 'INSERT INTO ' || pg_catalog.quote_ident(v_schema) || '.translations (language, key, text, created_by, modified_by, user_created) VALUES (' || pg_catalog.quote_literal(p_language) || ', ' || pg_catalog.quote_literal(p_key) || ', ' || pg_catalog.quote_literal(p_text) || ', ' || pg_catalog.quote_literal(p_user) || ', ' || pg_catalog.quote_literal(p_user) || ', ' || pg_catalog.quote_literal(v_user_created) || ');';

		-- The code below will only work with multiple schemas after Postgresql 9.3
		--INSERT INTO translations
		--(language, key, text, created_by, modified_by, user_created)
		--VALUES
		--(p_language, p_key, p_text, p_user, p_user, v_user_created);

		RETURN 3;
	ELSE
		EXECUTE 'UPDATE ' || pg_catalog.quote_ident(v_schema) || '.translations SET text = ' || pg_catalog.quote_literal(p_text) || ', modified = now(), modified_by = ' || pg_catalog.quote_literal(p_user) || ' WHERE language = ' || pg_catalog.quote_literal(p_language) || ' AND key = ' || pg_catalog.quote_literal(p_key);

		-- The code below will only work with multiple schemas after Postgresql 9.3
		--UPDATE translations
		--SET text = p_text,
		--modified = now(),
		--modified_by = p_user
		--WHERE language = p_language AND key = p_key;

		RETURN 4;
	END IF;
END;
$_$;


ALTER FUNCTION global.update_translation(character varying, character varying, character varying, integer) OWNER TO postgres;

--
-- Name: update_user_value(integer, character varying, character varying, character varying); Type: FUNCTION; Schema: global; Owner: postgres
--

CREATE FUNCTION global.update_user_value(integer, character varying, character varying, character varying) RETURNS integer
    LANGUAGE plpgsql
    AS $_$
DECLARE
	p_id ALIAS FOR $1;
	p_key ALIAS FOR $2;
	p_value ALIAS FOR $3;
	p_ascii ALIAS FOR $4;

	v_schema character varying;
	v_current_value TEXT;
BEGIN
	v_schema = current_schema();

	IF v_schema = 'global' THEN
		-- Can't save user fields in global schema
		RETURN 1;
	END IF;

	-- Get the current value for this key
	EXECUTE 'SELECT value FROM ' || pg_catalog.quote_ident(v_schema) || '.users_values WHERE user_id = ' || pg_catalog.quote_literal(p_id) || ' AND key = ' || pg_catalog.quote_literal(p_key) INTO v_current_value;
	-- SELECT INTO v_current_value value FROM users_values WHERE user_id = p_id AND key = p_key;

	-- If the new value is the same as the current one,
	-- return
	IF v_current_value = p_value THEN
		RETURN 2;
	END IF;

	-- If the current value is null then there is no
	-- current value for this key, then we should
	-- insert it
	IF v_current_value IS NULL THEN
		-- RAISE LOG 'inserting into schema %', v_schema;
		EXECUTE 'INSERT INTO ' || pg_catalog.quote_ident(v_schema) || '.users_values (user_id, key, value, ascii) VALUES (' || pg_catalog.quote_literal(p_id) || ', ' || pg_catalog.quote_literal(p_key) || ', ' || pg_catalog.quote_literal(p_value) || ', ' || pg_catalog.quote_literal(p_ascii) || ');';
		--INSERT INTO users_values (user_id, key, value, ascii) VALUES (p_id, p_key, p_value, p_ascii);

		RETURN 3;
	ELSE
		EXECUTE 'UPDATE ' || pg_catalog.quote_ident(v_schema) || '.users_values SET value = ' || pg_catalog.quote_literal(p_value) || ', ascii = ' || pg_catalog.quote_literal(p_ascii) || ' WHERE user_id = ' || pg_catalog.quote_literal(p_id) || ' AND key = ' || pg_catalog.quote_literal(p_key);
		-- UPDATE users_values SET value = p_value, ascii = p_ascii WHERE user_id = p_id AND key = p_key;

		RETURN 4;
	END IF;
END;
$_$;


ALTER FUNCTION global.update_user_value(integer, character varying, character varying, character varying) OWNER TO postgres;

--
-- Name: clear_indexing_type(); Type: FUNCTION; Schema: single; Owner: postgres
--

CREATE FUNCTION single.clear_indexing_type() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
	EXECUTE 'DELETE FROM "' || TG_TABLE_SCHEMA || '".' || TG_ARGV[0] || '_idx_fields WHERE indexing_group_id = ' || OLD.id;
	EXECUTE 'DELETE FROM "' || TG_TABLE_SCHEMA || '".' || TG_ARGV[0] || '_idx_sort WHERE indexing_group_id = ' || OLD.id;

	RETURN NULL;
END;
$$;


ALTER FUNCTION single.clear_indexing_type() OWNER TO postgres;

--
-- Name: clear_record(); Type: FUNCTION; Schema: single; Owner: postgres
--

CREATE FUNCTION single.clear_record() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
	EXECUTE 'DELETE FROM "' || TG_TABLE_SCHEMA || '".' || TG_ARGV[0] || '_idx_fields WHERE record_id = ' || OLD.id;
	EXECUTE 'DELETE FROM "' || TG_TABLE_SCHEMA || '".' || TG_ARGV[0] || '_idx_sort WHERE record_id = ' || OLD.id;
	EXECUTE 'DELETE FROM "' || TG_TABLE_SCHEMA || '".' || TG_ARGV[0] || '_search_results WHERE record_id = ' || OLD.id;

	RETURN NULL;
END;
$$;


ALTER FUNCTION single.clear_record() OWNER TO postgres;

SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: backups; Type: TABLE; Schema: global; Owner: postgres
--

CREATE TABLE global.backups (
    id integer NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    path character varying,
    schemas character varying NOT NULL,
    type character varying NOT NULL,
    scope character varying NOT NULL,
    downloaded boolean DEFAULT false NOT NULL,
    steps integer,
    current_step integer
);


ALTER TABLE global.backups OWNER TO postgres;

--
-- Name: backups_id_seq; Type: SEQUENCE; Schema: global; Owner: postgres
--

CREATE SEQUENCE global.backups_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE global.backups_id_seq OWNER TO postgres;

--
-- Name: backups_id_seq; Type: SEQUENCE OWNED BY; Schema: global; Owner: postgres
--

ALTER SEQUENCE global.backups_id_seq OWNED BY global.backups.id;


--
-- Name: configurations; Type: TABLE; Schema: global; Owner: postgres
--

CREATE TABLE global.configurations (
    key character varying NOT NULL,
    value character varying NOT NULL,
    type character varying DEFAULT 'string'::character varying NOT NULL,
    required boolean DEFAULT false NOT NULL,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE global.configurations OWNER TO postgres;

--
-- Name: logins; Type: TABLE; Schema: global; Owner: postgres
--

CREATE TABLE global.logins (
    id integer NOT NULL,
    login character varying NOT NULL,
    employee boolean DEFAULT false NOT NULL,
    password text NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE global.logins OWNER TO postgres;

--
-- Name: logins_id_seq; Type: SEQUENCE; Schema: global; Owner: postgres
--

CREATE SEQUENCE global.logins_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE global.logins_id_seq OWNER TO postgres;

--
-- Name: logins_id_seq; Type: SEQUENCE OWNED BY; Schema: global; Owner: postgres
--

ALTER SEQUENCE global.logins_id_seq OWNED BY global.logins.id;


--
-- Name: schemas; Type: TABLE; Schema: global; Owner: postgres
--

CREATE TABLE global.schemas (
    schema character varying NOT NULL,
    name character varying,
    disabled boolean DEFAULT false NOT NULL
);


ALTER TABLE global.schemas OWNER TO postgres;

--
-- Name: translations; Type: TABLE; Schema: global; Owner: postgres
--

CREATE TABLE global.translations (
    language character varying NOT NULL,
    key character varying NOT NULL,
    text text NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer,
    user_created boolean DEFAULT false NOT NULL
);


ALTER TABLE global.translations OWNER TO postgres;

--
-- Name: versions; Type: TABLE; Schema: global; Owner: postgres
--

CREATE TABLE global.versions (
    installed_versions character varying NOT NULL
);


ALTER TABLE global.versions OWNER TO postgres;

--
-- Name: access_cards_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.access_cards_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.access_cards_id_seq OWNER TO postgres;

--
-- Name: access_cards; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.access_cards (
    id integer DEFAULT nextval('single.access_cards_id_seq'::regclass) NOT NULL,
    code character varying NOT NULL,
    status character varying NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.access_cards OWNER TO postgres;

--
-- Name: access_control_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.access_control_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.access_control_id_seq OWNER TO postgres;

--
-- Name: access_control; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.access_control (
    id integer DEFAULT nextval('single.access_control_id_seq'::regclass) NOT NULL,
    access_card_id integer NOT NULL,
    user_id integer NOT NULL,
    arrival_time timestamp without time zone DEFAULT now() NOT NULL,
    departure_time timestamp without time zone,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.access_control OWNER TO postgres;

--
-- Name: authorities_brief_formats; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.authorities_brief_formats (
    datafield character(3) NOT NULL,
    format text NOT NULL,
    sort_order integer,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.authorities_brief_formats OWNER TO postgres;

--
-- Name: authorities_form_datafields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.authorities_form_datafields (
    datafield character(3) NOT NULL,
    collapsed boolean DEFAULT false NOT NULL,
    repeatable boolean DEFAULT false NOT NULL,
    indicator_1 character varying,
    indicator_2 character varying,
    material_type character varying,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.authorities_form_datafields OWNER TO postgres;

--
-- Name: authorities_form_subfields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.authorities_form_subfields (
    datafield character(3) NOT NULL,
    subfield character(1) NOT NULL,
    collapsed boolean DEFAULT false NOT NULL,
    repeatable boolean DEFAULT false NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer,
    autocomplete_type character varying DEFAULT 'disabled'::character varying NOT NULL
);


ALTER TABLE single.authorities_form_subfields OWNER TO postgres;

--
-- Name: authorities_idx_autocomplete; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.authorities_idx_autocomplete (
    id integer NOT NULL,
    datafield character(3) NOT NULL,
    subfield character(1) NOT NULL,
    word character varying NOT NULL,
    phrase character varying NOT NULL,
    record_id integer
);


ALTER TABLE single.authorities_idx_autocomplete OWNER TO postgres;

--
-- Name: authorities_idx_autocomplete_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.authorities_idx_autocomplete_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.authorities_idx_autocomplete_id_seq OWNER TO postgres;

--
-- Name: authorities_idx_autocomplete_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.authorities_idx_autocomplete_id_seq OWNED BY single.authorities_idx_autocomplete.id;


--
-- Name: authorities_idx_fields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.authorities_idx_fields (
    record_id integer NOT NULL,
    indexing_group_id integer NOT NULL,
    word character varying NOT NULL,
    datafield integer NOT NULL
);


ALTER TABLE single.authorities_idx_fields OWNER TO postgres;

--
-- Name: authorities_idx_sort; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.authorities_idx_sort (
    record_id integer NOT NULL,
    indexing_group_id integer NOT NULL,
    phrase character varying,
    ignore_chars_count integer
);


ALTER TABLE single.authorities_idx_sort OWNER TO postgres;

--
-- Name: authorities_indexing_groups; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.authorities_indexing_groups (
    id integer NOT NULL,
    translation_key character varying NOT NULL,
    datafields text,
    sortable boolean DEFAULT false NOT NULL,
    default_sort boolean DEFAULT false NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.authorities_indexing_groups OWNER TO postgres;

--
-- Name: authorities_indexing_groups_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.authorities_indexing_groups_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.authorities_indexing_groups_id_seq OWNER TO postgres;

--
-- Name: authorities_indexing_groups_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.authorities_indexing_groups_id_seq OWNED BY single.authorities_indexing_groups.id;


--
-- Name: authorities_records; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.authorities_records (
    id integer NOT NULL,
    iso2709 text NOT NULL,
    material character varying(20),
    database character varying(10) DEFAULT 'main'::character varying NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.authorities_records OWNER TO postgres;

--
-- Name: authorities_records_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.authorities_records_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.authorities_records_id_seq OWNER TO postgres;

--
-- Name: authorities_records_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.authorities_records_id_seq OWNED BY single.authorities_records.id;


--
-- Name: authorities_search_results; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.authorities_search_results (
    search_id integer NOT NULL,
    indexing_group_id integer NOT NULL,
    record_id integer NOT NULL
);


ALTER TABLE single.authorities_search_results OWNER TO postgres;

--
-- Name: authorities_searches; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.authorities_searches (
    id integer NOT NULL,
    parameters text NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer
);


ALTER TABLE single.authorities_searches OWNER TO postgres;

--
-- Name: authorities_searches_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.authorities_searches_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.authorities_searches_id_seq OWNER TO postgres;

--
-- Name: authorities_searches_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.authorities_searches_id_seq OWNED BY single.authorities_searches.id;


--
-- Name: backups; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.backups (
    id integer NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    path character varying,
    schemas character varying NOT NULL,
    type character varying NOT NULL,
    scope character varying NOT NULL,
    downloaded boolean DEFAULT false NOT NULL,
    steps integer,
    current_step integer
);


ALTER TABLE single.backups OWNER TO postgres;

--
-- Name: backups_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.backups_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.backups_id_seq OWNER TO postgres;

--
-- Name: backups_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.backups_id_seq OWNED BY single.backups.id;


--
-- Name: biblio_brief_formats; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.biblio_brief_formats (
    datafield character(3) NOT NULL,
    format text NOT NULL,
    sort_order integer,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.biblio_brief_formats OWNER TO postgres;

--
-- Name: biblio_form_datafields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.biblio_form_datafields (
    datafield character(3) NOT NULL,
    collapsed boolean DEFAULT false NOT NULL,
    repeatable boolean DEFAULT false NOT NULL,
    indicator_1 character varying,
    indicator_2 character varying,
    material_type character varying,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.biblio_form_datafields OWNER TO postgres;

--
-- Name: biblio_form_subfields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.biblio_form_subfields (
    datafield character(3) NOT NULL,
    subfield character(1) NOT NULL,
    collapsed boolean DEFAULT false NOT NULL,
    repeatable boolean DEFAULT false NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer,
    autocomplete_type character varying DEFAULT 'disabled'::character varying NOT NULL
);


ALTER TABLE single.biblio_form_subfields OWNER TO postgres;

--
-- Name: biblio_holdings; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.biblio_holdings (
    id integer NOT NULL,
    record_id integer NOT NULL,
    iso2709 text NOT NULL,
    database character varying(10) DEFAULT 'main'::character varying NOT NULL,
    accession_number character varying NOT NULL,
    location_d character varying,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer,
    material character varying(20),
    availability character varying DEFAULT 'available'::character varying NOT NULL,
    label_printed boolean DEFAULT false
);


ALTER TABLE single.biblio_holdings OWNER TO postgres;

--
-- Name: biblio_holdings_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.biblio_holdings_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.biblio_holdings_id_seq OWNER TO postgres;

--
-- Name: biblio_holdings_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.biblio_holdings_id_seq OWNED BY single.biblio_holdings.id;


--
-- Name: biblio_idx_autocomplete; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.biblio_idx_autocomplete (
    id integer NOT NULL,
    datafield character(3) NOT NULL,
    subfield character(1) NOT NULL,
    word character varying NOT NULL,
    phrase character varying NOT NULL,
    record_id integer
);


ALTER TABLE single.biblio_idx_autocomplete OWNER TO postgres;

--
-- Name: biblio_idx_autocomplete_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.biblio_idx_autocomplete_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.biblio_idx_autocomplete_id_seq OWNER TO postgres;

--
-- Name: biblio_idx_autocomplete_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.biblio_idx_autocomplete_id_seq OWNED BY single.biblio_idx_autocomplete.id;


--
-- Name: biblio_idx_fields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.biblio_idx_fields (
    record_id integer NOT NULL,
    indexing_group_id integer NOT NULL,
    word character varying NOT NULL,
    datafield integer NOT NULL
);


ALTER TABLE single.biblio_idx_fields OWNER TO postgres;

--
-- Name: biblio_idx_sort; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.biblio_idx_sort (
    record_id integer NOT NULL,
    indexing_group_id integer NOT NULL,
    phrase character varying,
    ignore_chars_count integer
);


ALTER TABLE single.biblio_idx_sort OWNER TO postgres;

--
-- Name: biblio_indexing_groups; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.biblio_indexing_groups (
    id integer NOT NULL,
    translation_key character varying NOT NULL,
    datafields text,
    sortable boolean DEFAULT false NOT NULL,
    default_sort boolean DEFAULT false NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.biblio_indexing_groups OWNER TO postgres;

--
-- Name: biblio_indexing_groups_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.biblio_indexing_groups_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.biblio_indexing_groups_id_seq OWNER TO postgres;

--
-- Name: biblio_indexing_groups_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.biblio_indexing_groups_id_seq OWNED BY single.biblio_indexing_groups.id;


--
-- Name: biblio_records; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.biblio_records (
    id integer NOT NULL,
    iso2709 text NOT NULL,
    material character varying(20),
    database character varying(10) DEFAULT 'main'::character varying NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.biblio_records OWNER TO postgres;

--
-- Name: biblio_records_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.biblio_records_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.biblio_records_id_seq OWNER TO postgres;

--
-- Name: biblio_records_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.biblio_records_id_seq OWNED BY single.biblio_records.id;


--
-- Name: biblio_search_results; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.biblio_search_results (
    search_id integer NOT NULL,
    indexing_group_id integer NOT NULL,
    record_id integer NOT NULL
);


ALTER TABLE single.biblio_search_results OWNER TO postgres;

--
-- Name: biblio_searches; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.biblio_searches (
    id integer NOT NULL,
    parameters text NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer
);


ALTER TABLE single.biblio_searches OWNER TO postgres;

--
-- Name: biblio_searches_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.biblio_searches_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.biblio_searches_id_seq OWNER TO postgres;

--
-- Name: biblio_searches_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.biblio_searches_id_seq OWNED BY single.biblio_searches.id;


--
-- Name: configurations; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.configurations (
    key character varying NOT NULL,
    value character varying NOT NULL,
    type character varying DEFAULT 'string'::character varying NOT NULL,
    required boolean DEFAULT false NOT NULL,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.configurations OWNER TO postgres;

--
-- Name: digital_media; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.digital_media (
    id integer NOT NULL,
    name character varying,
    blob oid NOT NULL,
    content_type character varying,
    size bigint,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer
);


ALTER TABLE single.digital_media OWNER TO postgres;

--
-- Name: digital_media_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.digital_media_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.digital_media_id_seq OWNER TO postgres;

--
-- Name: digital_media_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.digital_media_id_seq OWNED BY single.digital_media.id;


--
-- Name: holding_creation_counter; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.holding_creation_counter (
    id integer NOT NULL,
    user_name character varying(255) NOT NULL,
    user_login character varying(100),
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer NOT NULL
);


ALTER TABLE single.holding_creation_counter OWNER TO postgres;

--
-- Name: holding_creation_counter_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.holding_creation_counter_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.holding_creation_counter_id_seq OWNER TO postgres;

--
-- Name: holding_creation_counter_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.holding_creation_counter_id_seq OWNED BY single.holding_creation_counter.id;


--
-- Name: holding_form_datafields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.holding_form_datafields (
    datafield character(3) NOT NULL,
    collapsed boolean DEFAULT false NOT NULL,
    repeatable boolean DEFAULT false NOT NULL,
    indicator_1 character varying,
    indicator_2 character varying,
    material_type character varying,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.holding_form_datafields OWNER TO postgres;

--
-- Name: holding_form_subfields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.holding_form_subfields (
    datafield character(3) NOT NULL,
    subfield character(1) NOT NULL,
    collapsed boolean DEFAULT false NOT NULL,
    repeatable boolean DEFAULT false NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer,
    autocomplete_type character varying DEFAULT 'disabled'::character varying NOT NULL
);


ALTER TABLE single.holding_form_subfields OWNER TO postgres;

--
-- Name: lending_fines; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.lending_fines (
    id integer NOT NULL,
    lending_id integer NOT NULL,
    user_id integer NOT NULL,
    fine_value real NOT NULL,
    payment_date timestamp without time zone,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer
);


ALTER TABLE single.lending_fines OWNER TO postgres;

--
-- Name: lending_fines_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.lending_fines_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.lending_fines_id_seq OWNER TO postgres;

--
-- Name: lending_fines_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.lending_fines_id_seq OWNED BY single.lending_fines.id;


--
-- Name: lendings; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.lendings (
    id integer NOT NULL,
    holding_id integer NOT NULL,
    user_id integer NOT NULL,
    previous_lending_id integer,
    expected_return_date timestamp without time zone,
    return_date timestamp without time zone,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer
);


ALTER TABLE single.lendings OWNER TO postgres;

--
-- Name: lendings_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.lendings_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.lendings_id_seq OWNER TO postgres;

--
-- Name: lendings_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.lendings_id_seq OWNED BY single.lendings.id;


--
-- Name: logins; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.logins (
    id integer NOT NULL,
    login character varying NOT NULL,
    employee boolean DEFAULT false NOT NULL,
    password text NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.logins OWNER TO postgres;

--
-- Name: logins_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.logins_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.logins_id_seq OWNER TO postgres;

--
-- Name: logins_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.logins_id_seq OWNED BY single.logins.id;


--
-- Name: orders; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.orders (
    id integer NOT NULL,
    info text,
    status character varying,
    invoice_number character varying,
    receipt_date timestamp without time zone DEFAULT now(),
    total_value numeric,
    delivered_quantity integer,
    terms_of_payment character varying,
    deadline_date timestamp without time zone DEFAULT now() NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer,
    quotation_id integer NOT NULL
);


ALTER TABLE single.orders OWNER TO postgres;

--
-- Name: orders_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.orders_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.orders_id_seq OWNER TO postgres;

--
-- Name: orders_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.orders_id_seq OWNED BY single.orders.id;


--
-- Name: permissions; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.permissions (
    login_id integer NOT NULL,
    permission character varying(80) NOT NULL
);


ALTER TABLE single.permissions OWNER TO postgres;

--
-- Name: quotations_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.quotations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.quotations_id_seq OWNER TO postgres;

--
-- Name: quotations; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.quotations (
    id integer DEFAULT nextval('single.quotations_id_seq'::regclass) NOT NULL,
    supplier_id integer NOT NULL,
    response_date timestamp without time zone,
    expiration_date timestamp without time zone,
    delivery_time integer,
    info text,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.quotations OWNER TO postgres;

--
-- Name: request_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.request_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.request_id_seq OWNER TO postgres;

--
-- Name: request_quotation; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.request_quotation (
    request_id integer NOT NULL,
    quotation_id integer NOT NULL,
    quotation_quantity integer,
    unit_value numeric,
    response_quantity integer
);


ALTER TABLE single.request_quotation OWNER TO postgres;

--
-- Name: requests; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.requests (
    id integer DEFAULT nextval('single.request_id_seq'::regclass) NOT NULL,
    requester character varying,
    author character varying,
    item_title character varying,
    item_subtitle character varying,
    edition_number character varying,
    publisher character varying,
    info text,
    status character varying,
    quantity integer,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.requests OWNER TO postgres;

--
-- Name: reservations; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.reservations (
    id integer NOT NULL,
    record_id integer NOT NULL,
    user_id integer NOT NULL,
    expires timestamp without time zone,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer
);


ALTER TABLE single.reservations OWNER TO postgres;

--
-- Name: reservations_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.reservations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.reservations_id_seq OWNER TO postgres;

--
-- Name: reservations_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.reservations_id_seq OWNED BY single.reservations.id;


--
-- Name: supplier_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.supplier_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.supplier_id_seq OWNER TO postgres;

--
-- Name: suppliers; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.suppliers (
    id integer DEFAULT nextval('single.supplier_id_seq'::regclass) NOT NULL,
    trademark character varying NOT NULL,
    supplier_name character varying,
    supplier_number character varying NOT NULL,
    vat_registration_number character varying,
    address character varying,
    address_number character varying,
    address_complement character varying,
    area character varying,
    city character varying,
    state character varying,
    country character varying,
    zip_code character varying,
    telephone_1 character varying,
    telephone_2 character varying,
    telephone_3 character varying,
    telephone_4 character varying,
    contact_1 character varying,
    contact_2 character varying,
    contact_3 character varying,
    contact_4 character varying,
    info character varying,
    url character varying,
    email character varying,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.suppliers OWNER TO postgres;

--
-- Name: translations; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.translations (
    language character varying NOT NULL,
    key character varying NOT NULL,
    text text NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer,
    user_created boolean DEFAULT false NOT NULL
);


ALTER TABLE single.translations OWNER TO postgres;

--
-- Name: users; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.users (
    id integer NOT NULL,
    name character varying NOT NULL,
    type integer,
    photo_id character varying,
    status character varying NOT NULL,
    login_id integer,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer,
    user_card_printed boolean DEFAULT false,
    name_ascii character varying
);


ALTER TABLE single.users OWNER TO postgres;

--
-- Name: users_fields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.users_fields (
    key character varying NOT NULL,
    type character varying NOT NULL,
    required boolean DEFAULT false NOT NULL,
    max_length integer DEFAULT 0 NOT NULL,
    sort_order integer,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.users_fields OWNER TO postgres;

--
-- Name: users_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.users_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.users_id_seq OWNER TO postgres;

--
-- Name: users_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.users_id_seq OWNED BY single.users.id;


--
-- Name: users_types; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.users_types (
    id integer NOT NULL,
    name character varying NOT NULL,
    description character varying,
    lending_limit integer,
    reservation_limit integer,
    lending_time_limit integer,
    reservation_time_limit integer,
    fine_value real DEFAULT 0.00 NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.users_types OWNER TO postgres;

--
-- Name: users_types_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.users_types_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.users_types_id_seq OWNER TO postgres;

--
-- Name: users_types_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.users_types_id_seq OWNED BY single.users_types.id;


--
-- Name: users_values; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.users_values (
    user_id integer NOT NULL,
    key character varying NOT NULL,
    value character varying NOT NULL,
    ascii character varying
);


ALTER TABLE single.users_values OWNER TO postgres;

--
-- Name: vocabulary_brief_formats; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.vocabulary_brief_formats (
    datafield character(3) NOT NULL,
    format text NOT NULL,
    sort_order integer,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.vocabulary_brief_formats OWNER TO postgres;

--
-- Name: vocabulary_form_datafields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.vocabulary_form_datafields (
    datafield character(3) NOT NULL,
    collapsed boolean DEFAULT false NOT NULL,
    repeatable boolean DEFAULT false NOT NULL,
    indicator_1 character varying,
    indicator_2 character varying,
    material_type character varying,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.vocabulary_form_datafields OWNER TO postgres;

--
-- Name: vocabulary_form_subfields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.vocabulary_form_subfields (
    datafield character(3) NOT NULL,
    subfield character(1) NOT NULL,
    collapsed boolean DEFAULT false NOT NULL,
    repeatable boolean DEFAULT false NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer,
    autocomplete_type character varying DEFAULT 'disabled'::character varying NOT NULL
);


ALTER TABLE single.vocabulary_form_subfields OWNER TO postgres;

--
-- Name: vocabulary_idx_autocomplete; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.vocabulary_idx_autocomplete (
    id integer NOT NULL,
    datafield character(3) NOT NULL,
    subfield character(1) NOT NULL,
    word character varying NOT NULL,
    phrase character varying NOT NULL,
    record_id integer
);


ALTER TABLE single.vocabulary_idx_autocomplete OWNER TO postgres;

--
-- Name: vocabulary_idx_autocomplete_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.vocabulary_idx_autocomplete_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.vocabulary_idx_autocomplete_id_seq OWNER TO postgres;

--
-- Name: vocabulary_idx_autocomplete_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.vocabulary_idx_autocomplete_id_seq OWNED BY single.vocabulary_idx_autocomplete.id;


--
-- Name: vocabulary_idx_fields; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.vocabulary_idx_fields (
    record_id integer NOT NULL,
    indexing_group_id integer NOT NULL,
    word character varying NOT NULL,
    datafield integer NOT NULL
);


ALTER TABLE single.vocabulary_idx_fields OWNER TO postgres;

--
-- Name: vocabulary_idx_sort; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.vocabulary_idx_sort (
    record_id integer NOT NULL,
    indexing_group_id integer NOT NULL,
    phrase character varying,
    ignore_chars_count integer
);


ALTER TABLE single.vocabulary_idx_sort OWNER TO postgres;

--
-- Name: vocabulary_indexing_groups; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.vocabulary_indexing_groups (
    id integer NOT NULL,
    translation_key character varying NOT NULL,
    datafields text,
    sortable boolean DEFAULT false NOT NULL,
    default_sort boolean DEFAULT false NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.vocabulary_indexing_groups OWNER TO postgres;

--
-- Name: vocabulary_indexing_groups_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.vocabulary_indexing_groups_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.vocabulary_indexing_groups_id_seq OWNER TO postgres;

--
-- Name: vocabulary_indexing_groups_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.vocabulary_indexing_groups_id_seq OWNED BY single.vocabulary_indexing_groups.id;


--
-- Name: vocabulary_records; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.vocabulary_records (
    id integer NOT NULL,
    iso2709 text NOT NULL,
    material character varying(20),
    database character varying(10) DEFAULT 'main'::character varying NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer,
    modified timestamp without time zone DEFAULT now() NOT NULL,
    modified_by integer
);


ALTER TABLE single.vocabulary_records OWNER TO postgres;

--
-- Name: vocabulary_records_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.vocabulary_records_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.vocabulary_records_id_seq OWNER TO postgres;

--
-- Name: vocabulary_records_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.vocabulary_records_id_seq OWNED BY single.vocabulary_records.id;


--
-- Name: vocabulary_search_results; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.vocabulary_search_results (
    search_id integer NOT NULL,
    indexing_group_id integer NOT NULL,
    record_id integer NOT NULL
);


ALTER TABLE single.vocabulary_search_results OWNER TO postgres;

--
-- Name: vocabulary_searches; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.vocabulary_searches (
    id integer NOT NULL,
    parameters text NOT NULL,
    created timestamp without time zone DEFAULT now() NOT NULL,
    created_by integer
);


ALTER TABLE single.vocabulary_searches OWNER TO postgres;

--
-- Name: vocabulary_searches_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.vocabulary_searches_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.vocabulary_searches_id_seq OWNER TO postgres;

--
-- Name: vocabulary_searches_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.vocabulary_searches_id_seq OWNED BY single.vocabulary_searches.id;


--
-- Name: z3950_addresses; Type: TABLE; Schema: single; Owner: postgres
--

CREATE TABLE single.z3950_addresses (
    id integer NOT NULL,
    name character varying NOT NULL,
    url character varying NOT NULL,
    port integer NOT NULL,
    collection character varying DEFAULT 'default'::character varying NOT NULL
);


ALTER TABLE single.z3950_addresses OWNER TO postgres;

--
-- Name: z3950_addresses_id_seq; Type: SEQUENCE; Schema: single; Owner: postgres
--

CREATE SEQUENCE single.z3950_addresses_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE single.z3950_addresses_id_seq OWNER TO postgres;

--
-- Name: z3950_addresses_id_seq; Type: SEQUENCE OWNED BY; Schema: single; Owner: postgres
--

ALTER SEQUENCE single.z3950_addresses_id_seq OWNED BY single.z3950_addresses.id;


--
-- Name: backups id; Type: DEFAULT; Schema: global; Owner: postgres
--

ALTER TABLE ONLY global.backups ALTER COLUMN id SET DEFAULT nextval('global.backups_id_seq'::regclass);


--
-- Name: logins id; Type: DEFAULT; Schema: global; Owner: postgres
--

ALTER TABLE ONLY global.logins ALTER COLUMN id SET DEFAULT nextval('global.logins_id_seq'::regclass);


--
-- Name: authorities_idx_autocomplete id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_idx_autocomplete ALTER COLUMN id SET DEFAULT nextval('single.authorities_idx_autocomplete_id_seq'::regclass);


--
-- Name: authorities_indexing_groups id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_indexing_groups ALTER COLUMN id SET DEFAULT nextval('single.authorities_indexing_groups_id_seq'::regclass);


--
-- Name: authorities_records id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_records ALTER COLUMN id SET DEFAULT nextval('single.authorities_records_id_seq'::regclass);


--
-- Name: authorities_searches id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_searches ALTER COLUMN id SET DEFAULT nextval('single.authorities_searches_id_seq'::regclass);


--
-- Name: backups id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.backups ALTER COLUMN id SET DEFAULT nextval('single.backups_id_seq'::regclass);


--
-- Name: biblio_holdings id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_holdings ALTER COLUMN id SET DEFAULT nextval('single.biblio_holdings_id_seq'::regclass);


--
-- Name: biblio_idx_autocomplete id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_idx_autocomplete ALTER COLUMN id SET DEFAULT nextval('single.biblio_idx_autocomplete_id_seq'::regclass);


--
-- Name: biblio_indexing_groups id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_indexing_groups ALTER COLUMN id SET DEFAULT nextval('single.biblio_indexing_groups_id_seq'::regclass);


--
-- Name: biblio_records id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_records ALTER COLUMN id SET DEFAULT nextval('single.biblio_records_id_seq'::regclass);


--
-- Name: biblio_searches id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_searches ALTER COLUMN id SET DEFAULT nextval('single.biblio_searches_id_seq'::regclass);


--
-- Name: digital_media id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.digital_media ALTER COLUMN id SET DEFAULT nextval('single.digital_media_id_seq'::regclass);


--
-- Name: holding_creation_counter id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.holding_creation_counter ALTER COLUMN id SET DEFAULT nextval('single.holding_creation_counter_id_seq'::regclass);


--
-- Name: lending_fines id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.lending_fines ALTER COLUMN id SET DEFAULT nextval('single.lending_fines_id_seq'::regclass);


--
-- Name: lendings id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.lendings ALTER COLUMN id SET DEFAULT nextval('single.lendings_id_seq'::regclass);


--
-- Name: logins id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.logins ALTER COLUMN id SET DEFAULT nextval('single.logins_id_seq'::regclass);


--
-- Name: orders id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.orders ALTER COLUMN id SET DEFAULT nextval('single.orders_id_seq'::regclass);


--
-- Name: reservations id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.reservations ALTER COLUMN id SET DEFAULT nextval('single.reservations_id_seq'::regclass);


--
-- Name: users id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.users ALTER COLUMN id SET DEFAULT nextval('single.users_id_seq'::regclass);


--
-- Name: users_types id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.users_types ALTER COLUMN id SET DEFAULT nextval('single.users_types_id_seq'::regclass);


--
-- Name: vocabulary_idx_autocomplete id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_idx_autocomplete ALTER COLUMN id SET DEFAULT nextval('single.vocabulary_idx_autocomplete_id_seq'::regclass);


--
-- Name: vocabulary_indexing_groups id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_indexing_groups ALTER COLUMN id SET DEFAULT nextval('single.vocabulary_indexing_groups_id_seq'::regclass);


--
-- Name: vocabulary_records id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_records ALTER COLUMN id SET DEFAULT nextval('single.vocabulary_records_id_seq'::regclass);


--
-- Name: vocabulary_searches id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_searches ALTER COLUMN id SET DEFAULT nextval('single.vocabulary_searches_id_seq'::regclass);


--
-- Name: z3950_addresses id; Type: DEFAULT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.z3950_addresses ALTER COLUMN id SET DEFAULT nextval('single.z3950_addresses_id_seq'::regclass);


--
-- Data for Name: backups; Type: TABLE DATA; Schema: global; Owner: postgres
--

COPY global.backups (id, created, path, schemas, type, scope, downloaded, steps, current_step) FROM stdin;
\.


--
-- Data for Name: configurations; Type: TABLE DATA; Schema: global; Owner: postgres
--

COPY global.configurations (key, value, type, required, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: logins; Type: TABLE DATA; Schema: global; Owner: postgres
--

COPY global.logins (id, login, employee, password, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: schemas; Type: TABLE DATA; Schema: global; Owner: postgres
--

COPY global.schemas (schema, name, disabled) FROM stdin;
\.


--
-- Data for Name: translations; Type: TABLE DATA; Schema: global; Owner: postgres
--

COPY global.translations (language, key, text, created, created_by, modified, modified_by, user_created) FROM stdin;
\.


--
-- Data for Name: versions; Type: TABLE DATA; Schema: global; Owner: postgres
--

COPY global.versions (installed_versions) FROM stdin;
\.


--
-- Data for Name: access_cards; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.access_cards (id, code, status, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: access_control; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.access_control (id, access_card_id, user_id, arrival_time, departure_time, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: authorities_brief_formats; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.authorities_brief_formats (datafield, format, sort_order, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: authorities_form_datafields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.authorities_form_datafields (datafield, collapsed, repeatable, indicator_1, indicator_2, material_type, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: authorities_form_subfields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.authorities_form_subfields (datafield, subfield, collapsed, repeatable, created, created_by, modified, modified_by, autocomplete_type) FROM stdin;
\.


--
-- Data for Name: authorities_idx_autocomplete; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.authorities_idx_autocomplete (id, datafield, subfield, word, phrase, record_id) FROM stdin;
\.


--
-- Data for Name: authorities_idx_fields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.authorities_idx_fields (record_id, indexing_group_id, word, datafield) FROM stdin;
\.


--
-- Data for Name: authorities_idx_sort; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.authorities_idx_sort (record_id, indexing_group_id, phrase, ignore_chars_count) FROM stdin;
\.


--
-- Data for Name: authorities_indexing_groups; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.authorities_indexing_groups (id, translation_key, datafields, sortable, default_sort, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: authorities_records; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.authorities_records (id, iso2709, material, database, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: authorities_search_results; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.authorities_search_results (search_id, indexing_group_id, record_id) FROM stdin;
\.


--
-- Data for Name: authorities_searches; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.authorities_searches (id, parameters, created, created_by) FROM stdin;
\.


--
-- Data for Name: backups; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.backups (id, created, path, schemas, type, scope, downloaded, steps, current_step) FROM stdin;
\.


--
-- Data for Name: biblio_brief_formats; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.biblio_brief_formats (datafield, format, sort_order, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: biblio_form_datafields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.biblio_form_datafields (datafield, collapsed, repeatable, indicator_1, indicator_2, material_type, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: biblio_form_subfields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.biblio_form_subfields (datafield, subfield, collapsed, repeatable, created, created_by, modified, modified_by, autocomplete_type) FROM stdin;
\.


--
-- Data for Name: biblio_holdings; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.biblio_holdings (id, record_id, iso2709, database, accession_number, location_d, created, created_by, modified, modified_by, material, availability, label_printed) FROM stdin;
\.


--
-- Data for Name: biblio_idx_autocomplete; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.biblio_idx_autocomplete (id, datafield, subfield, word, phrase, record_id) FROM stdin;
\.


--
-- Data for Name: biblio_idx_fields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.biblio_idx_fields (record_id, indexing_group_id, word, datafield) FROM stdin;
\.


--
-- Data for Name: biblio_idx_sort; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.biblio_idx_sort (record_id, indexing_group_id, phrase, ignore_chars_count) FROM stdin;
\.


--
-- Data for Name: biblio_indexing_groups; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.biblio_indexing_groups (id, translation_key, datafields, sortable, default_sort, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: biblio_records; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.biblio_records (id, iso2709, material, database, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: biblio_search_results; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.biblio_search_results (search_id, indexing_group_id, record_id) FROM stdin;
\.


--
-- Data for Name: biblio_searches; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.biblio_searches (id, parameters, created, created_by) FROM stdin;
\.


--
-- Data for Name: configurations; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.configurations (key, value, type, required, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: digital_media; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.digital_media (id, name, blob, content_type, size, created, created_by) FROM stdin;
\.


--
-- Data for Name: holding_creation_counter; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.holding_creation_counter (id, user_name, user_login, created, created_by) FROM stdin;
\.


--
-- Data for Name: holding_form_datafields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.holding_form_datafields (datafield, collapsed, repeatable, indicator_1, indicator_2, material_type, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: holding_form_subfields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.holding_form_subfields (datafield, subfield, collapsed, repeatable, created, created_by, modified, modified_by, autocomplete_type) FROM stdin;
\.


--
-- Data for Name: lending_fines; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.lending_fines (id, lending_id, user_id, fine_value, payment_date, created, created_by) FROM stdin;
\.


--
-- Data for Name: lendings; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.lendings (id, holding_id, user_id, previous_lending_id, expected_return_date, return_date, created, created_by) FROM stdin;
\.


--
-- Data for Name: logins; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.logins (id, login, employee, password, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: orders; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.orders (id, info, status, invoice_number, receipt_date, total_value, delivered_quantity, terms_of_payment, deadline_date, created, created_by, modified, modified_by, quotation_id) FROM stdin;
\.


--
-- Data for Name: permissions; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.permissions (login_id, permission) FROM stdin;
\.


--
-- Data for Name: quotations; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.quotations (id, supplier_id, response_date, expiration_date, delivery_time, info, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: request_quotation; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.request_quotation (request_id, quotation_id, quotation_quantity, unit_value, response_quantity) FROM stdin;
\.


--
-- Data for Name: requests; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.requests (id, requester, author, item_title, item_subtitle, edition_number, publisher, info, status, quantity, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: reservations; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.reservations (id, record_id, user_id, expires, created, created_by) FROM stdin;
\.


--
-- Data for Name: suppliers; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.suppliers (id, trademark, supplier_name, supplier_number, vat_registration_number, address, address_number, address_complement, area, city, state, country, zip_code, telephone_1, telephone_2, telephone_3, telephone_4, contact_1, contact_2, contact_3, contact_4, info, url, email, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: translations; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.translations (language, key, text, created, created_by, modified, modified_by, user_created) FROM stdin;
\.


--
-- Data for Name: users; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.users (id, name, type, photo_id, status, login_id, created, created_by, modified, modified_by, user_card_printed, name_ascii) FROM stdin;
\.


--
-- Data for Name: users_fields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.users_fields (key, type, required, max_length, sort_order, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: users_types; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.users_types (id, name, description, lending_limit, reservation_limit, lending_time_limit, reservation_time_limit, fine_value, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: users_values; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.users_values (user_id, key, value, ascii) FROM stdin;
\.


--
-- Data for Name: vocabulary_brief_formats; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.vocabulary_brief_formats (datafield, format, sort_order, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: vocabulary_form_datafields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.vocabulary_form_datafields (datafield, collapsed, repeatable, indicator_1, indicator_2, material_type, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: vocabulary_form_subfields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.vocabulary_form_subfields (datafield, subfield, collapsed, repeatable, created, created_by, modified, modified_by, autocomplete_type) FROM stdin;
\.


--
-- Data for Name: vocabulary_idx_autocomplete; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.vocabulary_idx_autocomplete (id, datafield, subfield, word, phrase, record_id) FROM stdin;
\.


--
-- Data for Name: vocabulary_idx_fields; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.vocabulary_idx_fields (record_id, indexing_group_id, word, datafield) FROM stdin;
\.


--
-- Data for Name: vocabulary_idx_sort; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.vocabulary_idx_sort (record_id, indexing_group_id, phrase, ignore_chars_count) FROM stdin;
\.


--
-- Data for Name: vocabulary_indexing_groups; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.vocabulary_indexing_groups (id, translation_key, datafields, sortable, default_sort, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: vocabulary_records; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.vocabulary_records (id, iso2709, material, database, created, created_by, modified, modified_by) FROM stdin;
\.


--
-- Data for Name: vocabulary_search_results; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.vocabulary_search_results (search_id, indexing_group_id, record_id) FROM stdin;
\.


--
-- Data for Name: vocabulary_searches; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.vocabulary_searches (id, parameters, created, created_by) FROM stdin;
\.


--
-- Data for Name: z3950_addresses; Type: TABLE DATA; Schema: single; Owner: postgres
--

COPY single.z3950_addresses (id, name, url, port, collection) FROM stdin;
\.


--
-- Name: backups_id_seq; Type: SEQUENCE SET; Schema: global; Owner: postgres
--

SELECT pg_catalog.setval('global.backups_id_seq', 1, false);


--
-- Name: logins_id_seq; Type: SEQUENCE SET; Schema: global; Owner: postgres
--

SELECT pg_catalog.setval('global.logins_id_seq', 2, false);


--
-- Name: access_cards_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.access_cards_id_seq', 1, false);


--
-- Name: access_control_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.access_control_id_seq', 1, false);


--
-- Name: authorities_idx_autocomplete_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.authorities_idx_autocomplete_id_seq', 1, false);


--
-- Name: authorities_indexing_groups_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.authorities_indexing_groups_id_seq', 5, false);


--
-- Name: authorities_records_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.authorities_records_id_seq', 1, false);


--
-- Name: authorities_searches_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.authorities_searches_id_seq', 1, false);


--
-- Name: backups_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.backups_id_seq', 1, false);


--
-- Name: biblio_holdings_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.biblio_holdings_id_seq', 20, true);


--
-- Name: biblio_idx_autocomplete_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.biblio_idx_autocomplete_id_seq', 5103, false);


--
-- Name: biblio_indexing_groups_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.biblio_indexing_groups_id_seq', 7, false);


--
-- Name: biblio_records_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.biblio_records_id_seq', 10, true);


--
-- Name: biblio_searches_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.biblio_searches_id_seq', 1, false);


--
-- Name: digital_media_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.digital_media_id_seq', 1, false);


--
-- Name: holding_creation_counter_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.holding_creation_counter_id_seq', 1, false);


--
-- Name: lending_fines_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.lending_fines_id_seq', 1, false);


--
-- Name: lendings_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.lendings_id_seq', 1, false);


--
-- Name: logins_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.logins_id_seq', 2, false);


--
-- Name: orders_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.orders_id_seq', 1, false);


--
-- Name: quotations_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.quotations_id_seq', 1, false);


--
-- Name: request_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.request_id_seq', 1, false);


--
-- Name: reservations_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.reservations_id_seq', 1, false);


--
-- Name: supplier_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.supplier_id_seq', 1, false);


--
-- Name: users_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.users_id_seq', 10, true);


--
-- Name: users_types_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.users_types_id_seq', 3, false);


--
-- Name: vocabulary_idx_autocomplete_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.vocabulary_idx_autocomplete_id_seq', 1, false);


--
-- Name: vocabulary_indexing_groups_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.vocabulary_indexing_groups_id_seq', 5, false);


--
-- Name: vocabulary_records_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.vocabulary_records_id_seq', 1, false);


--
-- Name: vocabulary_searches_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.vocabulary_searches_id_seq', 1, false);


--
-- Name: z3950_addresses_id_seq; Type: SEQUENCE SET; Schema: single; Owner: postgres
--

SELECT pg_catalog.setval('single.z3950_addresses_id_seq', 13, false);


--
-- Name: configurations PK_configurations; Type: CONSTRAINT; Schema: global; Owner: postgres
--

ALTER TABLE ONLY global.configurations
    ADD CONSTRAINT "PK_configurations" PRIMARY KEY (key);


--
-- Name: logins PK_logins; Type: CONSTRAINT; Schema: global; Owner: postgres
--

ALTER TABLE ONLY global.logins
    ADD CONSTRAINT "PK_logins" PRIMARY KEY (id);


--
-- Name: schemas PK_schemas; Type: CONSTRAINT; Schema: global; Owner: postgres
--

ALTER TABLE ONLY global.schemas
    ADD CONSTRAINT "PK_schemas" PRIMARY KEY (schema);


--
-- Name: translations PK_translations; Type: CONSTRAINT; Schema: global; Owner: postgres
--

ALTER TABLE ONLY global.translations
    ADD CONSTRAINT "PK_translations" PRIMARY KEY (language, key);


--
-- Name: versions PK_versions; Type: CONSTRAINT; Schema: global; Owner: postgres
--

ALTER TABLE ONLY global.versions
    ADD CONSTRAINT "PK_versions" PRIMARY KEY (installed_versions);


--
-- Name: logins UN_logins; Type: CONSTRAINT; Schema: global; Owner: postgres
--

ALTER TABLE ONLY global.logins
    ADD CONSTRAINT "UN_logins" UNIQUE (login);


--
-- Name: access_cards PK_access_cards; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.access_cards
    ADD CONSTRAINT "PK_access_cards" PRIMARY KEY (id);


--
-- Name: access_control PK_access_control; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.access_control
    ADD CONSTRAINT "PK_access_control" PRIMARY KEY (id);


--
-- Name: authorities_brief_formats PK_authorities_brief_formats; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_brief_formats
    ADD CONSTRAINT "PK_authorities_brief_formats" PRIMARY KEY (datafield);


--
-- Name: authorities_form_datafields PK_authorities_form_datafields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_form_datafields
    ADD CONSTRAINT "PK_authorities_form_datafields" PRIMARY KEY (datafield);


--
-- Name: authorities_form_subfields PK_authorities_form_subfields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_form_subfields
    ADD CONSTRAINT "PK_authorities_form_subfields" PRIMARY KEY (datafield, subfield);


--
-- Name: authorities_idx_autocomplete PK_authorities_idx_autocomplete; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_idx_autocomplete
    ADD CONSTRAINT "PK_authorities_idx_autocomplete" PRIMARY KEY (id);


--
-- Name: authorities_idx_fields PK_authorities_idx_fields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_idx_fields
    ADD CONSTRAINT "PK_authorities_idx_fields" PRIMARY KEY (record_id, indexing_group_id, word, datafield);


--
-- Name: authorities_idx_sort PK_authorities_idx_sort; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_idx_sort
    ADD CONSTRAINT "PK_authorities_idx_sort" PRIMARY KEY (record_id, indexing_group_id);


--
-- Name: authorities_indexing_groups PK_authorities_indexing_groups; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_indexing_groups
    ADD CONSTRAINT "PK_authorities_indexing_groups" PRIMARY KEY (id);


--
-- Name: authorities_records PK_authorities_records; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_records
    ADD CONSTRAINT "PK_authorities_records" PRIMARY KEY (id);


--
-- Name: authorities_search_results PK_authorities_search_results; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_search_results
    ADD CONSTRAINT "PK_authorities_search_results" PRIMARY KEY (search_id, indexing_group_id, record_id);


--
-- Name: authorities_searches PK_authorities_searches; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_searches
    ADD CONSTRAINT "PK_authorities_searches" PRIMARY KEY (id);


--
-- Name: backups PK_backups; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.backups
    ADD CONSTRAINT "PK_backups" PRIMARY KEY (id);


--
-- Name: biblio_brief_formats PK_biblio_brief_formats; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_brief_formats
    ADD CONSTRAINT "PK_biblio_brief_formats" PRIMARY KEY (datafield);


--
-- Name: biblio_form_datafields PK_biblio_form_datafields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_form_datafields
    ADD CONSTRAINT "PK_biblio_form_datafields" PRIMARY KEY (datafield);


--
-- Name: biblio_form_subfields PK_biblio_form_subfields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_form_subfields
    ADD CONSTRAINT "PK_biblio_form_subfields" PRIMARY KEY (datafield, subfield);


--
-- Name: biblio_idx_autocomplete PK_biblio_idx_autocomplete; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_idx_autocomplete
    ADD CONSTRAINT "PK_biblio_idx_autocomplete" PRIMARY KEY (id);


--
-- Name: biblio_idx_fields PK_biblio_idx_fields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_idx_fields
    ADD CONSTRAINT "PK_biblio_idx_fields" PRIMARY KEY (record_id, indexing_group_id, word, datafield);


--
-- Name: biblio_idx_sort PK_biblio_idx_sort; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_idx_sort
    ADD CONSTRAINT "PK_biblio_idx_sort" PRIMARY KEY (record_id, indexing_group_id);


--
-- Name: biblio_indexing_groups PK_biblio_indexing_groups; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_indexing_groups
    ADD CONSTRAINT "PK_biblio_indexing_groups" PRIMARY KEY (id);


--
-- Name: biblio_records PK_biblio_records; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_records
    ADD CONSTRAINT "PK_biblio_records" PRIMARY KEY (id);


--
-- Name: biblio_search_results PK_biblio_search_results; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_search_results
    ADD CONSTRAINT "PK_biblio_search_results" PRIMARY KEY (search_id, indexing_group_id, record_id);


--
-- Name: biblio_searches PK_biblio_searches; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_searches
    ADD CONSTRAINT "PK_biblio_searches" PRIMARY KEY (id);


--
-- Name: configurations PK_configurations; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.configurations
    ADD CONSTRAINT "PK_configurations" PRIMARY KEY (key);


--
-- Name: digital_media PK_digital_media; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.digital_media
    ADD CONSTRAINT "PK_digital_media" PRIMARY KEY (id);


--
-- Name: holding_creation_counter PK_holding_creation_counter; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.holding_creation_counter
    ADD CONSTRAINT "PK_holding_creation_counter" PRIMARY KEY (id);


--
-- Name: holding_form_datafields PK_holding_form_datafields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.holding_form_datafields
    ADD CONSTRAINT "PK_holding_form_datafields" PRIMARY KEY (datafield);


--
-- Name: holding_form_subfields PK_holding_form_subfields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.holding_form_subfields
    ADD CONSTRAINT "PK_holding_form_subfields" PRIMARY KEY (datafield, subfield);


--
-- Name: lending_fines PK_lending_fines; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.lending_fines
    ADD CONSTRAINT "PK_lending_fines" PRIMARY KEY (id);


--
-- Name: logins PK_logins; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.logins
    ADD CONSTRAINT "PK_logins" PRIMARY KEY (id);


--
-- Name: orders PK_order; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.orders
    ADD CONSTRAINT "PK_order" PRIMARY KEY (id);


--
-- Name: permissions PK_permissions; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.permissions
    ADD CONSTRAINT "PK_permissions" PRIMARY KEY (login_id, permission);


--
-- Name: quotations PK_quotations; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.quotations
    ADD CONSTRAINT "PK_quotations" PRIMARY KEY (id);


--
-- Name: requests PK_request; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.requests
    ADD CONSTRAINT "PK_request" PRIMARY KEY (id);


--
-- Name: request_quotation PK_request_quotation; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.request_quotation
    ADD CONSTRAINT "PK_request_quotation" PRIMARY KEY (request_id, quotation_id);


--
-- Name: suppliers PK_supplier; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.suppliers
    ADD CONSTRAINT "PK_supplier" PRIMARY KEY (id);


--
-- Name: translations PK_translations; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.translations
    ADD CONSTRAINT "PK_translations" PRIMARY KEY (language, key);


--
-- Name: users_fields PK_users_fields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.users_fields
    ADD CONSTRAINT "PK_users_fields" PRIMARY KEY (key);


--
-- Name: users_types PK_users_types; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.users_types
    ADD CONSTRAINT "PK_users_types" PRIMARY KEY (id);


--
-- Name: users_values PK_users_values; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.users_values
    ADD CONSTRAINT "PK_users_values" PRIMARY KEY (user_id, key);


--
-- Name: vocabulary_brief_formats PK_vocabulary_brief_formats; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_brief_formats
    ADD CONSTRAINT "PK_vocabulary_brief_formats" PRIMARY KEY (datafield);


--
-- Name: vocabulary_form_datafields PK_vocabulary_form_datafields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_form_datafields
    ADD CONSTRAINT "PK_vocabulary_form_datafields" PRIMARY KEY (datafield);


--
-- Name: vocabulary_form_subfields PK_vocabulary_form_subfields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_form_subfields
    ADD CONSTRAINT "PK_vocabulary_form_subfields" PRIMARY KEY (datafield, subfield);


--
-- Name: vocabulary_idx_autocomplete PK_vocabulary_idx_autocomplete; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_idx_autocomplete
    ADD CONSTRAINT "PK_vocabulary_idx_autocomplete" PRIMARY KEY (id);


--
-- Name: vocabulary_idx_fields PK_vocabulary_idx_fields; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_idx_fields
    ADD CONSTRAINT "PK_vocabulary_idx_fields" PRIMARY KEY (record_id, indexing_group_id, word, datafield);


--
-- Name: vocabulary_idx_sort PK_vocabulary_idx_sort; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_idx_sort
    ADD CONSTRAINT "PK_vocabulary_idx_sort" PRIMARY KEY (record_id, indexing_group_id);


--
-- Name: vocabulary_indexing_groups PK_vocabulary_indexing_groups; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_indexing_groups
    ADD CONSTRAINT "PK_vocabulary_indexing_groups" PRIMARY KEY (id);


--
-- Name: vocabulary_records PK_vocabulary_records; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_records
    ADD CONSTRAINT "PK_vocabulary_records" PRIMARY KEY (id);


--
-- Name: vocabulary_search_results PK_vocabulary_search_results; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_search_results
    ADD CONSTRAINT "PK_vocabulary_search_results" PRIMARY KEY (search_id, indexing_group_id, record_id);


--
-- Name: vocabulary_searches PK_vocabulary_searches; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_searches
    ADD CONSTRAINT "PK_vocabulary_searches" PRIMARY KEY (id);


--
-- Name: z3950_addresses PK_z3950_addresses; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.z3950_addresses
    ADD CONSTRAINT "PK_z3950_addresses" PRIMARY KEY (id);


--
-- Name: access_cards UN_access_cards; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.access_cards
    ADD CONSTRAINT "UN_access_cards" UNIQUE (code);


--
-- Name: logins UN_logins; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.logins
    ADD CONSTRAINT "UN_logins" UNIQUE (login);


--
-- Name: biblio_holdings pk_biblio_holdings; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_holdings
    ADD CONSTRAINT pk_biblio_holdings PRIMARY KEY (id);


--
-- Name: lendings pk_lendings; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.lendings
    ADD CONSTRAINT pk_lendings PRIMARY KEY (id);


--
-- Name: reservations pk_reservations; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.reservations
    ADD CONSTRAINT pk_reservations PRIMARY KEY (id);


--
-- Name: users users_pkey; Type: CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);


--
-- Name: FKI_access_control_access_cards; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "FKI_access_control_access_cards" ON single.access_control USING btree (access_card_id);


--
-- Name: FKI_access_control_users; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "FKI_access_control_users" ON single.access_control USING btree (user_id);


--
-- Name: IX_authorities_idx_autocomplete_record_id; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_authorities_idx_autocomplete_record_id" ON single.authorities_idx_autocomplete USING btree (record_id);


--
-- Name: IX_authorities_idx_autocomplete_word; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_authorities_idx_autocomplete_word" ON single.authorities_idx_autocomplete USING btree (datafield, subfield, word varchar_pattern_ops);


--
-- Name: IX_authorities_idx_fields_word; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_authorities_idx_fields_word" ON single.authorities_idx_fields USING btree (word varchar_pattern_ops);


--
-- Name: IX_authorities_search_results; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_authorities_search_results" ON single.authorities_search_results USING btree (search_id, record_id);


--
-- Name: IX_biblio_holdings_accession_number; Type: INDEX; Schema: single; Owner: postgres
--

CREATE UNIQUE INDEX "IX_biblio_holdings_accession_number" ON single.biblio_holdings USING btree (accession_number);


--
-- Name: IX_biblio_holdings_biblio_record; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_biblio_holdings_biblio_record" ON single.biblio_holdings USING btree (record_id, database);


--
-- Name: IX_biblio_holdings_location_d; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_biblio_holdings_location_d" ON single.biblio_holdings USING btree (record_id, location_d);


--
-- Name: IX_biblio_idx_autocomplete_record_id; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_biblio_idx_autocomplete_record_id" ON single.biblio_idx_autocomplete USING btree (record_id);


--
-- Name: IX_biblio_idx_autocomplete_word; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_biblio_idx_autocomplete_word" ON single.biblio_idx_autocomplete USING btree (datafield, subfield, word varchar_pattern_ops);


--
-- Name: IX_biblio_idx_fields_word; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_biblio_idx_fields_word" ON single.biblio_idx_fields USING btree (word varchar_pattern_ops);


--
-- Name: IX_biblio_search_results; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_biblio_search_results" ON single.biblio_search_results USING btree (search_id, record_id);


--
-- Name: IX_users_name; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_users_name" ON single.users USING btree (name varchar_pattern_ops);


--
-- Name: IX_vocabulary_idx_autocomplete_record_id; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_vocabulary_idx_autocomplete_record_id" ON single.vocabulary_idx_autocomplete USING btree (record_id);


--
-- Name: IX_vocabulary_idx_autocomplete_word; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_vocabulary_idx_autocomplete_word" ON single.vocabulary_idx_autocomplete USING btree (datafield, subfield, word varchar_pattern_ops);


--
-- Name: IX_vocabulary_idx_fields_word; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_vocabulary_idx_fields_word" ON single.vocabulary_idx_fields USING btree (word varchar_pattern_ops);


--
-- Name: IX_vocabulary_search_results; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX "IX_vocabulary_search_results" ON single.vocabulary_search_results USING btree (search_id, record_id);


--
-- Name: ix_access_control_departure_time_user_id; Type: INDEX; Schema: single; Owner: postgres
--

CREATE INDEX ix_access_control_departure_time_user_id ON single.access_control USING btree (departure_time, user_id);


--
-- Name: authorities_indexing_groups TRIGGER_clear_authorities_indexing_type; Type: TRIGGER; Schema: single; Owner: postgres
--

CREATE TRIGGER "TRIGGER_clear_authorities_indexing_type" AFTER DELETE ON single.authorities_indexing_groups FOR EACH ROW EXECUTE FUNCTION single.clear_indexing_type('authorities');


--
-- Name: authorities_records TRIGGER_clear_authorities_record; Type: TRIGGER; Schema: single; Owner: postgres
--

CREATE TRIGGER "TRIGGER_clear_authorities_record" AFTER DELETE ON single.authorities_records FOR EACH ROW EXECUTE FUNCTION single.clear_record('authorities');


--
-- Name: biblio_indexing_groups TRIGGER_clear_biblio_indexing_type; Type: TRIGGER; Schema: single; Owner: postgres
--

CREATE TRIGGER "TRIGGER_clear_biblio_indexing_type" AFTER DELETE ON single.biblio_indexing_groups FOR EACH ROW EXECUTE FUNCTION single.clear_indexing_type('biblio');


--
-- Name: biblio_records TRIGGER_clear_biblio_record; Type: TRIGGER; Schema: single; Owner: postgres
--

CREATE TRIGGER "TRIGGER_clear_biblio_record" AFTER DELETE ON single.biblio_records FOR EACH ROW EXECUTE FUNCTION single.clear_record('biblio');


--
-- Name: vocabulary_indexing_groups TRIGGER_clear_vocabulary_indexing_type; Type: TRIGGER; Schema: single; Owner: postgres
--

CREATE TRIGGER "TRIGGER_clear_vocabulary_indexing_type" AFTER DELETE ON single.vocabulary_indexing_groups FOR EACH ROW EXECUTE FUNCTION single.clear_indexing_type('vocabulary');


--
-- Name: vocabulary_records TRIGGER_clear_vocabulary_record; Type: TRIGGER; Schema: single; Owner: postgres
--

CREATE TRIGGER "TRIGGER_clear_vocabulary_record" AFTER DELETE ON single.vocabulary_records FOR EACH ROW EXECUTE FUNCTION single.clear_record('vocabulary');


--
-- Name: digital_media TRIGGER_digital_media_lo; Type: TRIGGER; Schema: single; Owner: postgres
--

CREATE TRIGGER "TRIGGER_digital_media_lo" BEFORE DELETE ON single.digital_media FOR EACH ROW EXECUTE FUNCTION global.unlink();


--
-- Name: access_control FK_access_control_access_cards; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.access_control
    ADD CONSTRAINT "FK_access_control_access_cards" FOREIGN KEY (access_card_id) REFERENCES single.access_cards(id) ON DELETE CASCADE;


--
-- Name: access_control FK_access_control_users; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.access_control
    ADD CONSTRAINT "FK_access_control_users" FOREIGN KEY (user_id) REFERENCES single.users(id) ON DELETE CASCADE;


--
-- Name: authorities_form_subfields FK_authorities_form_subfields_authorities_form_datafields; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.authorities_form_subfields
    ADD CONSTRAINT "FK_authorities_form_subfields_authorities_form_datafields" FOREIGN KEY (datafield) REFERENCES single.authorities_form_datafields(datafield) ON DELETE CASCADE;


--
-- Name: biblio_form_subfields FK_biblio_form_subfields_biblio_form_datafields; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_form_subfields
    ADD CONSTRAINT "FK_biblio_form_subfields_biblio_form_datafields" FOREIGN KEY (datafield) REFERENCES single.biblio_form_datafields(datafield) ON DELETE CASCADE;


--
-- Name: holding_form_subfields FK_holding_form_subfields_holding_form_datafields; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.holding_form_subfields
    ADD CONSTRAINT "FK_holding_form_subfields_holding_form_datafields" FOREIGN KEY (datafield) REFERENCES single.holding_form_datafields(datafield) ON DELETE CASCADE;


--
-- Name: lending_fines FK_lending_fines_lendings; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.lending_fines
    ADD CONSTRAINT "FK_lending_fines_lendings" FOREIGN KEY (lending_id) REFERENCES single.lendings(id) ON DELETE CASCADE;


--
-- Name: lending_fines FK_lending_fines_users; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.lending_fines
    ADD CONSTRAINT "FK_lending_fines_users" FOREIGN KEY (user_id) REFERENCES single.users(id) ON DELETE CASCADE;


--
-- Name: orders FK_orders_quotations; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.orders
    ADD CONSTRAINT "FK_orders_quotations" FOREIGN KEY (quotation_id) REFERENCES single.quotations(id) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: permissions FK_permissions_logins; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.permissions
    ADD CONSTRAINT "FK_permissions_logins" FOREIGN KEY (login_id) REFERENCES single.logins(id) ON DELETE CASCADE;


--
-- Name: quotations FK_quotations_suppliers; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.quotations
    ADD CONSTRAINT "FK_quotations_suppliers" FOREIGN KEY (supplier_id) REFERENCES single.suppliers(id) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: request_quotation FK_request_quotation_quotations; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.request_quotation
    ADD CONSTRAINT "FK_request_quotation_quotations" FOREIGN KEY (quotation_id) REFERENCES single.quotations(id) ON DELETE CASCADE;


--
-- Name: request_quotation FK_request_quotation_requests; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.request_quotation
    ADD CONSTRAINT "FK_request_quotation_requests" FOREIGN KEY (request_id) REFERENCES single.requests(id) ON DELETE CASCADE;


--
-- Name: users_values FK_users_values_users; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.users_values
    ADD CONSTRAINT "FK_users_values_users" FOREIGN KEY (user_id) REFERENCES single.users(id) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: users_values FK_users_values_users_fields; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.users_values
    ADD CONSTRAINT "FK_users_values_users_fields" FOREIGN KEY (key) REFERENCES single.users_fields(key) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: vocabulary_form_subfields FK_vocabulary_form_subfields_vocabulary_form_datafields; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.vocabulary_form_subfields
    ADD CONSTRAINT "FK_vocabulary_form_subfields_vocabulary_form_datafields" FOREIGN KEY (datafield) REFERENCES single.vocabulary_form_datafields(datafield) ON DELETE CASCADE;


--
-- Name: biblio_holdings fk_biblio_holdings_biblio_records; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.biblio_holdings
    ADD CONSTRAINT fk_biblio_holdings_biblio_records FOREIGN KEY (record_id) REFERENCES single.biblio_records(id) ON DELETE CASCADE;


--
-- Name: lendings fk_lendings_biblio_holdings; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.lendings
    ADD CONSTRAINT fk_lendings_biblio_holdings FOREIGN KEY (holding_id) REFERENCES single.biblio_holdings(id) ON DELETE CASCADE;


--
-- Name: lendings fk_lendings_lendings; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.lendings
    ADD CONSTRAINT fk_lendings_lendings FOREIGN KEY (previous_lending_id) REFERENCES single.lendings(id) ON DELETE CASCADE;


--
-- Name: lendings fk_lendings_users; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.lendings
    ADD CONSTRAINT fk_lendings_users FOREIGN KEY (user_id) REFERENCES single.users(id) ON DELETE CASCADE;


--
-- Name: reservations fk_lendings_users; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.reservations
    ADD CONSTRAINT fk_lendings_users FOREIGN KEY (user_id) REFERENCES single.users(id) ON DELETE CASCADE;


--
-- Name: reservations fk_reservations_biblio_records; Type: FK CONSTRAINT; Schema: single; Owner: postgres
--

ALTER TABLE ONLY single.reservations
    ADD CONSTRAINT fk_reservations_biblio_records FOREIGN KEY (record_id) REFERENCES single.biblio_records(id) ON DELETE CASCADE;


--
-- PostgreSQL database dump complete
--

\unrestrict FICTICIO

