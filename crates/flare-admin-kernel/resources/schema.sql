-- Initial model of the platform_kernel schemas (fresh database only, PostgreSQL >= 16).
-- The server's initializer runs every context's SCHEMA in dependency order in one
-- transaction; see server/src/bootstrap/initial/schema.rs.

-- Only the one-shot initializer can reach this owner. Ownership transfer of
-- shared helpers requires CREATE here; revoke before the transaction commits.
GRANT CREATE ON SCHEMA public TO platform_kernel_owner;

--
-- Name: platform_kernel; Type: SCHEMA; Schema: -; Owner: platform_kernel_owner
--

CREATE SCHEMA platform_kernel;


ALTER SCHEMA platform_kernel OWNER TO platform_kernel_owner;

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
-- Name: job_handlers; Type: TABLE; Schema: platform_kernel; Owner: platform_kernel_owner
--
-- The job handlers the host registers, each for platform jobs or for tenant jobs. Each context
-- seeds the rows of the handlers it owns; a job names a registered handler of its own scope.

CREATE TABLE platform_kernel.job_handlers (
    handler character varying(128) NOT NULL,
    platform boolean NOT NULL
);


ALTER TABLE platform_kernel.job_handlers OWNER TO platform_kernel_owner;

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
    is_platform boolean GENERATED ALWAYS AS (((tenant_id)::text = '*'::text)) STORED,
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
-- Name: job_handlers job_handlers_pkey; Type: CONSTRAINT; Schema: platform_kernel; Owner: platform_kernel_owner
--

ALTER TABLE ONLY platform_kernel.job_handlers
    ADD CONSTRAINT job_handlers_pkey PRIMARY KEY (handler, platform);


--
-- Name: flare_jobs flare_jobs_handler_registered; Type: FK CONSTRAINT; Schema: platform_kernel; Owner: platform_kernel_owner
--

ALTER TABLE ONLY platform_kernel.flare_jobs
    ADD CONSTRAINT flare_jobs_handler_registered FOREIGN KEY (handler, is_platform) REFERENCES platform_kernel.job_handlers(handler, platform);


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
-- Name: sys_job_runs_tenant_id_job_id_started_at_idx; Type: INDEX; Schema: platform_kernel; Owner: platform_kernel_owner
--

CREATE INDEX sys_job_runs_tenant_id_job_id_started_at_idx ON platform_kernel.flare_job_runs USING btree (tenant_id, job_id, started_at DESC);


--
-- Name: sys_jobs_next_run_at_idx; Type: INDEX; Schema: platform_kernel; Owner: platform_kernel_owner
--

CREATE INDEX sys_jobs_next_run_at_idx ON platform_kernel.flare_jobs USING btree (next_run_at) WHERE (enabled OR run_requested);
REVOKE ALL ON FUNCTION platform_kernel.require_command_response() FROM PUBLIC;


--
-- Name: SCHEMA platform_kernel; Type: ACL; Schema: -; Owner: platform_kernel_owner
--

GRANT USAGE ON SCHEMA platform_kernel TO platform_api;
GRANT USAGE ON SCHEMA platform_kernel TO platform_reader;
GRANT USAGE ON SCHEMA platform_kernel TO platform_worker;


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
-- Name: TABLE job_handlers; Type: ACL; Schema: platform_kernel; Owner: platform_kernel_owner
--

GRANT SELECT ON TABLE platform_kernel.job_handlers TO platform_api;
GRANT SELECT ON TABLE platform_kernel.job_handlers TO platform_reader;
GRANT SELECT ON TABLE platform_kernel.job_handlers TO platform_worker;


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
GRANT SELECT ON TABLE platform_kernel_read.jobs TO platform_api;
GRANT SELECT ON TABLE platform_kernel_read.jobs TO platform_reader;
GRANT SELECT ON TABLE platform_kernel_read.jobs TO platform_worker;
GRANT SELECT ON TABLE platform_kernel_read.job_runs TO platform_api;
GRANT SELECT ON TABLE platform_kernel_read.job_runs TO platform_reader;
GRANT SELECT ON TABLE platform_kernel_read.job_runs TO platform_worker;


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
