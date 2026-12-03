--
-- Flare Platform single initial schema (fresh database only, PostgreSQL >= 16).
-- No prototype data, old SQLx ledger, upgrade or compatibility path.
--

-- Dumped from database version 18.4 (Homebrew)
-- Dumped by pg_dump version 18.4 (Homebrew)

SET LOCAL search_path = pg_catalog,public;
SET LOCAL check_function_bodies = false;
-- Only the one-shot initializer can reach this owner. Ownership transfer of
-- shared helpers requires CREATE here; revoke before the transaction commits.
GRANT CREATE ON SCHEMA public TO platform_kernel_owner;

--
-- Name: platform_audit; Type: SCHEMA; Schema: -; Owner: platform_audit_owner
--

CREATE SCHEMA platform_audit;


ALTER SCHEMA platform_audit OWNER TO platform_audit_owner;

--
-- Name: platform_catalog; Type: SCHEMA; Schema: -; Owner: platform_catalog_owner
--

CREATE SCHEMA platform_catalog;


ALTER SCHEMA platform_catalog OWNER TO platform_catalog_owner;

--
-- Name: platform_iam; Type: SCHEMA; Schema: -; Owner: platform_iam_owner
--

CREATE SCHEMA platform_iam;


ALTER SCHEMA platform_iam OWNER TO platform_iam_owner;

--
-- Name: platform_kernel; Type: SCHEMA; Schema: -; Owner: platform_kernel_owner
--

CREATE SCHEMA platform_kernel;


ALTER SCHEMA platform_kernel OWNER TO platform_kernel_owner;

--
-- Name: platform_audit_read; Type: SCHEMA; Schema: -; Owner: platform_audit_owner
--

CREATE SCHEMA platform_audit_read;


ALTER SCHEMA platform_audit_read OWNER TO platform_audit_owner;

--
-- Name: platform_catalog_read; Type: SCHEMA; Schema: -; Owner: platform_catalog_owner
--

CREATE SCHEMA platform_catalog_read;


ALTER SCHEMA platform_catalog_read OWNER TO platform_catalog_owner;

--
-- Name: platform_iam_read; Type: SCHEMA; Schema: -; Owner: platform_iam_owner
--

CREATE SCHEMA platform_iam_read;


ALTER SCHEMA platform_iam_read OWNER TO platform_iam_owner;

--
-- Name: platform_kernel_read; Type: SCHEMA; Schema: -; Owner: platform_kernel_owner
--

CREATE SCHEMA platform_kernel_read;


ALTER SCHEMA platform_kernel_read OWNER TO platform_kernel_owner;

--
-- Name: pg_trgm; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA public;


--
-- Name: pgcrypto; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS pgcrypto WITH SCHEMA public;


--
-- Name: bound_role_guard(); Type: FUNCTION; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE FUNCTION platform_iam.bound_role_guard() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'platform_iam', 'public'
    AS $$ BEGIN
 IF EXISTS(SELECT 1 FROM platform_iam.role_bindings b WHERE b.role_id=OLD.id AND
   (b.scope_type<>NEW.scope_type OR (NEW.scope_type='tenant' AND b.scope_id IS DISTINCT FROM NEW.tenant_id))) THEN
   RAISE EXCEPTION 'bound role scope cannot move' USING ERRCODE='23514';
 END IF;
 RETURN NEW;
END $$;


ALTER FUNCTION platform_iam.bound_role_guard() OWNER TO platform_iam_owner;

--
-- Name: bound_staff_guard(); Type: FUNCTION; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE FUNCTION platform_iam.bound_staff_guard() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'platform_iam', 'public'
    AS $$ BEGIN
 IF NEW.tenant_id IS NOT NULL AND EXISTS(SELECT 1 FROM platform_iam.role_bindings b
   WHERE b.subject_id=OLD.id AND (b.scope_type='platform' OR b.scope_id IS DISTINCT FROM NEW.tenant_id)) THEN
   RAISE EXCEPTION 'bound staff scope cannot move without removing incompatible bindings' USING ERRCODE='23514';
 END IF;
 RETURN NEW;
END $$;


ALTER FUNCTION platform_iam.bound_staff_guard() OWNER TO platform_iam_owner;

--
-- Name: revoke_employee_sessions(); Type: FUNCTION; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE FUNCTION platform_iam.revoke_employee_sessions() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'platform_iam', 'public'
    AS $$
BEGIN
 IF OLD.password_hash IS DISTINCT FROM NEW.password_hash OR OLD.is_active IS DISTINCT FROM NEW.is_active OR OLD.tenant_id IS DISTINCT FROM NEW.tenant_id THEN
 INSERT INTO flare_auth_session_revocations(jti,expires_at)
  SELECT access_jti,access_expires_at FROM flare_auth_refresh_sessions
  WHERE user_id=NEW.id AND revoked_at IS NULL AND access_expires_at>ms_now()
  ON CONFLICT(jti) DO NOTHING;
 UPDATE flare_auth_refresh_sessions SET revoked_at=ms_now() WHERE user_id=NEW.id AND revoked_at IS NULL;
 UPDATE flare_auth_personal_tokens SET revoked_at=ms_now() WHERE user_id=NEW.id AND revoked_at IS NULL;
 END IF;
 RETURN NEW;
END;
$$;


ALTER FUNCTION platform_iam.revoke_employee_sessions() OWNER TO platform_iam_owner;

--
-- Name: role_binding_guard(); Type: FUNCTION; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE FUNCTION platform_iam.role_binding_guard() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'platform_iam', 'public'
    AS $$
DECLARE role_scope TEXT; role_tenant TEXT; role_builtin TEXT; subject_tenant TEXT;
BEGIN
 SELECT scope_type,tenant_id,builtin_key INTO role_scope,role_tenant,role_builtin FROM platform_iam.flare_iam_roles WHERE id=NEW.role_id FOR SHARE;
 IF NOT FOUND THEN RAISE EXCEPTION 'binding role absent' USING ERRCODE='23503'; END IF;
 SELECT tenant_id INTO subject_tenant FROM platform_iam.flare_iam_employees WHERE id=NEW.subject_id FOR SHARE;
 IF NOT FOUND THEN RAISE EXCEPTION 'binding subject absent' USING ERRCODE='23503'; END IF;
 IF NEW.scope_type<>role_scope OR (role_scope='tenant' AND NEW.scope_id IS DISTINCT FROM role_tenant)
   OR (role_scope='tenant' AND subject_tenant IS NOT NULL AND subject_tenant IS DISTINCT FROM role_tenant)
   OR (role_scope='platform' AND subject_tenant IS NOT NULL) THEN
   RAISE EXCEPTION 'binding scope mismatch' USING ERRCODE='23514';
 END IF;
 IF role_builtin IN ('tenant_owner','platform_admin') AND NEW.expires_at IS NOT NULL THEN
   RAISE EXCEPTION 'owner/administrator must not expire' USING ERRCODE='23514';
 END IF;
 RETURN NEW;
END $$;


ALTER FUNCTION platform_iam.role_binding_guard() OWNER TO platform_iam_owner;

--
-- Name: tombstone_employee_access_tokens(); Type: FUNCTION; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE FUNCTION platform_iam.tombstone_employee_access_tokens() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'platform_iam', 'public'
    AS $$
BEGIN
 INSERT INTO flare_auth_session_revocations(jti,expires_at)
  SELECT access_jti,access_expires_at FROM flare_auth_refresh_sessions
  WHERE user_id=OLD.id AND revoked_at IS NULL AND access_expires_at>ms_now()
  ON CONFLICT(jti) DO NOTHING;
 RETURN OLD;
END;
$$;


ALTER FUNCTION platform_iam.tombstone_employee_access_tokens() OWNER TO platform_iam_owner;

--
-- Name: ms_now(); Type: FUNCTION; Schema: public; Owner: platform_kernel_owner
--

CREATE FUNCTION public.ms_now() RETURNS bigint
    LANGUAGE sql
    AS $$
    SELECT (EXTRACT(EPOCH FROM clock_timestamp()) * 1000)::BIGINT;
$$;


ALTER FUNCTION public.ms_now() OWNER TO platform_kernel_owner;

--
-- Name: update_updated_at_column(); Type: FUNCTION; Schema: public; Owner: platform_kernel_owner
--

CREATE FUNCTION public.update_updated_at_column() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public'
    AS $$
BEGIN
    NEW.updated_at = ms_now();
    RETURN NEW;
END;
$$;


ALTER FUNCTION public.update_updated_at_column() OWNER TO platform_kernel_owner;

SET default_table_access_method = heap;

--
-- Name: consumer_health; Type: TABLE; Schema: platform_kernel; Owner: platform_kernel_owner
--

CREATE TABLE platform_kernel.consumer_health (
    name text NOT NULL,
    recorded bigint DEFAULT 0 NOT NULL,
    rejected bigint DEFAULT 0 NOT NULL,
    last_received_at bigint
);


ALTER TABLE platform_kernel.consumer_health OWNER TO platform_kernel_owner;

--
-- Name: sq_global_numeric_id; Type: SEQUENCE; Schema: public; Owner: platform_kernel_owner
--

CREATE SEQUENCE public.sq_global_numeric_id
    START WITH 1200000000000000001
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.sq_global_numeric_id OWNER TO platform_kernel_owner;

--
-- Name: flare_operation_logs; Type: TABLE; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE TABLE platform_audit.flare_operation_logs (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text CONSTRAINT sys_operation_logs_id_not_null NOT NULL,
    request_id text CONSTRAINT sys_operation_logs_request_id_not_null NOT NULL,
    tenant_id character varying(20),
    actor_id character varying(20),
    actor_name text CONSTRAINT sys_operation_logs_actor_name_not_null NOT NULL,
    method character varying(16) CONSTRAINT sys_operation_logs_method_not_null NOT NULL,
    path text CONSTRAINT sys_operation_logs_path_not_null NOT NULL,
    ip text CONSTRAINT sys_operation_logs_ip_not_null NOT NULL,
    status integer CONSTRAINT sys_operation_logs_status_not_null NOT NULL,
    duration_ms bigint CONSTRAINT sys_operation_logs_duration_ms_not_null NOT NULL,
    created_at bigint DEFAULT public.ms_now() CONSTRAINT sys_operation_logs_created_at_not_null NOT NULL
);


ALTER TABLE platform_audit.flare_operation_logs OWNER TO platform_audit_owner;

--
-- Name: flare_operation_completions; Type: TABLE; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE TABLE platform_audit.flare_operation_completions (
    request_id text NOT NULL,
    status integer NOT NULL,
    duration_ms bigint NOT NULL,
    actor_id character varying(20),
    actor_name text,
    tenant_id character varying(20),
    completed_at bigint DEFAULT public.ms_now() NOT NULL,
    CONSTRAINT flare_operation_completions_status_check CHECK ((status > 0))
);


ALTER TABLE platform_audit.flare_operation_completions OWNER TO platform_audit_owner;

--
-- Name: management_events; Type: TABLE; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE TABLE platform_audit.management_events (
    request_id text NOT NULL,
    event_key text NOT NULL,
    phase text NOT NULL,
    source text NOT NULL,
    payload jsonb NOT NULL,
    tenant_id character varying(20),
    app_id character varying(32),
    received_at bigint DEFAULT public.ms_now() NOT NULL,
    actor_id text,
    at_ms bigint NOT NULL,
    CONSTRAINT management_events_phase_check CHECK ((phase = ANY (ARRAY['request'::text, 'effect'::text, 'result'::text])))
);


ALTER TABLE platform_audit.management_events OWNER TO platform_audit_owner;

--
-- Name: management_requests; Type: TABLE; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE TABLE platform_audit.management_requests (
    request_id text NOT NULL,
    tenant_id character varying(20),
    app_id character varying(32),
    actor_id text,
    first_at bigint NOT NULL
);


