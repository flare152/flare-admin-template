-- Initial model of the platform_files schemas (fresh database only, PostgreSQL >= 16).
-- The server's initializer runs every context's SCHEMA in dependency order in one
-- transaction; see server/src/bootstrap/initial/schema.rs.

-- Files context: tenant-scoped file metadata with content stored alongside.
CREATE SCHEMA platform_files;
ALTER SCHEMA platform_files OWNER TO platform_files_owner;
REVOKE ALL ON SCHEMA platform_files FROM PUBLIC;
GRANT USAGE ON SCHEMA platform_files TO platform_api,platform_worker,platform_reader;
CREATE TABLE platform_files.flare_files (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text NOT NULL PRIMARY KEY,
    tenant_id character varying(20) NOT NULL,
    name character varying(180) NOT NULL,
    size_bytes bigint NOT NULL CHECK (size_bytes BETWEEN 1 AND 10485760),
    sha256 character varying(64) NOT NULL,
    created_by character varying(20) NOT NULL,
    created_at bigint DEFAULT public.ms_now() NOT NULL,
    updated_at bigint DEFAULT public.ms_now() NOT NULL,
    UNIQUE (tenant_id, id)
);
CREATE INDEX flare_files_recent ON platform_files.flare_files USING btree (tenant_id, created_at DESC, id DESC);
CREATE TABLE platform_files.flare_file_contents (
    tenant_id character varying(20) NOT NULL,
    file_id character varying(20) NOT NULL,
    content bytea NOT NULL,
    PRIMARY KEY (tenant_id, file_id),
    FOREIGN KEY (tenant_id, file_id) REFERENCES platform_files.flare_files(tenant_id, id) ON DELETE CASCADE
);
ALTER TABLE platform_files.flare_files OWNER TO platform_files_owner;
ALTER TABLE platform_files.flare_file_contents OWNER TO platform_files_owner;
REVOKE ALL ON ALL TABLES IN SCHEMA platform_files FROM PUBLIC;
GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA platform_files TO platform_api,platform_worker;
GRANT SELECT ON ALL TABLES IN SCHEMA platform_files TO platform_reader;
