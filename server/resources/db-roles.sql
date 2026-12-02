-- Platform database roles (v4 R4), cluster-wide and idempotent. `flare-console db-roles` prints
-- this file, the only source of the role SQL, for an administrator to run before the platform
-- initializer (scripts/platform_db.py does so for test and development servers). The
-- initializer never creates roles; the initial schema references these.
--
-- platform_<context>_owner: NOLOGIN, owns its context schema and every object in it.
-- platform_api, platform_worker, platform_reader, platform_migrate: LOGIN without a password (no scram secret, so
-- no authentication) and without CONNECT. Existing login roles act as them through membership
-- until the installer gives them passwords and moves the connection strings to them (R6-2).
-- The API and the worker connect as different logins; platform_reader only SELECTs (query routes).
-- platform_migrate is a member of every owner (INHERIT and SET), so the migrator can create a
-- context schema and objects owned by that context.
--
-- A role that exists is kept and only a deviating attribute is reset; passwords are never
-- touched, so a second run changes nothing.
DO $roles$
DECLARE
    owners CONSTANT text[] := ARRAY[
        'platform_kernel_owner', 'platform_iam_owner', 'platform_catalog_owner',
        'platform_audit_owner', 'platform_notices_owner', 'platform_dictionary_owner',
        'platform_files_owner', 'platform_asset_owner'];
    logins CONSTANT text[] := ARRAY['platform_api', 'platform_worker', 'platform_reader', 'platform_migrate'];
    role_name text;
BEGIN
    IF current_setting('server_version_num')::int < 160000 THEN
        RAISE EXCEPTION 'platform database roles need PostgreSQL 16 or later (membership INHERIT and SET options)';
    END IF;
    FOREACH role_name IN ARRAY owners LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format('CREATE ROLE %I NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE '
                           'NOREPLICATION NOBYPASSRLS', role_name);
        END IF;
    END LOOP;
    FOREACH role_name IN ARRAY logins LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format('CREATE ROLE %I LOGIN PASSWORD NULL NOSUPERUSER NOCREATEDB '
                           'NOCREATEROLE NOREPLICATION NOBYPASSRLS', role_name);
        END IF;
    END LOOP;
    FOR role_name IN
        SELECT rolname FROM pg_roles
        WHERE rolname = ANY (owners || logins)
          AND (rolsuper OR rolcreatedb OR rolcreaterole OR rolreplication OR rolbypassrls
               OR (rolcanlogin AND rolname = ANY (owners)))
    LOOP
        EXECUTE format('ALTER ROLE %I NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION '
                       'NOBYPASSRLS', role_name)
            || CASE WHEN role_name = ANY (owners) THEN ' NOLOGIN' ELSE '' END;
    END LOOP;
    FOREACH role_name IN ARRAY owners LOOP
        IF NOT EXISTS (
            SELECT 1 FROM pg_auth_members
            WHERE roleid = to_regrole(role_name) AND member = to_regrole('platform_migrate')
              AND inherit_option AND set_option)
        THEN
            EXECUTE format('GRANT %I TO platform_migrate WITH INHERIT TRUE, SET TRUE', role_name);
        END IF;
    END LOOP;
END
$roles$;