ALTER TABLE platform_audit.management_requests OWNER TO platform_audit_owner;

--
-- Name: tenants; Type: TABLE; Schema: platform_catalog; Owner: platform_catalog_owner
--

CREATE TABLE platform_catalog.tenants (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text CONSTRAINT tenants_id_not_null NOT NULL,
    code character varying(64) CONSTRAINT tenants_code_not_null NOT NULL,
    name character varying(128) CONSTRAINT tenants_name_not_null NOT NULL,
    is_active boolean DEFAULT true CONSTRAINT tenants_is_active_not_null NOT NULL,
    settings jsonb DEFAULT '{}'::jsonb CONSTRAINT tenants_settings_not_null NOT NULL,
    created_at bigint DEFAULT public.ms_now() CONSTRAINT tenants_created_at_not_null NOT NULL,
    updated_at bigint DEFAULT public.ms_now() CONSTRAINT tenants_updated_at_not_null NOT NULL,
    revision integer DEFAULT 0 NOT NULL
);


ALTER TABLE platform_catalog.tenants OWNER TO platform_catalog_owner;

--
-- Name: tenant_creations; Type: TABLE; Schema: platform_catalog; Owner: platform_catalog_owner
--

CREATE TABLE platform_catalog.tenant_creations (
    request_key text NOT NULL,
    tenant_id character varying(20) NOT NULL,
    owner_id character varying(20) NOT NULL,
    input jsonb NOT NULL,
    created_by character varying(20) NOT NULL,
    created_at bigint DEFAULT public.ms_now() NOT NULL
);


ALTER TABLE platform_catalog.tenant_creations OWNER TO platform_catalog_owner;

--
-- Name: catalog_state; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.catalog_state (
    singleton boolean DEFAULT true NOT NULL,
    catalog_sha256 text NOT NULL,
    synced_at bigint DEFAULT public.ms_now() NOT NULL,
    CONSTRAINT catalog_state_catalog_sha256_check CHECK ((catalog_sha256 ~ '^[0-9a-f]{64}$'::text)),
    CONSTRAINT catalog_state_singleton_check CHECK (singleton)
);


ALTER TABLE platform_iam.catalog_state OWNER TO platform_iam_owner;

--
-- Name: flare_auth_personal_tokens; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_auth_personal_tokens (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text NOT NULL,
    user_id character varying(20) NOT NULL,
    name character varying(64) NOT NULL,
    token_hash text NOT NULL,
    created_at bigint DEFAULT public.ms_now() NOT NULL,
    expires_at bigint NOT NULL,
    last_used_at bigint,
    revoked_at bigint,
    scope_tenant_id character varying(20),
    CONSTRAINT flare_auth_personal_tokens_check CHECK ((expires_at > created_at)),
    CONSTRAINT flare_auth_personal_tokens_token_hash_check CHECK ((token_hash ~ '^[0-9a-f]{64}$'::text))
);


ALTER TABLE platform_iam.flare_auth_personal_tokens OWNER TO platform_iam_owner;

--
-- Name: flare_auth_refresh_sessions; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_auth_refresh_sessions (
    sid text NOT NULL,
    user_id character varying(20) NOT NULL,
    refresh_hash text NOT NULL,
    csrf_nonce text NOT NULL,
    access_jti text NOT NULL,
    access_expires_at bigint NOT NULL,
    generation bigint DEFAULT 0 NOT NULL,
    created_at bigint DEFAULT public.ms_now() NOT NULL,
    last_rotated_at bigint DEFAULT public.ms_now() NOT NULL,
    revoked_at bigint,
    mfa_credential_id text,
    mfa_verified_at bigint,
    scope_tenant_id character varying(20),
    CONSTRAINT flare_auth_refresh_sessions_access_jti_check CHECK ((access_jti ~ '^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$'::text)),
    CONSTRAINT flare_auth_refresh_sessions_check CHECK ((last_rotated_at >= created_at)),
    CONSTRAINT flare_auth_refresh_sessions_check1 CHECK (((revoked_at IS NULL) OR (revoked_at >= last_rotated_at))),
    CONSTRAINT flare_auth_refresh_sessions_csrf_nonce_check CHECK ((csrf_nonce ~ '^[A-Za-z0-9_-]{43}$'::text)),
    CONSTRAINT flare_auth_refresh_sessions_generation_check CHECK ((generation >= 0)),
    CONSTRAINT flare_auth_refresh_sessions_mfa_verified_at_check CHECK ((mfa_verified_at >= 0)),
    CONSTRAINT flare_auth_refresh_sessions_refresh_hash_check CHECK ((refresh_hash ~ '^[0-9a-f]{64}$'::text)),
    CONSTRAINT flare_auth_refresh_sessions_sid_check CHECK ((sid ~ '^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$'::text)),
    CONSTRAINT flare_staff_mfa_session_pair CHECK (((mfa_verified_at IS NULL) = (mfa_credential_id IS NULL)))
);


ALTER TABLE platform_iam.flare_auth_refresh_sessions OWNER TO platform_iam_owner;

--
-- Name: flare_auth_session_revocations; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_auth_session_revocations (
    jti text NOT NULL,
    expires_at bigint NOT NULL,
    revoked_at bigint DEFAULT public.ms_now() NOT NULL,
    CONSTRAINT flare_auth_session_revocations_jti_check CHECK ((jti ~ '^[A-Za-z0-9_.:-]{1,128}$'::text))
);


ALTER TABLE platform_iam.flare_auth_session_revocations OWNER TO platform_iam_owner;

--
-- Name: flare_iam_employees; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_iam_employees (
    id character varying(20) CONSTRAINT iam_employees_id_not_null NOT NULL,
    tenant_id character varying(20),
    username character varying(128) CONSTRAINT iam_employees_username_not_null NOT NULL,
    password_hash character varying(255) CONSTRAINT iam_employees_password_hash_not_null NOT NULL,
    display_name character varying(255) DEFAULT ''::character varying CONSTRAINT iam_employees_display_name_not_null NOT NULL,
    avatar character varying(2048),
    phone character varying(64),
    email character varying(320),
    attrs jsonb DEFAULT '{}'::jsonb CONSTRAINT iam_employees_attrs_not_null NOT NULL,
    is_active boolean DEFAULT true CONSTRAINT iam_employees_is_active_not_null NOT NULL,
    created_at bigint DEFAULT public.ms_now() CONSTRAINT iam_employees_created_at_not_null NOT NULL,
    updated_at bigint DEFAULT public.ms_now() CONSTRAINT iam_employees_updated_at_not_null NOT NULL
);


ALTER TABLE platform_iam.flare_iam_employees OWNER TO platform_iam_owner;

--
-- Name: flare_iam_permissions; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_iam_permissions (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text CONSTRAINT iam_permissions_id_not_null NOT NULL,
    code character varying(128) CONSTRAINT iam_permissions_code_not_null NOT NULL,
    name character varying(128) CONSTRAINT iam_permissions_name_not_null NOT NULL,
    description text,
    resource_type character varying(16) DEFAULT 'api'::character varying CONSTRAINT iam_permissions_resource_type_not_null NOT NULL,
    parent_code character varying(128),
    route_name character varying(128),
    route_path character varying(256),
    component_path character varying(256),
    icon character varying(64),
    sort_order integer DEFAULT 0 CONSTRAINT iam_permissions_sort_order_not_null NOT NULL,
    visible boolean DEFAULT true CONSTRAINT iam_permissions_visible_not_null NOT NULL,
    api_method character varying(16),
    api_path character varying(256),
    created_at bigint DEFAULT public.ms_now() CONSTRAINT iam_permissions_created_at_not_null NOT NULL,
    updated_at bigint DEFAULT public.ms_now() CONSTRAINT iam_permissions_updated_at_not_null NOT NULL,
    CONSTRAINT chk_iam_permissions_resource_type CHECK (((resource_type)::text = ANY ((ARRAY['menu'::character varying, 'menu_group'::character varying, 'button'::character varying, 'api'::character varying])::text[])))
);


ALTER TABLE platform_iam.flare_iam_permissions OWNER TO platform_iam_owner;

--
-- Name: flare_iam_role_permissions; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_iam_role_permissions (
    role_id character varying(20) CONSTRAINT iam_role_permissions_role_id_not_null NOT NULL,
    permission_id character varying(20) CONSTRAINT iam_role_permissions_permission_id_not_null NOT NULL,
    created_at bigint DEFAULT public.ms_now() CONSTRAINT iam_role_permissions_created_at_not_null NOT NULL,
    updated_at bigint DEFAULT public.ms_now() CONSTRAINT iam_role_permissions_updated_at_not_null NOT NULL
);


ALTER TABLE platform_iam.flare_iam_role_permissions OWNER TO platform_iam_owner;

--
-- Name: flare_iam_roles; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_iam_roles (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text CONSTRAINT iam_roles_id_not_null NOT NULL,
    tenant_id character varying(20),
    code character varying(64) CONSTRAINT iam_roles_code_not_null NOT NULL,
    name character varying(128) CONSTRAINT iam_roles_name_not_null NOT NULL,
    description text,
    created_at bigint DEFAULT public.ms_now() CONSTRAINT iam_roles_created_at_not_null NOT NULL,
    updated_at bigint DEFAULT public.ms_now() CONSTRAINT iam_roles_updated_at_not_null NOT NULL,
    scope_type text DEFAULT 'tenant'::text NOT NULL,
    builtin_key text,
    CONSTRAINT flare_iam_roles_builtin_key_check CHECK ((builtin_key = ANY (ARRAY['platform_admin'::text, 'security_officer'::text, 'platform_auditor'::text, 'tenant_owner'::text, 'tenant_admin'::text, 'viewer'::text]))),
    CONSTRAINT flare_iam_roles_builtin_scope CHECK (((builtin_key IS NULL) OR ((builtin_key = ANY (ARRAY['platform_admin'::text, 'security_officer'::text, 'platform_auditor'::text])) = (scope_type = 'platform'::text)))),
    CONSTRAINT flare_iam_roles_scope CHECK (((scope_type = 'platform'::text) = (tenant_id IS NULL))),
    CONSTRAINT flare_iam_roles_scope_type_check CHECK ((scope_type = ANY (ARRAY['platform'::text, 'tenant'::text])))
);


ALTER TABLE platform_iam.flare_iam_roles OWNER TO platform_iam_owner;

--
-- Name: tenant_permissions; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.tenant_permissions (
    tenant_id character varying(20) CONSTRAINT tenant_permissions_tenant_id_not_null NOT NULL,
    permission_id character varying(20) CONSTRAINT tenant_permissions_permission_id_not_null NOT NULL,
    created_at bigint DEFAULT public.ms_now() CONSTRAINT tenant_permissions_created_at_not_null NOT NULL,
    updated_at bigint DEFAULT public.ms_now() CONSTRAINT tenant_permissions_updated_at_not_null NOT NULL
);


ALTER TABLE platform_iam.tenant_permissions OWNER TO platform_iam_owner;

--
-- Name: flare_login_attempts; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_login_attempts (
    key text CONSTRAINT sys_login_attempts_key_not_null NOT NULL,
    attempts integer CONSTRAINT sys_login_attempts_attempts_not_null NOT NULL,
    window_at bigint CONSTRAINT sys_login_attempts_window_at_not_null NOT NULL
);


ALTER TABLE platform_iam.flare_login_attempts OWNER TO platform_iam_owner;

--
-- Name: flare_login_domains; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_login_domains (
    hostname character varying(253) NOT NULL,
    tenant_id character varying(20) NOT NULL
);


ALTER TABLE platform_iam.flare_login_domains OWNER TO platform_iam_owner;

