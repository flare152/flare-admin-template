CREATE TABLE sys_auth_sessions (
 token_hash TEXT PRIMARY KEY, user_id VARCHAR(20) NOT NULL REFERENCES iam_employees(id) ON DELETE CASCADE,
 expires_at BIGINT NOT NULL, created_at BIGINT NOT NULL DEFAULT ms_now()
);
CREATE INDEX ON sys_auth_sessions(user_id);
CREATE INDEX ON sys_auth_sessions(expires_at);
CREATE TABLE sys_login_attempts (key TEXT PRIMARY KEY, attempts INTEGER NOT NULL,window_at BIGINT NOT NULL);
CREATE FUNCTION revoke_employee_sessions() RETURNS TRIGGER AS $$
BEGIN
 IF OLD.password_hash IS DISTINCT FROM NEW.password_hash OR OLD.is_active IS DISTINCT FROM NEW.is_active OR OLD.tenant_id IS DISTINCT FROM NEW.tenant_id THEN
 DELETE FROM sys_auth_sessions WHERE user_id=NEW.id;
 END IF;
 RETURN NEW;
END;
$$ LANGUAGE plpgsql;
CREATE TRIGGER revoke_employee_sessions AFTER UPDATE ON iam_employees FOR EACH ROW EXECUTE FUNCTION revoke_employee_sessions();

CREATE TABLE sys_dictionaries (
 id VARCHAR(20) PRIMARY KEY DEFAULT nextval('sq_global_numeric_id')::text,
 tenant_id VARCHAR(20) NOT NULL REFERENCES iam_tenants(id) ON DELETE CASCADE,
 code VARCHAR(64) NOT NULL,name VARCHAR(128) NOT NULL,description TEXT NOT NULL DEFAULT '',
 is_active BOOLEAN NOT NULL DEFAULT TRUE,created_at BIGINT NOT NULL DEFAULT ms_now(),updated_at BIGINT NOT NULL DEFAULT ms_now(),
 UNIQUE(tenant_id,code), UNIQUE(tenant_id,id)
);
CREATE TABLE sys_dictionary_items (
 id VARCHAR(20) PRIMARY KEY DEFAULT nextval('sq_global_numeric_id')::text,
 tenant_id VARCHAR(20) NOT NULL,dictionary_id VARCHAR(20) NOT NULL,
 label VARCHAR(128) NOT NULL,value VARCHAR(128) NOT NULL,sort_order INTEGER NOT NULL DEFAULT 0,is_active BOOLEAN NOT NULL DEFAULT TRUE,
 FOREIGN KEY(tenant_id,dictionary_id) REFERENCES sys_dictionaries(tenant_id,id) ON DELETE CASCADE,UNIQUE(dictionary_id,value)
);
CREATE TABLE sys_jobs (
 id VARCHAR(20) PRIMARY KEY DEFAULT nextval('sq_global_numeric_id')::text,
 tenant_id VARCHAR(20) NOT NULL REFERENCES iam_tenants(id) ON DELETE CASCADE,
 name VARCHAR(128) NOT NULL,handler VARCHAR(128) NOT NULL,cron VARCHAR(128) NOT NULL,
 params JSONB NOT NULL DEFAULT '{}',enabled BOOLEAN NOT NULL DEFAULT FALSE,run_requested BOOLEAN NOT NULL DEFAULT FALSE,
 next_run_at BIGINT NOT NULL,lease_until BIGINT NOT NULL DEFAULT 0,lease_token TEXT,
 created_at BIGINT NOT NULL DEFAULT ms_now(),updated_at BIGINT NOT NULL DEFAULT ms_now(),
 UNIQUE(tenant_id,name)
);
CREATE INDEX ON sys_jobs(next_run_at) WHERE enabled OR run_requested;
CREATE TABLE sys_job_runs (
 id TEXT PRIMARY KEY,tenant_id VARCHAR(20) NOT NULL,job_id VARCHAR(20) NOT NULL,
 handler TEXT NOT NULL,params JSONB NOT NULL,status TEXT NOT NULL CHECK(status IN ('running','success','failed','timed_out')),
 trigger_source TEXT NOT NULL,started_at BIGINT NOT NULL DEFAULT ms_now(),finished_at BIGINT,output JSONB,
 lease_until BIGINT NOT NULL
);
CREATE INDEX ON sys_job_runs(tenant_id,job_id,started_at DESC);
CREATE TABLE sys_operation_logs (
 id VARCHAR(20) PRIMARY KEY DEFAULT nextval('sq_global_numeric_id')::text,
 request_id TEXT NOT NULL UNIQUE,tenant_id VARCHAR(20),actor_id VARCHAR(20),actor_name TEXT NOT NULL,
 method VARCHAR(16) NOT NULL,path TEXT NOT NULL,ip TEXT NOT NULL,status INTEGER NOT NULL,duration_ms BIGINT NOT NULL,
 created_at BIGINT NOT NULL DEFAULT ms_now()
);
CREATE INDEX ON sys_operation_logs(tenant_id,created_at DESC);
