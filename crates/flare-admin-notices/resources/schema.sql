-- Initial model of the platform_notices schemas (fresh database only, PostgreSQL >= 16).
-- The server's initializer runs every context's SCHEMA in dependency order in one
-- transaction; see server/src/bootstrap/initial/schema.rs.

-- Notices context: platform announcements shown to staff.
CREATE SCHEMA platform_notices;
ALTER SCHEMA platform_notices OWNER TO platform_notices_owner;
REVOKE ALL ON SCHEMA platform_notices FROM PUBLIC;
GRANT USAGE ON SCHEMA platform_notices TO platform_api,platform_worker,platform_reader;
CREATE TABLE platform_notices.notices (
    id character varying(20) NOT NULL PRIMARY KEY,
    title text NOT NULL,
    body text DEFAULT ''::text NOT NULL,
    level text DEFAULT 'info'::text NOT NULL CHECK (level = ANY (ARRAY['info'::text, 'warning'::text, 'critical'::text])),
    audience jsonb DEFAULT '"*"'::jsonb NOT NULL,
    starts_at bigint,
    ends_at bigint,
    is_active boolean DEFAULT true NOT NULL,
    created_by text NOT NULL,
    created_at bigint DEFAULT public.ms_now() NOT NULL,
    updated_at bigint DEFAULT public.ms_now() NOT NULL
);
ALTER TABLE platform_notices.notices OWNER TO platform_notices_owner;
CREATE INDEX notices_active ON platform_notices.notices USING btree (is_active, starts_at, ends_at);
REVOKE ALL ON platform_notices.notices FROM PUBLIC;
GRANT SELECT,INSERT,DELETE,UPDATE ON platform_notices.notices TO platform_api,platform_worker;
GRANT SELECT ON platform_notices.notices TO platform_reader;
