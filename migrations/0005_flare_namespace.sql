-- Preserve previously released migrations; rename in place without data loss.
ALTER TABLE iam_tenants RENAME TO flare_iam_tenants;
ALTER TABLE iam_roles RENAME TO flare_iam_roles;
ALTER TABLE iam_user_roles RENAME TO flare_iam_user_roles;
ALTER TABLE iam_tenant_superusers RENAME TO flare_iam_tenant_superusers;
ALTER TABLE iam_permissions RENAME TO flare_iam_permissions;
ALTER TABLE iam_http_route_policies RENAME TO flare_iam_http_route_policies;
ALTER TABLE iam_role_permissions RENAME TO flare_iam_role_permissions;
ALTER TABLE iam_tenant_permissions RENAME TO flare_iam_tenant_permissions;
ALTER TABLE iam_employees RENAME TO flare_iam_employees;
ALTER TABLE sys_auth_sessions RENAME TO flare_auth_sessions;
ALTER TABLE sys_login_attempts RENAME TO flare_login_attempts;
ALTER TABLE sys_dictionaries RENAME TO flare_dictionaries;
ALTER TABLE sys_dictionary_items RENAME TO flare_dictionary_items;
ALTER TABLE sys_jobs RENAME TO flare_jobs;
ALTER TABLE sys_job_runs RENAME TO flare_job_runs;
ALTER TABLE sys_operation_logs RENAME TO flare_operation_logs;

CREATE OR REPLACE FUNCTION revoke_employee_sessions() RETURNS TRIGGER AS $$
BEGIN
 IF OLD.password_hash IS DISTINCT FROM NEW.password_hash OR OLD.is_active IS DISTINCT FROM NEW.is_active OR OLD.tenant_id IS DISTINCT FROM NEW.tenant_id THEN
 DELETE FROM flare_auth_sessions WHERE user_id=NEW.id;
 END IF;
 RETURN NEW;
END;
$$ LANGUAGE plpgsql;