--
-- Name: flare_role_bundle_state; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_role_bundle_state (
    singleton smallint DEFAULT 1 NOT NULL,
    content_hash text NOT NULL,
    version bigint NOT NULL,
    published_at bigint DEFAULT public.ms_now() NOT NULL,
    CONSTRAINT flare_role_bundle_state_content_hash_check CHECK ((content_hash ~ '^[0-9a-f]{64}$'::text)),
    CONSTRAINT flare_role_bundle_state_singleton_check CHECK ((singleton = 1)),
    CONSTRAINT flare_role_bundle_state_version_check CHECK ((version > 0))
);


ALTER TABLE platform_iam.flare_role_bundle_state OWNER TO platform_iam_owner;

--
-- Name: flare_staff_mfa_challenges; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_staff_mfa_challenges (
    challenge_hash text NOT NULL,
    csrf_hash text NOT NULL,
    user_id character varying(20) NOT NULL,
    scope_tenant_id text,
    credential_id text NOT NULL,
    password_fingerprint text NOT NULL,
    realm_host text NOT NULL,
    attempt_key text NOT NULL,
    created_at bigint NOT NULL,
    expires_at bigint NOT NULL,
    attempts smallint DEFAULT 0 NOT NULL,
    consumed_at bigint,
    CONSTRAINT flare_staff_mfa_challenges_attempts_check CHECK (((attempts >= 0) AND (attempts <= 5))),
    CONSTRAINT flare_staff_mfa_challenges_challenge_hash_check CHECK ((challenge_hash ~ '^[0-9a-f]{64}$'::text)),
    CONSTRAINT flare_staff_mfa_challenges_check CHECK ((expires_at > created_at)),
    CONSTRAINT flare_staff_mfa_challenges_csrf_hash_check CHECK ((csrf_hash ~ '^[0-9a-f]{64}$'::text)),
    CONSTRAINT flare_staff_mfa_challenges_realm_host_check CHECK (((length(realm_host) >= 1) AND (length(realm_host) <= 253)))
);


ALTER TABLE platform_iam.flare_staff_mfa_challenges OWNER TO platform_iam_owner;

--
-- Name: flare_staff_mfa_credentials; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_staff_mfa_credentials (
    user_id character varying(20) NOT NULL,
    credential_id text NOT NULL,
    secret_cipher bytea NOT NULL,
    enabled_at bigint,
    enrollment_sid text,
    enrollment_expires_at bigint,
    failed_attempts smallint DEFAULT 0 NOT NULL,
    locked_until_ms bigint,
    last_observed_ms bigint NOT NULL,
    last_accepted_step bigint,
    CONSTRAINT flare_staff_mfa_credentials_check CHECK ((((enabled_at IS NULL) AND (enrollment_sid IS NOT NULL) AND (enrollment_expires_at IS NOT NULL)) OR ((enabled_at IS NOT NULL) AND (enrollment_sid IS NULL) AND (enrollment_expires_at IS NULL)))),
    CONSTRAINT flare_staff_mfa_credentials_check1 CHECK (((failed_attempts = 5) = (locked_until_ms IS NOT NULL))),
    CONSTRAINT flare_staff_mfa_credentials_failed_attempts_check CHECK (((failed_attempts >= 0) AND (failed_attempts <= 5))),
    CONSTRAINT flare_staff_mfa_credentials_last_accepted_step_check CHECK ((last_accepted_step >= 0)),
    CONSTRAINT flare_staff_mfa_credentials_last_observed_ms_check CHECK ((last_observed_ms >= 0)),
    CONSTRAINT flare_staff_mfa_credentials_secret_cipher_check CHECK ((octet_length(secret_cipher) = 61))
);


ALTER TABLE platform_iam.flare_staff_mfa_credentials OWNER TO platform_iam_owner;

--
-- Name: flare_staff_mfa_recovery; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.flare_staff_mfa_recovery (
    credential_id text NOT NULL,
    code_hash text NOT NULL,
    CONSTRAINT flare_staff_mfa_recovery_code_hash_check CHECK ((code_hash ~ '^[0-9a-f]{64}$'::text))
);


ALTER TABLE platform_iam.flare_staff_mfa_recovery OWNER TO platform_iam_owner;

--
-- Name: id_leases; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.id_leases (
    slot smallint NOT NULL,
    owner uuid,
    until_ms bigint DEFAULT 0 NOT NULL,
    CONSTRAINT id_leases_slot_check CHECK (((slot >= 512) AND (slot <= 1023))),
    CONSTRAINT id_leases_until_ms_check CHECK ((until_ms >= 0))
);


ALTER TABLE platform_iam.id_leases OWNER TO platform_iam_owner;

--
-- Name: role_bindings; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.role_bindings (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text NOT NULL,
    subject_id character varying(20) NOT NULL,
    role_id character varying(20) NOT NULL,
    scope_type text NOT NULL,
    scope_id character varying(20) DEFAULT ''::character varying NOT NULL,
    expires_at bigint,
    created_at bigint DEFAULT public.ms_now() NOT NULL,
    created_by character varying(20),
    CONSTRAINT role_bindings_check CHECK (((scope_type = 'platform'::text) = ((scope_id)::text = ''::text))),
    CONSTRAINT role_bindings_expires_at_check CHECK (((expires_at IS NULL) OR (expires_at > 0))),
    CONSTRAINT role_bindings_scope_type_check CHECK ((scope_type = ANY (ARRAY['platform'::text, 'tenant'::text])))
);


ALTER TABLE platform_iam.role_bindings OWNER TO platform_iam_owner;

--
-- Name: staff_jit_requests; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.staff_jit_requests (
    id text NOT NULL,
    subject_id character varying(20) NOT NULL,
    scope_type text NOT NULL,
    scope_id character varying(20) NOT NULL,
    role_id character varying(20) NOT NULL,
    role_snapshot jsonb NOT NULL,
    duration_minutes smallint NOT NULL,
    reason text NOT NULL,
    credential_id text NOT NULL,
    password_fingerprint text NOT NULL,
    status text DEFAULT 'pending'::text NOT NULL,
    created_at bigint NOT NULL,
    request_expires_at bigint NOT NULL,
    decided_by character varying(20),
    decided_at bigint,
    decision_reason text,
    binding_expires_at bigint,
    CONSTRAINT staff_jit_requests_check CHECK ((request_expires_at > created_at)),
    CONSTRAINT staff_jit_requests_check1 CHECK ((((scope_type = 'platform'::text) AND ((scope_id)::text = ''::text)) OR ((scope_type = 'tenant'::text) AND ((scope_id)::text <> ''::text)))),
    CONSTRAINT staff_jit_requests_check2 CHECK (((status <> 'approved'::text) OR ((binding_expires_at > decided_at) AND ((decided_by)::text <> (subject_id)::text)))),
    CONSTRAINT staff_jit_requests_duration_minutes_check CHECK (((duration_minutes >= 5) AND (duration_minutes <= 60))),
    CONSTRAINT staff_jit_requests_password_fingerprint_check CHECK ((password_fingerprint ~ '^[0-9a-f]{64}$'::text)),
    CONSTRAINT staff_jit_requests_reason_check CHECK (((octet_length(reason) >= 1) AND (octet_length(reason) <= 1024))),
    CONSTRAINT staff_jit_requests_scope_type_check CHECK ((scope_type = ANY (ARRAY['platform'::text, 'tenant'::text]))),
    CONSTRAINT staff_jit_requests_status_check CHECK ((status = ANY (ARRAY['pending'::text, 'approved'::text, 'rejected'::text, 'cancelled'::text, 'expired'::text])))
);


ALTER TABLE platform_iam.staff_jit_requests OWNER TO platform_iam_owner;

--
-- Name: staff_mail_outbox; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.staff_mail_outbox (
    id text NOT NULL,
    subject_id text NOT NULL,
    scope_tenant_id text,
    status text DEFAULT 'pending'::text NOT NULL,
    payload bytea,
    attempts smallint DEFAULT 0 NOT NULL,
    available_at bigint NOT NULL,
    expires_at bigint NOT NULL,
    lease_id text,
    lease_until bigint,
    sent_at bigint,
    CONSTRAINT staff_mail_outbox_attempts_check CHECK (((attempts >= 0) AND (attempts <= 10))),
    CONSTRAINT staff_mail_outbox_check CHECK (((lease_id IS NULL) = (lease_until IS NULL))),
    CONSTRAINT staff_mail_outbox_check1 CHECK (((status = 'pending'::text) = (payload IS NOT NULL))),
    CONSTRAINT staff_mail_outbox_check2 CHECK (((status = 'pending'::text) OR (lease_id IS NULL))),
    CONSTRAINT staff_mail_outbox_payload_check CHECK (((payload IS NULL) OR ((octet_length(payload) >= 30) AND (octet_length(payload) <= 16413)))),
    CONSTRAINT staff_mail_outbox_status_check CHECK ((status = ANY (ARRAY['pending'::text, 'sent'::text, 'cancelled'::text, 'failed'::text])))
);


ALTER TABLE platform_iam.staff_mail_outbox OWNER TO platform_iam_owner;

--
-- Name: staff_mail_quotas; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.staff_mail_quotas (
    key text NOT NULL,
    window_start bigint NOT NULL,
    attempts integer NOT NULL,
    CONSTRAINT staff_mail_quotas_attempts_check CHECK ((attempts > 0)),
    CONSTRAINT staff_mail_quotas_key_check CHECK ((length(key) = 64))
);


ALTER TABLE platform_iam.staff_mail_quotas OWNER TO platform_iam_owner;

--
-- Name: staff_mail_tokens; Type: TABLE; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TABLE platform_iam.staff_mail_tokens (
    id text NOT NULL,
    subject_id text NOT NULL,
    purpose text NOT NULL,
    token_hash text NOT NULL,
    realm text NOT NULL,
    scope_tenant_id text,
    password_fingerprint text NOT NULL,
    email_fingerprint text NOT NULL,
    created_at bigint NOT NULL,
    expires_at bigint NOT NULL,
    consumed_at bigint,
    CONSTRAINT staff_mail_tokens_check CHECK ((expires_at > created_at)),
    CONSTRAINT staff_mail_tokens_email_fingerprint_check CHECK ((length(email_fingerprint) = 64)),
    CONSTRAINT staff_mail_tokens_password_fingerprint_check CHECK ((length(password_fingerprint) = 64)),
    CONSTRAINT staff_mail_tokens_purpose_check CHECK ((purpose = ANY (ARRAY['invite'::text, 'reset'::text]))),
    CONSTRAINT staff_mail_tokens_realm_check CHECK (((length(realm) >= 1) AND (length(realm) <= 253))),
    CONSTRAINT staff_mail_tokens_token_hash_check CHECK ((token_hash ~ '^[0-9a-f]{64}$'::text))
);


ALTER TABLE platform_iam.staff_mail_tokens OWNER TO platform_iam_owner;

--
-- Name: flare_job_runs; Type: TABLE; Schema: platform_kernel; Owner: platform_kernel_owner
--

CREATE TABLE platform_kernel.flare_job_runs (
    id text CONSTRAINT sys_job_runs_id_not_null NOT NULL,
    tenant_id character varying(20) CONSTRAINT sys_job_runs_tenant_id_not_null NOT NULL,
    job_id character varying(20) CONSTRAINT sys_job_runs_job_id_not_null NOT NULL,
    handler text CONSTRAINT sys_job_runs_handler_not_null NOT NULL,
    params jsonb CONSTRAINT sys_job_runs_params_not_null NOT NULL,
    status text CONSTRAINT sys_job_runs_status_not_null NOT NULL,
    trigger_source text CONSTRAINT sys_job_runs_trigger_source_not_null NOT NULL,
    started_at bigint DEFAULT public.ms_now() CONSTRAINT sys_job_runs_started_at_not_null NOT NULL,
    finished_at bigint,
    output jsonb,
    lease_until bigint CONSTRAINT sys_job_runs_lease_until_not_null NOT NULL,
    CONSTRAINT sys_job_runs_status_check CHECK ((status = ANY (ARRAY['running'::text, 'success'::text, 'failed'::text, 'timed_out'::text])))
);


