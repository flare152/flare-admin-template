-- Immutable baseline: SQLx applies this once; never reset existing data.
CREATE EXTENSION IF NOT EXISTS pgcrypto;
CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- 与全量迁移一致：仅 IF NOT EXISTS，避免依赖本序列的列 DEFAULT 导致 DROP 失败。
CREATE SEQUENCE IF NOT EXISTS sq_global_numeric_id
    AS BIGINT
    INCREMENT BY 1
    MINVALUE 1
    MAXVALUE 9223372036854775807
    START WITH 1200000000000000001
    CACHE 1;

CREATE OR REPLACE FUNCTION ms_now() RETURNS BIGINT AS $$
    SELECT (EXTRACT(EPOCH FROM clock_timestamp()) * 1000)::BIGINT;
$$ LANGUAGE SQL;

-- 删除语句（按依赖逆序，便于重复执行重建）

-- 创建语句（按依赖正序）
CREATE TABLE IF NOT EXISTS iam_tenants (
    id VARCHAR(20) PRIMARY KEY DEFAULT (nextval('sq_global_numeric_id')::text),
    code VARCHAR(64) NOT NULL UNIQUE,
    name VARCHAR(128) NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    settings JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at BIGINT NOT NULL DEFAULT ms_now(),
    updated_at BIGINT NOT NULL DEFAULT ms_now()
);



CREATE TABLE IF NOT EXISTS iam_roles (
    id VARCHAR(20) PRIMARY KEY DEFAULT (nextval('sq_global_numeric_id')::text),
    tenant_id VARCHAR(20) NOT NULL REFERENCES iam_tenants(id) ON DELETE CASCADE,
    code VARCHAR(64) NOT NULL,
    name VARCHAR(128) NOT NULL,
    description TEXT,
    created_at BIGINT NOT NULL DEFAULT ms_now(),
    updated_at BIGINT NOT NULL DEFAULT ms_now(),
    UNIQUE (tenant_id, code)
);

CREATE TABLE IF NOT EXISTS iam_user_roles (
    id VARCHAR(20) PRIMARY KEY DEFAULT (nextval('sq_global_numeric_id')::text),
    tenant_id VARCHAR(20) NOT NULL REFERENCES iam_tenants(id) ON DELETE CASCADE,
    user_sub VARCHAR(128) NOT NULL,
    role_id VARCHAR(20) NOT NULL REFERENCES iam_roles(id) ON DELETE CASCADE,
    created_at BIGINT NOT NULL DEFAULT ms_now(),
    updated_at BIGINT NOT NULL DEFAULT ms_now(),
    UNIQUE (tenant_id, user_sub, role_id)
);

CREATE TABLE IF NOT EXISTS iam_tenant_superusers (
    tenant_id VARCHAR(20) NOT NULL REFERENCES iam_tenants(id) ON DELETE CASCADE,
    user_sub VARCHAR(128) NOT NULL,
    created_at BIGINT NOT NULL DEFAULT ms_now(),
    updated_at BIGINT NOT NULL DEFAULT ms_now(),
    PRIMARY KEY (tenant_id, user_sub)
);

CREATE INDEX IF NOT EXISTS idx_iam_tenant_superusers_user ON iam_tenant_superusers (user_sub);

CREATE TABLE IF NOT EXISTS iam_permissions (
    id VARCHAR(20) PRIMARY KEY DEFAULT (nextval('sq_global_numeric_id')::text),
    code VARCHAR(128) NOT NULL UNIQUE,
    name VARCHAR(128) NOT NULL,
    description TEXT,
    resource_type VARCHAR(16) NOT NULL DEFAULT 'api',
    parent_code VARCHAR(128),
    route_name VARCHAR(128),
    route_path VARCHAR(256),
    component_path VARCHAR(256),
    icon VARCHAR(64),
    sort_order INTEGER NOT NULL DEFAULT 0,
    visible BOOLEAN NOT NULL DEFAULT TRUE,
    api_method VARCHAR(16),
    api_path VARCHAR(256),
    created_at BIGINT NOT NULL DEFAULT ms_now(),
    updated_at BIGINT NOT NULL DEFAULT ms_now(),
    CONSTRAINT chk_iam_permissions_resource_type
        CHECK (resource_type IN ('menu', 'menu_group', 'button', 'api'))
);

CREATE INDEX IF NOT EXISTS idx_iam_permissions_resource_type ON iam_permissions(resource_type, sort_order, code);
CREATE INDEX IF NOT EXISTS idx_iam_permissions_parent_sort_code ON iam_permissions(parent_code, sort_order, code);
CREATE INDEX IF NOT EXISTS idx_iam_permissions_roots_sort_code
    ON iam_permissions(sort_order, code)
    WHERE parent_code IS NULL OR parent_code = '';
