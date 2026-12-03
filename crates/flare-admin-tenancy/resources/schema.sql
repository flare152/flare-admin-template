-- Initial model of the platform_catalog schemas (fresh database only, PostgreSQL >= 16).
-- The server's initializer runs every context's SCHEMA in dependency order in one
-- transaction; see server/src/bootstrap/initial/schema.rs.

--
-- Name: platform_catalog; Type: SCHEMA; Schema: -; Owner: platform_catalog_owner
--

CREATE SCHEMA platform_catalog;


ALTER SCHEMA platform_catalog OWNER TO platform_catalog_owner;

--
-- Name: platform_catalog_read; Type: SCHEMA; Schema: -; Owner: platform_catalog_owner
--

CREATE SCHEMA platform_catalog_read;


ALTER SCHEMA platform_catalog_read OWNER TO platform_catalog_owner;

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

CREATE VIEW platform_catalog_read.tenants WITH (security_invoker='true') AS
 SELECT id,
    code,
    name,
    is_active
   FROM platform_catalog.tenants;


ALTER VIEW platform_catalog_read.tenants OWNER TO platform_catalog_owner;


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
-- Name: tenants update_tenants_updated_at; Type: TRIGGER; Schema: platform_catalog; Owner: platform_catalog_owner
--

CREATE TRIGGER update_tenants_updated_at BEFORE UPDATE ON platform_catalog.tenants FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: tenant_creations tenant_creations_tenant_id_fkey; Type: FK CONSTRAINT; Schema: platform_catalog; Owner: platform_catalog_owner
--

ALTER TABLE ONLY platform_catalog.tenant_creations
    ADD CONSTRAINT tenant_creations_tenant_id_fkey FOREIGN KEY (tenant_id) REFERENCES platform_catalog.tenants(id);


--
-- Name: SCHEMA platform_catalog; Type: ACL; Schema: -; Owner: platform_catalog_owner
--

GRANT USAGE ON SCHEMA platform_catalog TO platform_api;
GRANT USAGE ON SCHEMA platform_catalog TO platform_reader;
GRANT USAGE ON SCHEMA platform_catalog TO platform_worker;


--
-- Name: SCHEMA platform_catalog_read; Type: ACL; Schema: -; Owner: platform_catalog_owner
--

GRANT USAGE ON SCHEMA platform_catalog_read TO platform_api;
GRANT USAGE ON SCHEMA platform_catalog_read TO platform_reader;
GRANT USAGE ON SCHEMA platform_catalog_read TO platform_worker;
GRANT USAGE ON SCHEMA public TO platform_catalog_owner;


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
GRANT SELECT ON TABLE platform_catalog_read.tenants TO platform_api;
GRANT SELECT ON TABLE platform_catalog_read.tenants TO platform_reader;
GRANT SELECT ON TABLE platform_catalog_read.tenants TO platform_worker;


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