ALTER TABLE platform_kernel.flare_job_runs OWNER TO platform_kernel_owner;

--
-- Name: flare_jobs; Type: TABLE; Schema: platform_kernel; Owner: platform_kernel_owner
--

CREATE TABLE platform_kernel.flare_jobs (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text CONSTRAINT sys_jobs_id_not_null NOT NULL,
    tenant_id character varying(20) CONSTRAINT sys_jobs_tenant_id_not_null NOT NULL,
    name character varying(128) CONSTRAINT sys_jobs_name_not_null NOT NULL,
    handler character varying(128) CONSTRAINT sys_jobs_handler_not_null NOT NULL,
    cron character varying(128) CONSTRAINT sys_jobs_cron_not_null NOT NULL,
    params jsonb DEFAULT '{}'::jsonb CONSTRAINT sys_jobs_params_not_null NOT NULL,
    enabled boolean DEFAULT false CONSTRAINT sys_jobs_enabled_not_null NOT NULL,
    run_requested boolean DEFAULT false CONSTRAINT sys_jobs_run_requested_not_null NOT NULL,
    next_run_at bigint CONSTRAINT sys_jobs_next_run_at_not_null NOT NULL,
    lease_until bigint DEFAULT 0 CONSTRAINT sys_jobs_lease_until_not_null NOT NULL,
    lease_token text,
    created_at bigint DEFAULT public.ms_now() CONSTRAINT sys_jobs_created_at_not_null NOT NULL,
    updated_at bigint DEFAULT public.ms_now() CONSTRAINT sys_jobs_updated_at_not_null NOT NULL,
    tenant_ref character varying(20) GENERATED ALWAYS AS (NULLIF((tenant_id)::text, '*'::text)) STORED,
    CONSTRAINT flare_jobs_handler_scope CHECK ((((tenant_id)::text = '*'::text) = ((handler)::text = ANY ((ARRAY['system.heartbeat'::character varying, 'role_bundle_publish'::character varying, 'iam_retention'::character varying])::text[])))),
    CONSTRAINT flare_jobs_owner_valid CHECK ((((tenant_id)::text = '*'::text) OR ((tenant_id)::text ~ '^[0-9]{1,20}$'::text)))
);


ALTER TABLE platform_kernel.flare_jobs OWNER TO platform_kernel_owner;

--
-- Name: flare_command_idempotency; Type: TABLE; Schema: platform_kernel; Owner: platform_kernel_owner
--

CREATE TABLE platform_kernel.flare_command_idempotency (
    scope text NOT NULL,
    operation text NOT NULL,
    idempotency_key text NOT NULL,
    request_digest text NOT NULL,
    response_status integer,
    response_body jsonb,
    created_at bigint DEFAULT public.ms_now() NOT NULL,
    completed_at bigint,
    CONSTRAINT flare_command_idempotency_key_check CHECK (((length(idempotency_key) >= 1) AND (length(idempotency_key) <= 128))),
    CONSTRAINT flare_command_idempotency_response_check CHECK (((response_status IS NULL) = (response_body IS NULL)))
);


ALTER TABLE platform_kernel.flare_command_idempotency OWNER TO platform_kernel_owner;


CREATE FUNCTION platform_kernel.require_command_response() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO pg_catalog
    AS $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM platform_kernel.flare_command_idempotency AS receipt
        WHERE receipt.scope = NEW.scope
          AND receipt.operation = NEW.operation
          AND receipt.idempotency_key = NEW.idempotency_key
          AND receipt.response_status IS NOT NULL
          AND receipt.completed_at IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'command receipt is missing its response' USING ERRCODE = 'check_violation';
    END IF;
    RETURN NULL;
END;
$$;

ALTER FUNCTION platform_kernel.require_command_response() OWNER TO platform_kernel_owner;

CREATE CONSTRAINT TRIGGER flare_command_response_required
    AFTER INSERT ON platform_kernel.flare_command_idempotency
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
    EXECUTE FUNCTION platform_kernel.require_command_response();

--
-- Name: flare_settings; Type: TABLE; Schema: platform_kernel; Owner: platform_kernel_owner
--

CREATE TABLE platform_kernel.flare_settings (
    scope text NOT NULL,
    tenant_id character varying(20),
    "values" jsonb DEFAULT '{}'::jsonb NOT NULL,
    revision bigint NOT NULL,
    updated_at bigint DEFAULT public.ms_now() NOT NULL,
    CONSTRAINT flare_settings_check CHECK ((scope = (COALESCE(tenant_id, 'global'::character varying))::text)),
    CONSTRAINT flare_settings_revision_check CHECK ((revision > 0))
);


ALTER TABLE platform_kernel.flare_settings OWNER TO platform_kernel_owner;

--
-- Name: operation_log_entries; Type: VIEW; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE VIEW platform_audit.operation_log_entries WITH (security_invoker='true') AS
 SELECT l.id,
    l.request_id,
    COALESCE(c.tenant_id, l.tenant_id) AS tenant_id,
    COALESCE(c.actor_id, l.actor_id) AS actor_id,
    COALESCE(c.actor_name, l.actor_name) AS actor_name,
    l.method,
    l.path,
    l.ip,
    COALESCE(c.status, l.status) AS status,
    COALESCE(c.duration_ms, l.duration_ms) AS duration_ms,
    l.created_at
   FROM (platform_audit.flare_operation_logs l
     LEFT JOIN platform_audit.flare_operation_completions c ON ((c.request_id = l.request_id)));


ALTER VIEW platform_audit.operation_log_entries OWNER TO platform_audit_owner;

--
-- Name: management_request_summaries; Type: VIEW; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE VIEW platform_audit.management_request_summaries WITH (security_invoker='true') AS
 SELECT m.request_id,
    COALESCE(m.tenant_id, ( SELECT max((e.tenant_id)::text) AS max
           FROM platform_audit.management_events e
          WHERE (e.request_id = m.request_id)))::character varying(20) AS tenant_id,
    m.app_id,
    COALESCE(m.actor_id, ( SELECT max(e.actor_id) AS max
           FROM platform_audit.management_events e
          WHERE (e.request_id = m.request_id))) AS actor_id,
    LEAST(m.first_at, ( SELECT min(e.at_ms) AS min
           FROM platform_audit.management_events e
          WHERE (e.request_id = m.request_id))) AS first_at,
    GREATEST(m.first_at, ( SELECT max(e.at_ms) AS max
           FROM platform_audit.management_events e
          WHERE (e.request_id = m.request_id))) AS last_at,
    ( SELECT e.payload
           FROM platform_audit.management_events e
          WHERE ((e.request_id = m.request_id) AND (e.phase = 'request'::text))
          ORDER BY e.at_ms DESC, e.received_at DESC
         LIMIT 1) AS request,
    ( SELECT e.payload
           FROM platform_audit.management_events e
          WHERE ((e.request_id = m.request_id) AND (e.phase = 'result'::text))
          ORDER BY e.at_ms DESC, e.received_at DESC
         LIMIT 1) AS result
   FROM platform_audit.management_requests m;


ALTER VIEW platform_audit.management_request_summaries OWNER TO platform_audit_owner;

--
-- Read contracts: each context's public read views (layout §3 C12). Query views read only these.
--

CREATE VIEW platform_audit_read.operation_logs WITH (security_invoker='true') AS
 SELECT tenant_id
   FROM platform_audit.operation_log_entries;


ALTER VIEW platform_audit_read.operation_logs OWNER TO platform_audit_owner;

CREATE VIEW platform_catalog_read.tenants WITH (security_invoker='true') AS
 SELECT id,
    code,
    name,
    is_active
   FROM platform_catalog.tenants;


ALTER VIEW platform_catalog_read.tenants OWNER TO platform_catalog_owner;

CREATE VIEW platform_iam_read.roles WITH (security_invoker='true') AS
 SELECT id,
    name,
    code,
    builtin_key,
    scope_type,
    tenant_id
   FROM platform_iam.flare_iam_roles;


ALTER VIEW platform_iam_read.roles OWNER TO platform_iam_owner;

CREATE VIEW platform_iam_read.role_bindings WITH (security_invoker='true') AS
 SELECT subject_id,
    role_id,
    scope_type,
    scope_id,
    expires_at
   FROM platform_iam.role_bindings;


ALTER VIEW platform_iam_read.role_bindings OWNER TO platform_iam_owner;

CREATE VIEW platform_iam_read.staff WITH (security_invoker='true') AS
 SELECT id,
    tenant_id,
    is_active
   FROM platform_iam.flare_iam_employees;


ALTER VIEW platform_iam_read.staff OWNER TO platform_iam_owner;

CREATE VIEW platform_kernel_read.jobs WITH (security_invoker='true') AS
 SELECT tenant_id
   FROM platform_kernel.flare_jobs;


ALTER VIEW platform_kernel_read.jobs OWNER TO platform_kernel_owner;

CREATE VIEW platform_kernel_read.job_runs WITH (security_invoker='true') AS
 SELECT tenant_id,
    status,
    started_at
   FROM platform_kernel.flare_job_runs;


ALTER VIEW platform_kernel_read.job_runs OWNER TO platform_kernel_owner;

--
-- Name: consumer_health consumer_health_pkey; Type: CONSTRAINT; Schema: platform_kernel; Owner: platform_kernel_owner
--

ALTER TABLE ONLY platform_kernel.consumer_health
    ADD CONSTRAINT consumer_health_pkey PRIMARY KEY (name);


--
-- Name: flare_operation_completions flare_operation_completions_pkey; Type: CONSTRAINT; Schema: platform_audit; Owner: platform_audit_owner
--

ALTER TABLE ONLY platform_audit.flare_operation_completions
    ADD CONSTRAINT flare_operation_completions_pkey PRIMARY KEY (request_id);


--
-- Name: management_events management_events_pkey; Type: CONSTRAINT; Schema: platform_audit; Owner: platform_audit_owner
--

ALTER TABLE ONLY platform_audit.management_events
    ADD CONSTRAINT management_events_pkey PRIMARY KEY (request_id, event_key);


--
-- Name: management_requests management_requests_pkey; Type: CONSTRAINT; Schema: platform_audit; Owner: platform_audit_owner
--

ALTER TABLE ONLY platform_audit.management_requests
    ADD CONSTRAINT management_requests_pkey PRIMARY KEY (request_id);


--
-- Name: flare_operation_logs sys_operation_logs_pkey; Type: CONSTRAINT; Schema: platform_audit; Owner: platform_audit_owner
--

ALTER TABLE ONLY platform_audit.flare_operation_logs
    ADD CONSTRAINT sys_operation_logs_pkey PRIMARY KEY (id);


--
-- Name: flare_operation_logs sys_operation_logs_request_id_key; Type: CONSTRAINT; Schema: platform_audit; Owner: platform_audit_owner
--

ALTER TABLE ONLY platform_audit.flare_operation_logs
    ADD CONSTRAINT sys_operation_logs_request_id_key UNIQUE (request_id);


--
-- Name: tenants tenants_code_key; Type: CONSTRAINT; Schema: platform_catalog; Owner: platform_catalog_owner
--

ALTER TABLE ONLY platform_catalog.tenants
    ADD CONSTRAINT tenants_code_key UNIQUE (code);


--
-- Name: tenants tenants_pkey; Type: CONSTRAINT; Schema: platform_catalog; Owner: platform_catalog_owner
--

ALTER TABLE ONLY platform_catalog.tenants
    ADD CONSTRAINT tenants_pkey PRIMARY KEY (id);