CREATE INDEX IF NOT EXISTS idx_iam_permissions_name_trgm
    ON iam_permissions USING GIN (lower(name) gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_iam_permissions_code_trgm
    ON iam_permissions USING GIN (lower(code) gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_iam_permissions_route_path_trgm
    ON iam_permissions USING GIN (lower(COALESCE(route_path, '')) gin_trgm_ops);

CREATE TABLE IF NOT EXISTS iam_http_route_policies (
    id VARCHAR(20) PRIMARY KEY DEFAULT (nextval('sq_global_numeric_id')::text),
    method VARCHAR(16) NOT NULL,
    path_pattern VARCHAR(256) NOT NULL,
    permission_id VARCHAR(20) REFERENCES iam_permissions(id) ON DELETE CASCADE,
    obj VARCHAR(128),
    act VARCHAR(16),
    bypass BOOLEAN NOT NULL DEFAULT FALSE,
    priority INTEGER NOT NULL DEFAULT 0,
    created_at BIGINT NOT NULL DEFAULT ms_now(),
    updated_at BIGINT NOT NULL DEFAULT ms_now(),
    UNIQUE (method, path_pattern)
);

CREATE INDEX IF NOT EXISTS idx_iam_http_route_policies_priority
    ON iam_http_route_policies(priority DESC, method, path_pattern);

CREATE INDEX IF NOT EXISTS idx_iam_http_route_policies_permission
    ON iam_http_route_policies(permission_id)
    WHERE permission_id IS NOT NULL;



CREATE TABLE IF NOT EXISTS iam_role_permissions (
    role_id VARCHAR(20) NOT NULL REFERENCES iam_roles(id) ON DELETE CASCADE,
    permission_id VARCHAR(20) NOT NULL REFERENCES iam_permissions(id) ON DELETE CASCADE,
    created_at BIGINT NOT NULL DEFAULT ms_now(),
    updated_at BIGINT NOT NULL DEFAULT ms_now(),
    PRIMARY KEY (role_id, permission_id)
);

CREATE TABLE IF NOT EXISTS iam_tenant_permissions (
    tenant_id VARCHAR(20) NOT NULL REFERENCES iam_tenants(id) ON DELETE CASCADE,
    permission_id VARCHAR(20) NOT NULL REFERENCES iam_permissions(id) ON DELETE CASCADE,
    created_at BIGINT NOT NULL DEFAULT ms_now(),
    updated_at BIGINT NOT NULL DEFAULT ms_now(),
    PRIMARY KEY (tenant_id, permission_id)
);

CREATE TABLE IF NOT EXISTS iam_employees (
    id VARCHAR(20) PRIMARY KEY,
    tenant_id VARCHAR(20) REFERENCES iam_tenants(id) ON DELETE CASCADE,
    username VARCHAR(128) NOT NULL,
    password_hash VARCHAR(255) NOT NULL,
    display_name VARCHAR(255) NOT NULL DEFAULT '',
    avatar VARCHAR(2048),
    phone VARCHAR(64),
    email VARCHAR(320),
    attrs JSONB NOT NULL DEFAULT '{}'::jsonb,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at BIGINT NOT NULL DEFAULT ms_now(),
    updated_at BIGINT NOT NULL DEFAULT ms_now()
);

CREATE UNIQUE INDEX IF NOT EXISTS iam_employees_uq_tenant_username
    ON iam_employees (tenant_id, (lower(trim(username))))
    WHERE tenant_id IS NOT NULL;

CREATE UNIQUE INDEX IF NOT EXISTS iam_employees_uq_global_username
    ON iam_employees ((lower(trim(username))))
    WHERE tenant_id IS NULL;

CREATE INDEX IF NOT EXISTS idx_iam_employees_tenant ON iam_employees (tenant_id) WHERE tenant_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_iam_employees_username_lower ON iam_employees (lower(username));
CREATE INDEX IF NOT EXISTS idx_iam_employees_active ON iam_employees (is_active) WHERE is_active;

CREATE INDEX IF NOT EXISTS idx_iam_roles_tenant ON iam_roles(tenant_id);
CREATE INDEX IF NOT EXISTS idx_iam_user_roles_tenant_sub ON iam_user_roles(tenant_id, user_sub);
CREATE INDEX IF NOT EXISTS idx_iam_role_permissions_role ON iam_role_permissions(role_id);
CREATE INDEX IF NOT EXISTS idx_iam_user_roles_role ON iam_user_roles(role_id);
CREATE INDEX IF NOT EXISTS idx_iam_tenant_permissions_tenant ON iam_tenant_permissions(tenant_id);

CREATE OR REPLACE FUNCTION update_updated_at_column()
RETURNS TRIGGER AS $$
BEGIN
    NEW.updated_at = ms_now();
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER update_iam_tenants_updated_at BEFORE UPDATE ON iam_tenants
    FOR EACH ROW EXECUTE FUNCTION update_updated_at_column();


CREATE TRIGGER update_iam_roles_updated_at BEFORE UPDATE ON iam_roles
    FOR EACH ROW EXECUTE FUNCTION update_updated_at_column();

CREATE TRIGGER update_iam_user_roles_updated_at BEFORE UPDATE ON iam_user_roles
    FOR EACH ROW EXECUTE FUNCTION update_updated_at_column();

CREATE TRIGGER update_iam_tenant_superusers_updated_at BEFORE UPDATE ON iam_tenant_superusers
    FOR EACH ROW EXECUTE FUNCTION update_updated_at_column();

CREATE TRIGGER update_iam_role_permissions_updated_at BEFORE UPDATE ON iam_role_permissions
    FOR EACH ROW EXECUTE FUNCTION update_updated_at_column();

CREATE TRIGGER update_iam_tenant_permissions_updated_at BEFORE UPDATE ON iam_tenant_permissions
    FOR EACH ROW EXECUTE FUNCTION update_updated_at_column();

CREATE TRIGGER update_iam_employees_updated_at BEFORE UPDATE ON iam_employees
    FOR EACH ROW EXECUTE FUNCTION update_updated_at_column();
