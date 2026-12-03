-- Initial model of the platform_asset schemas (fresh database only, PostgreSQL >= 16).
-- The server's initializer runs every context's SCHEMA in dependency order in one
-- transaction; see server/src/bootstrap/initial/schema.rs.

-- Asset context: the generated example module.
CREATE SCHEMA platform_asset;
ALTER SCHEMA platform_asset OWNER TO platform_asset_owner;
REVOKE ALL ON SCHEMA platform_asset FROM PUBLIC;
GRANT USAGE ON SCHEMA platform_asset TO platform_api,platform_worker,platform_reader;
CREATE TABLE platform_asset.flare_assets (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text NOT NULL PRIMARY KEY,
    tenant_id character varying(20) NOT NULL,
    code character varying(64) NOT NULL CHECK (length(trim(code)) > 0),
    name character varying(128) NOT NULL CHECK (length(trim(name)) > 0),
    location character varying(128) NOT NULL,
    custodian character varying(64) NOT NULL,
    description character varying(500) NOT NULL,
    quantity integer NOT NULL CHECK (quantity >= 0),
    is_active boolean NOT NULL,
    revision bigint DEFAULT 1 NOT NULL CHECK (revision > 0),
    created_at bigint DEFAULT public.ms_now() NOT NULL,
    updated_at bigint DEFAULT public.ms_now() NOT NULL,
    UNIQUE (tenant_id, code)
);
CREATE INDEX flare_assets_recent ON platform_asset.flare_assets USING btree (tenant_id, created_at DESC, id DESC);
ALTER TABLE platform_asset.flare_assets OWNER TO platform_asset_owner;
REVOKE ALL ON platform_asset.flare_assets FROM PUBLIC;
GRANT SELECT,INSERT,UPDATE,DELETE ON platform_asset.flare_assets TO platform_api,platform_worker;
GRANT SELECT ON platform_asset.flare_assets TO platform_reader;