--
-- Name: tenant_creations tenant_creations_pkey; Type: CONSTRAINT; Schema: platform_catalog; Owner: platform_catalog_owner
--

ALTER TABLE ONLY platform_catalog.tenant_creations
    ADD CONSTRAINT tenant_creations_pkey PRIMARY KEY (request_key);


--
-- Name: catalog_state catalog_state_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.catalog_state
    ADD CONSTRAINT catalog_state_pkey PRIMARY KEY (singleton);


--
-- Name: flare_auth_personal_tokens flare_auth_personal_tokens_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_auth_personal_tokens
    ADD CONSTRAINT flare_auth_personal_tokens_pkey PRIMARY KEY (id);


--
-- Name: flare_auth_personal_tokens flare_auth_personal_tokens_token_hash_key; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_auth_personal_tokens
    ADD CONSTRAINT flare_auth_personal_tokens_token_hash_key UNIQUE (token_hash);


--
-- Name: flare_auth_refresh_sessions flare_auth_refresh_sessions_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_auth_refresh_sessions
    ADD CONSTRAINT flare_auth_refresh_sessions_pkey PRIMARY KEY (sid);


--
-- Name: flare_auth_refresh_sessions flare_auth_refresh_sessions_refresh_hash_key; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_auth_refresh_sessions
    ADD CONSTRAINT flare_auth_refresh_sessions_refresh_hash_key UNIQUE (refresh_hash);


--
-- Name: flare_auth_session_revocations flare_auth_session_revocations_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_auth_session_revocations
    ADD CONSTRAINT flare_auth_session_revocations_pkey PRIMARY KEY (jti);


--
-- Name: flare_login_domains flare_login_domains_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_login_domains
    ADD CONSTRAINT flare_login_domains_pkey PRIMARY KEY (hostname);


--
-- Name: flare_role_bundle_state flare_role_bundle_state_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_role_bundle_state
    ADD CONSTRAINT flare_role_bundle_state_pkey PRIMARY KEY (singleton);


--
-- Name: flare_staff_mfa_challenges flare_staff_mfa_challenges_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_staff_mfa_challenges
    ADD CONSTRAINT flare_staff_mfa_challenges_pkey PRIMARY KEY (challenge_hash);


--
-- Name: flare_staff_mfa_credentials flare_staff_mfa_credentials_credential_id_key; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_staff_mfa_credentials
    ADD CONSTRAINT flare_staff_mfa_credentials_credential_id_key UNIQUE (credential_id);


--
-- Name: flare_staff_mfa_credentials flare_staff_mfa_credentials_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_staff_mfa_credentials
    ADD CONSTRAINT flare_staff_mfa_credentials_pkey PRIMARY KEY (user_id);


--
-- Name: flare_staff_mfa_recovery flare_staff_mfa_recovery_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_staff_mfa_recovery
    ADD CONSTRAINT flare_staff_mfa_recovery_pkey PRIMARY KEY (credential_id, code_hash);


--
-- Name: flare_iam_employees iam_employees_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_iam_employees
    ADD CONSTRAINT iam_employees_pkey PRIMARY KEY (id);


--
-- Name: flare_iam_permissions iam_permissions_code_key; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_iam_permissions
    ADD CONSTRAINT iam_permissions_code_key UNIQUE (code);


--
-- Name: flare_iam_permissions iam_permissions_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_iam_permissions
    ADD CONSTRAINT iam_permissions_pkey PRIMARY KEY (id);


--
-- Name: flare_iam_role_permissions iam_role_permissions_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_iam_role_permissions
    ADD CONSTRAINT iam_role_permissions_pkey PRIMARY KEY (role_id, permission_id);


--
-- Name: flare_iam_roles iam_roles_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_iam_roles
    ADD CONSTRAINT iam_roles_pkey PRIMARY KEY (id);


--
-- Name: flare_iam_roles iam_roles_tenant_id_code_key; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_iam_roles
    ADD CONSTRAINT iam_roles_tenant_id_code_key UNIQUE (tenant_id, code);


--
-- Name: tenant_permissions tenant_permissions_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.tenant_permissions
    ADD CONSTRAINT tenant_permissions_pkey PRIMARY KEY (tenant_id, permission_id);


--
-- Name: id_leases id_leases_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.id_leases
    ADD CONSTRAINT id_leases_pkey PRIMARY KEY (slot);


--
-- Name: role_bindings role_bindings_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.role_bindings
    ADD CONSTRAINT role_bindings_pkey PRIMARY KEY (id);


--
-- Name: role_bindings role_bindings_subject_id_role_id_scope_type_scope_id_key; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.role_bindings
    ADD CONSTRAINT role_bindings_subject_id_role_id_scope_type_scope_id_key UNIQUE (subject_id, role_id, scope_type, scope_id);


--
-- Name: staff_jit_requests staff_jit_requests_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.staff_jit_requests
    ADD CONSTRAINT staff_jit_requests_pkey PRIMARY KEY (id);


--
-- Name: staff_mail_outbox staff_mail_outbox_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.staff_mail_outbox
    ADD CONSTRAINT staff_mail_outbox_pkey PRIMARY KEY (id);


--
-- Name: staff_mail_quotas staff_mail_quotas_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.staff_mail_quotas
    ADD CONSTRAINT staff_mail_quotas_pkey PRIMARY KEY (key);


--
-- Name: staff_mail_tokens staff_mail_tokens_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.staff_mail_tokens
    ADD CONSTRAINT staff_mail_tokens_pkey PRIMARY KEY (id);


--
-- Name: staff_mail_tokens staff_mail_tokens_token_hash_key; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.staff_mail_tokens
    ADD CONSTRAINT staff_mail_tokens_token_hash_key UNIQUE (token_hash);


--
-- Name: flare_login_attempts sys_login_attempts_pkey; Type: CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_login_attempts
    ADD CONSTRAINT sys_login_attempts_pkey PRIMARY KEY (key);


--
-- Name: flare_settings flare_settings_pkey; Type: CONSTRAINT; Schema: platform_kernel; Owner: platform_kernel_owner
--

ALTER TABLE ONLY platform_kernel.flare_settings
    ADD CONSTRAINT flare_settings_pkey PRIMARY KEY (scope);


--
-- Name: flare_settings flare_settings_tenant_id_key; Type: CONSTRAINT; Schema: platform_kernel; Owner: platform_kernel_owner
--

ALTER TABLE ONLY platform_kernel.flare_settings
    ADD CONSTRAINT flare_settings_tenant_id_key UNIQUE (tenant_id);


--
-- Name: flare_job_runs sys_job_runs_pkey; Type: CONSTRAINT; Schema: platform_kernel; Owner: platform_kernel_owner
--

ALTER TABLE ONLY platform_kernel.flare_job_runs
    ADD CONSTRAINT sys_job_runs_pkey PRIMARY KEY (id);


--
-- Name: flare_command_idempotency flare_command_idempotency_pkey; Type: CONSTRAINT; Schema: platform_kernel; Owner: platform_kernel_owner
--

ALTER TABLE ONLY platform_kernel.flare_command_idempotency
    ADD CONSTRAINT flare_command_idempotency_pkey PRIMARY KEY (scope, operation, idempotency_key);


--
-- Name: flare_jobs sys_jobs_pkey; Type: CONSTRAINT; Schema: platform_kernel; Owner: platform_kernel_owner
--

ALTER TABLE ONLY platform_kernel.flare_jobs
    ADD CONSTRAINT sys_jobs_pkey PRIMARY KEY (id);


--
-- Name: flare_jobs sys_jobs_tenant_id_name_key; Type: CONSTRAINT; Schema: platform_kernel; Owner: platform_kernel_owner
--

ALTER TABLE ONLY platform_kernel.flare_jobs
    ADD CONSTRAINT sys_jobs_tenant_id_name_key UNIQUE (tenant_id, name);


--
-- Name: management_critical_login_feed; Type: INDEX; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE INDEX management_critical_login_feed ON platform_audit.management_events USING btree (received_at DESC, request_id DESC) WHERE ((tenant_id IS NULL) AND (app_id IS NULL) AND (phase = 'effect'::text) AND (source = 'platform-iam'::text) AND ((payload ->> 'event'::text) = 'flare.audit.break_glass_login.v1'::text));


--
-- Name: management_requests_scope; Type: INDEX; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE INDEX management_requests_scope ON platform_audit.management_requests USING btree (tenant_id, app_id, request_id);


--
-- Name: sys_operation_logs_tenant_id_created_at_idx; Type: INDEX; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE INDEX sys_operation_logs_tenant_id_created_at_idx ON platform_audit.flare_operation_logs USING btree (tenant_id, created_at DESC);


--
-- Name: flare_auth_personal_tokens_live_name_idx; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE UNIQUE INDEX flare_auth_personal_tokens_live_name_idx ON platform_iam.flare_auth_personal_tokens USING btree (user_id, name) WHERE (revoked_at IS NULL);


--
-- Name: flare_auth_personal_tokens_user_idx; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX flare_auth_personal_tokens_user_idx ON platform_iam.flare_auth_personal_tokens USING btree (user_id);


--
-- Name: flare_auth_refresh_sessions_user_idx; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX flare_auth_refresh_sessions_user_idx ON platform_iam.flare_auth_refresh_sessions USING btree (user_id);


--
-- Name: flare_auth_session_revocations_expires_idx; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX flare_auth_session_revocations_expires_idx ON platform_iam.flare_auth_session_revocations USING btree (expires_at);


--
-- Name: flare_iam_tenant_builtin; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE UNIQUE INDEX flare_iam_tenant_builtin ON platform_iam.flare_iam_roles USING btree (tenant_id, builtin_key) WHERE (builtin_key IS NOT NULL);


--
-- Name: flare_iam_platform_builtin; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE UNIQUE INDEX flare_iam_platform_builtin ON platform_iam.flare_iam_roles USING btree (builtin_key) WHERE ((scope_type = 'platform'::text) AND (builtin_key IS NOT NULL));


--
-- Name: flare_iam_platform_role_code; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE UNIQUE INDEX flare_iam_platform_role_code ON platform_iam.flare_iam_roles USING btree (code) WHERE (scope_type = 'platform'::text);


--
-- Name: flare_iam_platform_staff_username; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE UNIQUE INDEX flare_iam_platform_staff_username ON platform_iam.flare_iam_employees USING btree (lower(btrim((username)::text))) WHERE (tenant_id IS NULL);


--
-- Name: flare_login_attempts_window_at_idx; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX flare_login_attempts_window_at_idx ON platform_iam.flare_login_attempts USING btree (window_at);


--
-- Name: flare_login_domains_tenant_id_idx; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX flare_login_domains_tenant_id_idx ON platform_iam.flare_login_domains USING btree (tenant_id);


--
-- Name: flare_staff_mfa_challenges_user; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX flare_staff_mfa_challenges_user ON platform_iam.flare_staff_mfa_challenges USING btree (user_id, expires_at);


--
-- Name: iam_employees_uq_global_username; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE UNIQUE INDEX iam_employees_uq_global_username ON platform_iam.flare_iam_employees USING btree (lower(TRIM(BOTH FROM username))) WHERE (tenant_id IS NULL);


--
-- Name: iam_employees_uq_tenant_username; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE UNIQUE INDEX iam_employees_uq_tenant_username ON platform_iam.flare_iam_employees USING btree (tenant_id, lower(TRIM(BOTH FROM username))) WHERE (tenant_id IS NOT NULL);


--
-- Name: idx_iam_employees_active; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_iam_employees_active ON platform_iam.flare_iam_employees USING btree (is_active) WHERE is_active;


--
-- Name: idx_iam_employees_tenant; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_iam_employees_tenant ON platform_iam.flare_iam_employees USING btree (tenant_id) WHERE (tenant_id IS NOT NULL);


