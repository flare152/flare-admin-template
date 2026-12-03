-- Initial model of the platform_audit schemas (fresh database only, PostgreSQL >= 16).
-- The server's initializer runs every context's SCHEMA in dependency order in one
-- transaction; see server/src/bootstrap/initial/schema.rs.

--
-- Name: platform_audit; Type: SCHEMA; Schema: -; Owner: platform_audit_owner
--

CREATE SCHEMA platform_audit;


ALTER SCHEMA platform_audit OWNER TO platform_audit_owner;

--
-- Name: platform_audit_read; Type: SCHEMA; Schema: -; Owner: platform_audit_owner
--

CREATE SCHEMA platform_audit_read;


ALTER SCHEMA platform_audit_read OWNER TO platform_audit_owner;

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
    resource_id character varying(64),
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
    resource_id character varying(64),
    actor_id text,
    first_at bigint NOT NULL
);


ALTER TABLE platform_audit.management_requests OWNER TO platform_audit_owner;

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
    m.resource_id,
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
-- Name: management_critical_login_feed; Type: INDEX; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE INDEX management_critical_login_feed ON platform_audit.management_events USING btree (received_at DESC, request_id DESC) WHERE ((tenant_id IS NULL) AND (resource_id IS NULL) AND (phase = 'effect'::text) AND (source = 'platform-iam'::text) AND ((payload ->> 'event'::text) = 'flare.audit.break_glass_login.v1'::text));


--
-- Name: management_requests_scope; Type: INDEX; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE INDEX management_requests_scope ON platform_audit.management_requests USING btree (tenant_id, resource_id, request_id);


--
-- Name: sys_operation_logs_tenant_id_created_at_idx; Type: INDEX; Schema: platform_audit; Owner: platform_audit_owner
--

CREATE INDEX sys_operation_logs_tenant_id_created_at_idx ON platform_audit.flare_operation_logs USING btree (tenant_id, created_at DESC);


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
-- Name: SCHEMA platform_audit; Type: ACL; Schema: -; Owner: platform_audit_owner
--

GRANT USAGE ON SCHEMA platform_audit TO platform_api;
GRANT USAGE ON SCHEMA platform_audit TO platform_reader;
GRANT USAGE ON SCHEMA platform_audit TO platform_worker;


--
-- Name: SCHEMA platform_audit_read; Type: ACL; Schema: -; Owner: platform_audit_owner
--

GRANT USAGE ON SCHEMA platform_audit_read TO platform_api;
GRANT USAGE ON SCHEMA platform_audit_read TO platform_reader;
GRANT USAGE ON SCHEMA platform_audit_read TO platform_worker;
GRANT USAGE ON SCHEMA public TO platform_audit_owner;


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
-- Read contract views: the roles that read the query views.
--

GRANT SELECT ON TABLE platform_audit_read.operation_logs TO platform_api;
GRANT SELECT ON TABLE platform_audit_read.operation_logs TO platform_reader;
GRANT SELECT ON TABLE platform_audit_read.operation_logs TO platform_worker;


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
