CREATE TABLE flare_settings (
 scope TEXT PRIMARY KEY,tenant_id VARCHAR(20) UNIQUE REFERENCES flare_iam_tenants(id) ON DELETE CASCADE,
 values JSONB NOT NULL DEFAULT '{}',revision BIGINT NOT NULL CHECK(revision>0),updated_at BIGINT NOT NULL DEFAULT ms_now(),
 CHECK(scope=COALESCE(tenant_id,'global'))
);
CREATE TABLE flare_login_domains(hostname VARCHAR(253) PRIMARY KEY,tenant_id VARCHAR(20) NOT NULL REFERENCES flare_iam_tenants(id) ON DELETE CASCADE);
CREATE INDEX ON flare_login_domains(tenant_id);
CREATE TABLE flare_captcha_challenges(id TEXT PRIMARY KEY,scope TEXT NOT NULL,answer_hash BYTEA NOT NULL,expires_at BIGINT NOT NULL);
CREATE INDEX ON flare_captcha_challenges(expires_at);
CREATE TABLE flare_captcha_throttle(key TEXT PRIMARY KEY,attempts INTEGER NOT NULL,window_at BIGINT NOT NULL);
INSERT INTO flare_iam_permissions(code,name,resource_type,parent_code,route_name,route_path,component_path,sort_order) VALUES
('admin:settings','系统配置','menu',NULL,'settings','/settings','views/SettingsView.vue',70),
('admin:settings:update','修改配置','button','admin:settings',NULL,NULL,NULL,10),
('admin:rbac:tenants:domains','管理租户域名','button','admin:rbac:tenants',NULL,NULL,NULL,80);
INSERT INTO flare_iam_http_route_policies(method,path_pattern,permission_id,bypass,priority)
SELECT x.method,x.path,p.id,FALSE,1000 FROM (VALUES
('GET','/api/v1/admin/system/settings','admin:settings'),
('PUT','/api/v1/admin/system/settings','admin:settings:update'),
('GET','/api/v1/admin/system/domains','admin:rbac:tenants:domains'),
('PUT','/api/v1/admin/system/domains','admin:rbac:tenants:domains')
) AS x(method,path,code) JOIN flare_iam_permissions p ON p.code=x.code;
INSERT INTO flare_iam_tenant_permissions(tenant_id,permission_id) SELECT t.id,p.id FROM flare_iam_tenants t CROSS JOIN flare_iam_permissions p WHERE p.code LIKE 'admin:settings%' ON CONFLICT DO NOTHING;
INSERT INTO flare_iam_role_permissions(role_id,permission_id) SELECT r.id,tp.permission_id FROM flare_iam_roles r JOIN flare_iam_tenant_permissions tp ON tp.tenant_id=r.tenant_id JOIN flare_iam_permissions p ON p.id=tp.permission_id WHERE r.code='admin' AND p.code LIKE 'admin:settings%' ON CONFLICT DO NOTHING;