--
-- Name: idx_iam_employees_username_lower; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_iam_employees_username_lower ON platform_iam.flare_iam_employees USING btree (lower((username)::text));


--
-- Name: idx_iam_permissions_code_trgm; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_iam_permissions_code_trgm ON platform_iam.flare_iam_permissions USING gin (lower((code)::text) public.gin_trgm_ops);


--
-- Name: idx_iam_permissions_name_trgm; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_iam_permissions_name_trgm ON platform_iam.flare_iam_permissions USING gin (lower((name)::text) public.gin_trgm_ops);


--
-- Name: idx_iam_permissions_parent_sort_code; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_iam_permissions_parent_sort_code ON platform_iam.flare_iam_permissions USING btree (parent_code, sort_order, code);


--
-- Name: idx_iam_permissions_resource_type; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_iam_permissions_resource_type ON platform_iam.flare_iam_permissions USING btree (resource_type, sort_order, code);


--
-- Name: idx_iam_permissions_roots_sort_code; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_iam_permissions_roots_sort_code ON platform_iam.flare_iam_permissions USING btree (sort_order, code) WHERE ((parent_code IS NULL) OR ((parent_code)::text = ''::text));


--
-- Name: idx_iam_permissions_route_path_trgm; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_iam_permissions_route_path_trgm ON platform_iam.flare_iam_permissions USING gin (lower((COALESCE(route_path, ''::character varying))::text) public.gin_trgm_ops);


--
-- Name: idx_iam_role_permissions_role; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_iam_role_permissions_role ON platform_iam.flare_iam_role_permissions USING btree (role_id);


--
-- Name: idx_iam_roles_tenant; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_iam_roles_tenant ON platform_iam.flare_iam_roles USING btree (tenant_id);


--
-- Name: idx_tenant_permissions_tenant; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX idx_tenant_permissions_tenant ON platform_iam.tenant_permissions USING btree (tenant_id);


--
-- Name: role_bindings_expiry; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX role_bindings_expiry ON platform_iam.role_bindings USING btree (expires_at) WHERE (expires_at IS NOT NULL);


--
-- Name: role_bindings_subject_scope; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX role_bindings_subject_scope ON platform_iam.role_bindings USING btree (subject_id, scope_type, scope_id);


--
-- Name: staff_jit_one_pending; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE UNIQUE INDEX staff_jit_one_pending ON platform_iam.staff_jit_requests USING btree (subject_id, scope_type, scope_id, role_id) WHERE (status = 'pending'::text);


--
-- Name: staff_jit_scope_recent; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX staff_jit_scope_recent ON platform_iam.staff_jit_requests USING btree (scope_type, scope_id, created_at DESC, id);


--
-- Name: staff_mail_due; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE INDEX staff_mail_due ON platform_iam.staff_mail_outbox USING btree (available_at, id) WHERE (status = 'pending'::text);


--
-- Name: staff_mail_one_live; Type: INDEX; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE UNIQUE INDEX staff_mail_one_live ON platform_iam.staff_mail_tokens USING btree (subject_id, purpose) WHERE (consumed_at IS NULL);


--
-- Name: sys_job_runs_tenant_id_job_id_started_at_idx; Type: INDEX; Schema: platform_kernel; Owner: platform_kernel_owner
--

CREATE INDEX sys_job_runs_tenant_id_job_id_started_at_idx ON platform_kernel.flare_job_runs USING btree (tenant_id, job_id, started_at DESC);


--
-- Name: sys_jobs_next_run_at_idx; Type: INDEX; Schema: platform_kernel; Owner: platform_kernel_owner
--

CREATE INDEX sys_jobs_next_run_at_idx ON platform_kernel.flare_jobs USING btree (next_run_at) WHERE (enabled OR run_requested);


--
-- Name: tenants update_tenants_updated_at; Type: TRIGGER; Schema: platform_catalog; Owner: platform_catalog_owner
--

CREATE TRIGGER update_tenants_updated_at BEFORE UPDATE ON platform_catalog.tenants FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: flare_iam_roles bound_role_guard; Type: TRIGGER; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TRIGGER bound_role_guard BEFORE UPDATE OF scope_type, tenant_id ON platform_iam.flare_iam_roles FOR EACH ROW EXECUTE FUNCTION platform_iam.bound_role_guard();


--
-- Name: flare_iam_employees bound_staff_guard; Type: TRIGGER; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TRIGGER bound_staff_guard BEFORE UPDATE OF tenant_id ON platform_iam.flare_iam_employees FOR EACH ROW EXECUTE FUNCTION platform_iam.bound_staff_guard();


--
-- Name: flare_iam_employees flare_iam_employees_tombstone_access; Type: TRIGGER; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TRIGGER flare_iam_employees_tombstone_access BEFORE DELETE ON platform_iam.flare_iam_employees FOR EACH ROW EXECUTE FUNCTION platform_iam.tombstone_employee_access_tokens();


--
-- Name: flare_iam_employees revoke_employee_sessions; Type: TRIGGER; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TRIGGER revoke_employee_sessions AFTER UPDATE ON platform_iam.flare_iam_employees FOR EACH ROW EXECUTE FUNCTION platform_iam.revoke_employee_sessions();


--
-- Name: role_bindings role_binding_guard; Type: TRIGGER; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TRIGGER role_binding_guard BEFORE INSERT OR UPDATE ON platform_iam.role_bindings FOR EACH ROW EXECUTE FUNCTION platform_iam.role_binding_guard();


--
-- Name: flare_iam_employees update_iam_employees_updated_at; Type: TRIGGER; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TRIGGER update_iam_employees_updated_at BEFORE UPDATE ON platform_iam.flare_iam_employees FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: flare_iam_role_permissions update_iam_role_permissions_updated_at; Type: TRIGGER; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TRIGGER update_iam_role_permissions_updated_at BEFORE UPDATE ON platform_iam.flare_iam_role_permissions FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: flare_iam_roles update_iam_roles_updated_at; Type: TRIGGER; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TRIGGER update_iam_roles_updated_at BEFORE UPDATE ON platform_iam.flare_iam_roles FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: tenant_permissions update_tenant_permissions_updated_at; Type: TRIGGER; Schema: platform_iam; Owner: platform_iam_owner
--

CREATE TRIGGER update_tenant_permissions_updated_at BEFORE UPDATE ON platform_iam.tenant_permissions FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: flare_operation_completions flare_operation_completions_request_id_fkey; Type: FK CONSTRAINT; Schema: platform_audit; Owner: platform_audit_owner
--

ALTER TABLE ONLY platform_audit.flare_operation_completions
    ADD CONSTRAINT flare_operation_completions_request_id_fkey FOREIGN KEY (request_id) REFERENCES platform_audit.flare_operation_logs(request_id);


--
-- Name: management_events management_events_request_id_fkey; Type: FK CONSTRAINT; Schema: platform_audit; Owner: platform_audit_owner
--

ALTER TABLE ONLY platform_audit.management_events
    ADD CONSTRAINT management_events_request_id_fkey FOREIGN KEY (request_id) REFERENCES platform_audit.management_requests(request_id);


--
-- Name: tenant_creations tenant_creations_tenant_id_fkey; Type: FK CONSTRAINT; Schema: platform_catalog; Owner: platform_catalog_owner
--

ALTER TABLE ONLY platform_catalog.tenant_creations
    ADD CONSTRAINT tenant_creations_tenant_id_fkey FOREIGN KEY (tenant_id) REFERENCES platform_catalog.tenants(id);


--
-- Name: flare_auth_personal_tokens flare_auth_personal_tokens_user_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_auth_personal_tokens
    ADD CONSTRAINT flare_auth_personal_tokens_user_id_fkey FOREIGN KEY (user_id) REFERENCES platform_iam.flare_iam_employees(id) ON DELETE CASCADE;


--
-- Name: flare_auth_refresh_sessions flare_auth_refresh_sessions_user_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_auth_refresh_sessions
    ADD CONSTRAINT flare_auth_refresh_sessions_user_id_fkey FOREIGN KEY (user_id) REFERENCES platform_iam.flare_iam_employees(id) ON DELETE CASCADE;


--
-- Name: flare_login_domains flare_login_domains_tenant_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--




--
-- Name: flare_staff_mfa_challenges flare_staff_mfa_challenges_credential_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_staff_mfa_challenges
    ADD CONSTRAINT flare_staff_mfa_challenges_credential_id_fkey FOREIGN KEY (credential_id) REFERENCES platform_iam.flare_staff_mfa_credentials(credential_id) ON DELETE CASCADE;


--
-- Name: flare_staff_mfa_challenges flare_staff_mfa_challenges_user_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_staff_mfa_challenges
    ADD CONSTRAINT flare_staff_mfa_challenges_user_id_fkey FOREIGN KEY (user_id) REFERENCES platform_iam.flare_iam_employees(id) ON DELETE CASCADE;


--
-- Name: flare_staff_mfa_credentials flare_staff_mfa_credentials_user_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_staff_mfa_credentials
    ADD CONSTRAINT flare_staff_mfa_credentials_user_id_fkey FOREIGN KEY (user_id) REFERENCES platform_iam.flare_iam_employees(id) ON DELETE CASCADE;


--
-- Name: flare_staff_mfa_recovery flare_staff_mfa_recovery_credential_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_staff_mfa_recovery
    ADD CONSTRAINT flare_staff_mfa_recovery_credential_id_fkey FOREIGN KEY (credential_id) REFERENCES platform_iam.flare_staff_mfa_credentials(credential_id) ON DELETE CASCADE;


--
-- Name: flare_iam_employees iam_employees_tenant_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--




--
-- Name: flare_iam_role_permissions iam_role_permissions_permission_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_iam_role_permissions
    ADD CONSTRAINT iam_role_permissions_permission_id_fkey FOREIGN KEY (permission_id) REFERENCES platform_iam.flare_iam_permissions(id) ON DELETE CASCADE;


--
-- Name: flare_iam_role_permissions iam_role_permissions_role_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.flare_iam_role_permissions
    ADD CONSTRAINT iam_role_permissions_role_id_fkey FOREIGN KEY (role_id) REFERENCES platform_iam.flare_iam_roles(id) ON DELETE CASCADE;


--
-- Name: flare_iam_roles iam_roles_tenant_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--




--
-- Name: tenant_permissions tenant_permissions_permission_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.tenant_permissions
    ADD CONSTRAINT tenant_permissions_permission_id_fkey FOREIGN KEY (permission_id) REFERENCES platform_iam.flare_iam_permissions(id) ON DELETE CASCADE;


--
-- Name: tenant_permissions tenant_permissions_tenant_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--




--
-- Name: role_bindings role_bindings_role_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.role_bindings
    ADD CONSTRAINT role_bindings_role_id_fkey FOREIGN KEY (role_id) REFERENCES platform_iam.flare_iam_roles(id) ON DELETE CASCADE;


--
-- Name: role_bindings role_bindings_subject_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.role_bindings
    ADD CONSTRAINT role_bindings_subject_id_fkey FOREIGN KEY (subject_id) REFERENCES platform_iam.flare_iam_employees(id) ON DELETE CASCADE;


--
-- Name: staff_mail_outbox staff_mail_outbox_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.staff_mail_outbox
    ADD CONSTRAINT staff_mail_outbox_id_fkey FOREIGN KEY (id) REFERENCES platform_iam.staff_mail_tokens(id) ON DELETE CASCADE;


--
-- Name: staff_mail_outbox staff_mail_outbox_subject_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.staff_mail_outbox
    ADD CONSTRAINT staff_mail_outbox_subject_id_fkey FOREIGN KEY (subject_id) REFERENCES platform_iam.flare_iam_employees(id) ON DELETE CASCADE;


