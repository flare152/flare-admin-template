-- Initial model of the platform_dictionary schemas (fresh database only, PostgreSQL >= 16).
-- The server's initializer runs every context's SCHEMA in dependency order in one
-- transaction; see server/src/bootstrap/initial/schema.rs.

-- Dictionary context: tenant-scoped option lists and their categories.
CREATE SCHEMA platform_dictionary;
ALTER SCHEMA platform_dictionary OWNER TO platform_dictionary_owner;
REVOKE ALL ON SCHEMA platform_dictionary FROM PUBLIC;
GRANT USAGE ON SCHEMA platform_dictionary TO platform_api,platform_worker,platform_reader;
CREATE TABLE platform_dictionary.flare_dictionary_categories (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text NOT NULL PRIMARY KEY,
    tenant_id character varying(20) NOT NULL,
    code character varying(64) NOT NULL,
    name character varying(128) NOT NULL,
    sort_order integer DEFAULT 0 NOT NULL,
    name_i18n jsonb DEFAULT '{}'::jsonb NOT NULL CHECK (jsonb_typeof(name_i18n) = 'object'),
    UNIQUE (tenant_id, code),
    UNIQUE (tenant_id, id)
);
CREATE TABLE platform_dictionary.flare_dictionaries (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text NOT NULL PRIMARY KEY,
    tenant_id character varying(20) NOT NULL,
    code character varying(64) NOT NULL,
    name character varying(128) NOT NULL,
    description text DEFAULT ''::text NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    category_id character varying(20),
    name_i18n jsonb DEFAULT '{}'::jsonb NOT NULL CHECK (jsonb_typeof(name_i18n) = 'object'),
    description_i18n jsonb DEFAULT '{}'::jsonb NOT NULL CHECK (jsonb_typeof(description_i18n) = 'object'),
    created_at bigint DEFAULT public.ms_now() NOT NULL,
    updated_at bigint DEFAULT public.ms_now() NOT NULL,
    UNIQUE (tenant_id, code),
    UNIQUE (tenant_id, id),
    FOREIGN KEY (tenant_id, category_id) REFERENCES platform_dictionary.flare_dictionary_categories(tenant_id, id)
);
CREATE INDEX flare_dictionaries_category ON platform_dictionary.flare_dictionaries USING btree (tenant_id, category_id);
CREATE TABLE platform_dictionary.flare_dictionary_items (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text NOT NULL PRIMARY KEY,
    tenant_id character varying(20) NOT NULL,
    dictionary_id character varying(20) NOT NULL,
    label character varying(128) NOT NULL,
    value character varying(128) NOT NULL,
    sort_order integer DEFAULT 0 NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    label_i18n jsonb DEFAULT '{}'::jsonb NOT NULL CHECK (jsonb_typeof(label_i18n) = 'object'),
    UNIQUE (dictionary_id, value),
    FOREIGN KEY (tenant_id, dictionary_id) REFERENCES platform_dictionary.flare_dictionaries(tenant_id, id) ON DELETE CASCADE
);
ALTER TABLE platform_dictionary.flare_dictionary_categories OWNER TO platform_dictionary_owner;
ALTER TABLE platform_dictionary.flare_dictionaries OWNER TO platform_dictionary_owner;
ALTER TABLE platform_dictionary.flare_dictionary_items OWNER TO platform_dictionary_owner;
REVOKE ALL ON ALL TABLES IN SCHEMA platform_dictionary FROM PUBLIC;
GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA platform_dictionary TO platform_api,platform_worker;
GRANT SELECT ON ALL TABLES IN SCHEMA platform_dictionary TO platform_reader;