--
-- Name: staff_mail_tokens staff_mail_tokens_subject_id_fkey; Type: FK CONSTRAINT; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER TABLE ONLY platform_iam.staff_mail_tokens
    ADD CONSTRAINT staff_mail_tokens_subject_id_fkey FOREIGN KEY (subject_id) REFERENCES platform_iam.flare_iam_employees(id) ON DELETE CASCADE;


--
-- Name: flare_jobs flare_jobs_tenant_ref_fkey; Type: FK CONSTRAINT; Schema: platform_kernel; Owner: platform_kernel_owner
--




--
-- Name: flare_settings flare_settings_tenant_id_fkey; Type: FK CONSTRAINT; Schema: platform_kernel; Owner: platform_kernel_owner
--




--
-- Name: SCHEMA platform_audit; Type: ACL; Schema: -; Owner: platform_audit_owner
--

GRANT USAGE ON SCHEMA platform_audit TO platform_api;
GRANT USAGE ON SCHEMA platform_audit TO platform_reader;
GRANT USAGE ON SCHEMA platform_audit TO platform_worker;


--
-- Name: SCHEMA platform_catalog; Type: ACL; Schema: -; Owner: platform_catalog_owner
--

GRANT USAGE ON SCHEMA platform_catalog TO platform_api;
GRANT USAGE ON SCHEMA platform_catalog TO platform_reader;
GRANT USAGE ON SCHEMA platform_catalog TO platform_worker;


--
-- Name: SCHEMA platform_iam; Type: ACL; Schema: -; Owner: platform_iam_owner
--

GRANT USAGE ON SCHEMA platform_iam TO platform_api;
GRANT USAGE ON SCHEMA platform_iam TO platform_reader;
GRANT USAGE ON SCHEMA platform_iam TO platform_worker;


--
-- Name: SCHEMA platform_kernel; Type: ACL; Schema: -; Owner: platform_kernel_owner
--

GRANT USAGE ON SCHEMA platform_kernel TO platform_api;
GRANT USAGE ON SCHEMA platform_kernel TO platform_reader;
GRANT USAGE ON SCHEMA platform_kernel TO platform_worker;


--
-- Name: SCHEMA platform_audit_read; Type: ACL; Schema: -; Owner: platform_audit_owner
--

GRANT USAGE ON SCHEMA platform_audit_read TO platform_api;
GRANT USAGE ON SCHEMA platform_audit_read TO platform_reader;
GRANT USAGE ON SCHEMA platform_audit_read TO platform_worker;


--
-- Name: SCHEMA platform_catalog_read; Type: ACL; Schema: -; Owner: platform_catalog_owner
--

GRANT USAGE ON SCHEMA platform_catalog_read TO platform_api;
GRANT USAGE ON SCHEMA platform_catalog_read TO platform_reader;
GRANT USAGE ON SCHEMA platform_catalog_read TO platform_worker;


--
-- Name: SCHEMA platform_iam_read; Type: ACL; Schema: -; Owner: platform_iam_owner
--

GRANT USAGE ON SCHEMA platform_iam_read TO platform_api;
GRANT USAGE ON SCHEMA platform_iam_read TO platform_reader;
GRANT USAGE ON SCHEMA platform_iam_read TO platform_worker;


--
-- Name: SCHEMA platform_kernel_read; Type: ACL; Schema: -; Owner: platform_kernel_owner
--

GRANT USAGE ON SCHEMA platform_kernel_read TO platform_api;
GRANT USAGE ON SCHEMA platform_kernel_read TO platform_reader;
GRANT USAGE ON SCHEMA platform_kernel_read TO platform_worker;


--
-- Name: SCHEMA public; Type: ACL; Schema: -; Owner: pg_database_owner
--

GRANT USAGE ON SCHEMA public TO platform_kernel_owner;
GRANT USAGE ON SCHEMA public TO platform_iam_owner;
GRANT USAGE ON SCHEMA public TO platform_catalog_owner;
GRANT USAGE ON SCHEMA public TO platform_audit_owner;
GRANT USAGE ON SCHEMA public TO platform_api;
GRANT USAGE ON SCHEMA public TO platform_reader;
GRANT USAGE ON SCHEMA public TO platform_worker;


--
-- Name: TABLE consumer_health; Type: ACL; Schema: platform_kernel; Owner: platform_kernel_owner
--

GRANT SELECT,INSERT,UPDATE ON TABLE platform_kernel.consumer_health TO platform_api;
GRANT SELECT ON TABLE platform_kernel.consumer_health TO platform_reader;
GRANT SELECT,INSERT,UPDATE ON TABLE platform_kernel.consumer_health TO platform_worker;


--
-- Name: SEQUENCE sq_global_numeric_id; Type: ACL; Schema: public; Owner: platform_kernel_owner
--

GRANT ALL ON SEQUENCE public.sq_global_numeric_id TO platform_api;
GRANT ALL ON SEQUENCE public.sq_global_numeric_id TO platform_worker;


--
-- Name: TABLE flare_operation_logs; Type: ACL; Schema: platform_audit; Owner: platform_audit_owner
--

GRANT SELECT,INSERT ON TABLE platform_audit.flare_operation_logs TO platform_api;
GRANT SELECT ON TABLE platform_audit.flare_operation_logs TO platform_reader;
GRANT SELECT,INSERT ON TABLE platform_audit.flare_operation_logs TO platform_worker;


--
-- Name: TABLE flare_operation_completions; Type: ACL; Schema: platform_audit; Owner: platform_audit_owner
--

GRANT SELECT,INSERT ON TABLE platform_audit.flare_operation_completions TO platform_api;
GRANT SELECT ON TABLE platform_audit.flare_operation_completions TO platform_reader;
GRANT SELECT,INSERT ON TABLE platform_audit.flare_operation_completions TO platform_worker;


--
-- Name: TABLE operation_log_entries; Type: ACL; Schema: platform_audit; Owner: platform_audit_owner
--

GRANT SELECT ON TABLE platform_audit.operation_log_entries TO platform_api;
GRANT SELECT ON TABLE platform_audit.operation_log_entries TO platform_reader;
GRANT SELECT ON TABLE platform_audit.operation_log_entries TO platform_worker;


--
-- Name: TABLE management_request_summaries; Type: ACL; Schema: platform_audit; Owner: platform_audit_owner
--

GRANT SELECT ON TABLE platform_audit.management_request_summaries TO platform_api;
GRANT SELECT ON TABLE platform_audit.management_request_summaries TO platform_reader;
GRANT SELECT ON TABLE platform_audit.management_request_summaries TO platform_worker;


--
-- Name: TABLE management_events; Type: ACL; Schema: platform_audit; Owner: platform_audit_owner
--

GRANT SELECT,INSERT ON TABLE platform_audit.management_events TO platform_api;
GRANT SELECT ON TABLE platform_audit.management_events TO platform_reader;
GRANT SELECT,INSERT ON TABLE platform_audit.management_events TO platform_worker;


--
-- Name: TABLE management_requests; Type: ACL; Schema: platform_audit; Owner: platform_audit_owner
--

GRANT SELECT,INSERT ON TABLE platform_audit.management_requests TO platform_api;
GRANT SELECT ON TABLE platform_audit.management_requests TO platform_reader;
GRANT SELECT,INSERT ON TABLE platform_audit.management_requests TO platform_worker;


--
-- Name: TABLE tenants; Type: ACL; Schema: platform_catalog; Owner: platform_catalog_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_catalog.tenants TO platform_api;
GRANT SELECT ON TABLE platform_catalog.tenants TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_catalog.tenants TO platform_worker;


--
-- Name: TABLE tenant_creations; Type: ACL; Schema: platform_catalog; Owner: platform_catalog_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_catalog.tenant_creations TO platform_api;
GRANT SELECT ON TABLE platform_catalog.tenant_creations TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_catalog.tenant_creations TO platform_worker;


--
-- Name: TABLE catalog_state; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT ON TABLE platform_iam.catalog_state TO platform_api;
GRANT SELECT ON TABLE platform_iam.catalog_state TO platform_reader;
GRANT SELECT ON TABLE platform_iam.catalog_state TO platform_worker;


--
-- Name: TABLE flare_auth_personal_tokens; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_auth_personal_tokens TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_auth_personal_tokens TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_auth_personal_tokens TO platform_worker;


--
-- Name: TABLE flare_auth_refresh_sessions; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_auth_refresh_sessions TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_auth_refresh_sessions TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_auth_refresh_sessions TO platform_worker;


--
-- Name: TABLE flare_auth_session_revocations; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_auth_session_revocations TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_auth_session_revocations TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_auth_session_revocations TO platform_worker;


--
-- Name: TABLE flare_iam_employees; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_iam_employees TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_iam_employees TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_iam_employees TO platform_worker;


--
-- Name: TABLE flare_iam_permissions; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_iam_permissions TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_iam_permissions TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_iam_permissions TO platform_worker;


--
-- Name: TABLE flare_iam_role_permissions; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_iam_role_permissions TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_iam_role_permissions TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_iam_role_permissions TO platform_worker;


--
-- Name: TABLE flare_iam_roles; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_iam_roles TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_iam_roles TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_iam_roles TO platform_worker;


--
-- Name: TABLE tenant_permissions; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.tenant_permissions TO platform_api;
GRANT SELECT ON TABLE platform_iam.tenant_permissions TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.tenant_permissions TO platform_worker;


--
-- Name: TABLE flare_login_attempts; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_login_attempts TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_login_attempts TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_login_attempts TO platform_worker;


--
-- Name: TABLE flare_login_domains; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_login_domains TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_login_domains TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_login_domains TO platform_worker;


--
-- Name: TABLE flare_role_bundle_state; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_role_bundle_state TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_role_bundle_state TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_role_bundle_state TO platform_worker;


--
-- Name: TABLE flare_staff_mfa_challenges; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_staff_mfa_challenges TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_staff_mfa_challenges TO platform_reader;


--
-- Name: TABLE flare_staff_mfa_credentials; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_staff_mfa_credentials TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_staff_mfa_credentials TO platform_reader;


--
-- Name: TABLE flare_staff_mfa_recovery; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.flare_staff_mfa_recovery TO platform_api;
GRANT SELECT ON TABLE platform_iam.flare_staff_mfa_recovery TO platform_reader;


--
-- Name: TABLE id_leases; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,UPDATE ON TABLE platform_iam.id_leases TO platform_api;
GRANT SELECT ON TABLE platform_iam.id_leases TO platform_reader;
GRANT SELECT,UPDATE ON TABLE platform_iam.id_leases TO platform_worker;


--
-- Name: TABLE role_bindings; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.role_bindings TO platform_api;
GRANT SELECT ON TABLE platform_iam.role_bindings TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.role_bindings TO platform_worker;


--
-- Name: TABLE staff_jit_requests; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.staff_jit_requests TO platform_api;
GRANT SELECT ON TABLE platform_iam.staff_jit_requests TO platform_reader;


--
-- Name: TABLE staff_mail_outbox; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.staff_mail_outbox TO platform_api;
GRANT SELECT ON TABLE platform_iam.staff_mail_outbox TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.staff_mail_outbox TO platform_worker;


--
-- Name: TABLE staff_mail_quotas; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.staff_mail_quotas TO platform_api;
GRANT SELECT ON TABLE platform_iam.staff_mail_quotas TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.staff_mail_quotas TO platform_worker;


--
-- Name: TABLE staff_mail_tokens; Type: ACL; Schema: platform_iam; Owner: platform_iam_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.staff_mail_tokens TO platform_api;
GRANT SELECT ON TABLE platform_iam.staff_mail_tokens TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_iam.staff_mail_tokens TO platform_worker;


--
-- Name: TABLE flare_job_runs; Type: ACL; Schema: platform_kernel; Owner: platform_kernel_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_kernel.flare_job_runs TO platform_api;
GRANT SELECT ON TABLE platform_kernel.flare_job_runs TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_kernel.flare_job_runs TO platform_worker;


--
-- Name: TABLE flare_command_idempotency; Type: ACL; Schema: platform_kernel; Owner: platform_kernel_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_kernel.flare_command_idempotency TO platform_api;
GRANT SELECT ON TABLE platform_kernel.flare_command_idempotency TO platform_reader;


--
-- Name: TABLE flare_jobs; Type: ACL; Schema: platform_kernel; Owner: platform_kernel_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_kernel.flare_jobs TO platform_api;
GRANT SELECT ON TABLE platform_kernel.flare_jobs TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_kernel.flare_jobs TO platform_worker;


--
-- Name: TABLE flare_settings; Type: ACL; Schema: platform_kernel; Owner: platform_kernel_owner
--

GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_kernel.flare_settings TO platform_api;
GRANT SELECT ON TABLE platform_kernel.flare_settings TO platform_reader;
GRANT SELECT,INSERT,DELETE,UPDATE ON TABLE platform_kernel.flare_settings TO platform_worker;


--
-- Read contract views: the roles that read the query views.
--

GRANT SELECT ON TABLE platform_audit_read.operation_logs TO platform_api;
GRANT SELECT ON TABLE platform_audit_read.operation_logs TO platform_reader;
GRANT SELECT ON TABLE platform_audit_read.operation_logs TO platform_worker;
GRANT SELECT ON TABLE platform_catalog_read.tenants TO platform_api;
GRANT SELECT ON TABLE platform_catalog_read.tenants TO platform_reader;
GRANT SELECT ON TABLE platform_catalog_read.tenants TO platform_worker;
GRANT SELECT ON TABLE platform_iam_read.roles TO platform_api;
GRANT SELECT ON TABLE platform_iam_read.roles TO platform_reader;
GRANT SELECT ON TABLE platform_iam_read.roles TO platform_worker;
GRANT SELECT ON TABLE platform_iam_read.role_bindings TO platform_api;
GRANT SELECT ON TABLE platform_iam_read.role_bindings TO platform_reader;
GRANT SELECT ON TABLE platform_iam_read.role_bindings TO platform_worker;
GRANT SELECT ON TABLE platform_iam_read.staff TO platform_api;
GRANT SELECT ON TABLE platform_iam_read.staff TO platform_reader;
GRANT SELECT ON TABLE platform_iam_read.staff TO platform_worker;
GRANT SELECT ON TABLE platform_kernel_read.jobs TO platform_api;
GRANT SELECT ON TABLE platform_kernel_read.jobs TO platform_reader;
GRANT SELECT ON TABLE platform_kernel_read.jobs TO platform_worker;
GRANT SELECT ON TABLE platform_kernel_read.job_runs TO platform_api;
GRANT SELECT ON TABLE platform_kernel_read.job_runs TO platform_reader;
GRANT SELECT ON TABLE platform_kernel_read.job_runs TO platform_worker;


--
-- Name: DEFAULT PRIVILEGES FOR SEQUENCES; Type: DEFAULT ACL; Schema: platform_audit; Owner: platform_audit_owner
--

ALTER DEFAULT PRIVILEGES FOR ROLE platform_audit_owner IN SCHEMA platform_audit GRANT ALL ON SEQUENCES TO platform_api;
ALTER DEFAULT PRIVILEGES FOR ROLE platform_audit_owner IN SCHEMA platform_audit GRANT ALL ON SEQUENCES TO platform_worker;


--
-- Name: DEFAULT PRIVILEGES FOR TABLES; Type: DEFAULT ACL; Schema: platform_audit; Owner: platform_audit_owner
--

ALTER DEFAULT PRIVILEGES FOR ROLE platform_audit_owner IN SCHEMA platform_audit GRANT SELECT,INSERT,DELETE,UPDATE ON TABLES TO platform_api;
ALTER DEFAULT PRIVILEGES FOR ROLE platform_audit_owner IN SCHEMA platform_audit GRANT SELECT,INSERT,DELETE,UPDATE ON TABLES TO platform_worker;


--
-- Name: DEFAULT PRIVILEGES FOR SEQUENCES; Type: DEFAULT ACL; Schema: platform_catalog; Owner: platform_catalog_owner
--

ALTER DEFAULT PRIVILEGES FOR ROLE platform_catalog_owner IN SCHEMA platform_catalog GRANT ALL ON SEQUENCES TO platform_api;
ALTER DEFAULT PRIVILEGES FOR ROLE platform_catalog_owner IN SCHEMA platform_catalog GRANT ALL ON SEQUENCES TO platform_worker;


--
-- Name: DEFAULT PRIVILEGES FOR TABLES; Type: DEFAULT ACL; Schema: platform_catalog; Owner: platform_catalog_owner
--

ALTER DEFAULT PRIVILEGES FOR ROLE platform_catalog_owner IN SCHEMA platform_catalog GRANT SELECT,INSERT,DELETE,UPDATE ON TABLES TO platform_api;
ALTER DEFAULT PRIVILEGES FOR ROLE platform_catalog_owner IN SCHEMA platform_catalog GRANT SELECT,INSERT,DELETE,UPDATE ON TABLES TO platform_worker;


--
-- Name: DEFAULT PRIVILEGES FOR SEQUENCES; Type: DEFAULT ACL; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER DEFAULT PRIVILEGES FOR ROLE platform_iam_owner IN SCHEMA platform_iam GRANT ALL ON SEQUENCES TO platform_api;
ALTER DEFAULT PRIVILEGES FOR ROLE platform_iam_owner IN SCHEMA platform_iam GRANT ALL ON SEQUENCES TO platform_worker;


--
-- Name: DEFAULT PRIVILEGES FOR TABLES; Type: DEFAULT ACL; Schema: platform_iam; Owner: platform_iam_owner
--

ALTER DEFAULT PRIVILEGES FOR ROLE platform_iam_owner IN SCHEMA platform_iam GRANT SELECT,INSERT,DELETE,UPDATE ON TABLES TO platform_api;
ALTER DEFAULT PRIVILEGES FOR ROLE platform_iam_owner IN SCHEMA platform_iam GRANT SELECT,INSERT,DELETE,UPDATE ON TABLES TO platform_worker;


--
-- Name: DEFAULT PRIVILEGES FOR SEQUENCES; Type: DEFAULT ACL; Schema: platform_kernel; Owner: platform_kernel_owner
--

ALTER DEFAULT PRIVILEGES FOR ROLE platform_kernel_owner IN SCHEMA platform_kernel GRANT ALL ON SEQUENCES TO platform_api;
ALTER DEFAULT PRIVILEGES FOR ROLE platform_kernel_owner IN SCHEMA platform_kernel GRANT ALL ON SEQUENCES TO platform_worker;


--
-- Name: DEFAULT PRIVILEGES FOR TABLES; Type: DEFAULT ACL; Schema: platform_kernel; Owner: platform_kernel_owner
--

ALTER DEFAULT PRIVILEGES FOR ROLE platform_kernel_owner IN SCHEMA platform_kernel GRANT SELECT,INSERT,DELETE,UPDATE ON TABLES TO platform_api;
ALTER DEFAULT PRIVILEGES FOR ROLE platform_kernel_owner IN SCHEMA platform_kernel GRANT SELECT,INSERT,DELETE,UPDATE ON TABLES TO platform_worker;


-- PostgreSQL database dump complete
--

CREATE TABLE platform_kernel.initial_schema (
 version smallint PRIMARY KEY CHECK(version=1),
 schema_sha256 text NOT NULL CHECK(schema_sha256 ~ '^[0-9a-f]{64}$'),
 initialized_at bigint NOT NULL DEFAULT public.ms_now()
);
ALTER TABLE platform_kernel.initial_schema OWNER TO platform_kernel_owner;
REVOKE ALL ON platform_kernel.initial_schema FROM PUBLIC,platform_api,platform_worker;
GRANT SELECT ON platform_kernel.initial_schema TO platform_api,platform_worker;
GRANT SELECT ON platform_kernel.initial_schema TO platform_reader;
REVOKE CREATE ON SCHEMA public FROM platform_kernel_owner;

-- IAM role-change events: one row per published role bundle, written in the publishing
-- transaction. Hosts that project roles elsewhere consume and acknowledge them.
CREATE SEQUENCE platform_iam.role_change_version;
ALTER SEQUENCE platform_iam.role_change_version OWNER TO platform_iam_owner;
CREATE TABLE platform_iam.role_change_events (
 version bigint PRIMARY KEY CHECK(version > 0),
 payload jsonb NOT NULL,
 created_at bigint NOT NULL DEFAULT public.ms_now(),
 acknowledged_at bigint
);
ALTER TABLE platform_iam.role_change_events OWNER TO platform_iam_owner;
REVOKE ALL ON platform_iam.role_change_events FROM PUBLIC;
GRANT SELECT,INSERT,UPDATE ON platform_iam.role_change_events TO platform_api;
GRANT SELECT,INSERT,UPDATE,DELETE ON platform_iam.role_change_events TO platform_worker;
GRANT SELECT ON platform_iam.role_change_events TO platform_reader;
REVOKE ALL ON SEQUENCE platform_iam.role_change_version FROM PUBLIC;
GRANT USAGE ON SEQUENCE platform_iam.role_change_version TO platform_api,platform_worker;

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

-- Dictionary context: tenant-scoped option lists and their categories.
CREATE SCHEMA platform_dictionary;
ALTER SCHEMA platform_dictionary OWNER TO platform_dictionary_owner;
REVOKE ALL ON SCHEMA platform_dictionary FROM PUBLIC;
GRANT USAGE ON SCHEMA platform_dictionary TO platform_api,platform_worker,platform_reader;
CREATE TABLE platform_dictionary.flare_dictionary_categories (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text NOT NULL PRIMARY KEY,
    tenant_id character varying(20) NOT NULL REFERENCES platform_catalog.tenants(id) ON DELETE CASCADE,
    code character varying(64) NOT NULL,
    name character varying(128) NOT NULL,
    sort_order integer DEFAULT 0 NOT NULL,
    name_i18n jsonb DEFAULT '{}'::jsonb NOT NULL CHECK (jsonb_typeof(name_i18n) = 'object'),
    UNIQUE (tenant_id, code),
    UNIQUE (tenant_id, id)
);
CREATE TABLE platform_dictionary.flare_dictionaries (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text NOT NULL PRIMARY KEY,
    tenant_id character varying(20) NOT NULL REFERENCES platform_catalog.tenants(id) ON DELETE CASCADE,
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

-- Files context: tenant-scoped file metadata with content stored alongside.
CREATE SCHEMA platform_files;
ALTER SCHEMA platform_files OWNER TO platform_files_owner;
REVOKE ALL ON SCHEMA platform_files FROM PUBLIC;
GRANT USAGE ON SCHEMA platform_files TO platform_api,platform_worker,platform_reader;
CREATE TABLE platform_files.flare_files (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text NOT NULL PRIMARY KEY,
    tenant_id character varying(20) NOT NULL REFERENCES platform_catalog.tenants(id) ON DELETE CASCADE,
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

-- Asset context: the generated example module.
CREATE SCHEMA platform_asset;
ALTER SCHEMA platform_asset OWNER TO platform_asset_owner;
REVOKE ALL ON SCHEMA platform_asset FROM PUBLIC;
GRANT USAGE ON SCHEMA platform_asset TO platform_api,platform_worker,platform_reader;
CREATE TABLE platform_asset.flare_assets (
    id character varying(20) DEFAULT (nextval('public.sq_global_numeric_id'::regclass))::text NOT NULL PRIMARY KEY,
    tenant_id character varying(20) NOT NULL REFERENCES platform_catalog.tenants(id) ON DELETE CASCADE,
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
