-- Generated once. Add a new migration for subsequent schema changes.
CREATE TABLE flare_assets (
 id VARCHAR(20) PRIMARY KEY DEFAULT nextval('sq_global_numeric_id')::text,
 tenant_id VARCHAR(20) NOT NULL REFERENCES flare_iam_tenants(id) ON DELETE CASCADE,
 code VARCHAR(64) NOT NULL CHECK(length(trim(code))>0),
 name VARCHAR(128) NOT NULL CHECK(length(trim(name))>0),
 "location" VARCHAR(128) NOT NULL,
 "custodian" VARCHAR(64) NOT NULL,
 "description" VARCHAR(500) NOT NULL,
 "quantity" INTEGER NOT NULL,
 "is_active" BOOLEAN NOT NULL,
 revision BIGINT NOT NULL DEFAULT 1 CHECK(revision>0),
 created_at BIGINT NOT NULL DEFAULT ms_now(),updated_at BIGINT NOT NULL DEFAULT ms_now(),
 UNIQUE(tenant_id,code)
);
CREATE INDEX ON flare_assets(tenant_id,created_at DESC,id DESC);
INSERT INTO flare_iam_permissions(code,name,resource_type,parent_code,route_name,route_path,component_path,sort_order) VALUES
('admin:assets','资产管理','menu',NULL,'assets','/assets','views/AssetView.vue',80),
('admin:assets:create','新增','button','admin:assets',NULL,NULL,NULL,10),
('admin:assets:update','编辑','button','admin:assets',NULL,NULL,NULL,20),
('admin:assets:delete','删除','button','admin:assets',NULL,NULL,NULL,30);
INSERT INTO flare_iam_http_route_policies(method,path_pattern,permission_id,bypass,priority)
SELECT x.method,x.path,p.id,FALSE,1000 FROM (VALUES
('GET','/api/v1/admin/system/assets','admin:assets'),
('GET','/api/v1/admin/system/assets/*','admin:assets'),
('POST','/api/v1/admin/system/assets','admin:assets:create'),
('PUT','/api/v1/admin/system/assets/*','admin:assets:update'),
('DELETE','/api/v1/admin/system/assets/*','admin:assets:delete')
) AS x(method,path,code) JOIN flare_iam_permissions p ON p.code=x.code;
INSERT INTO flare_iam_tenant_permissions(tenant_id,permission_id)
SELECT t.id,p.id FROM flare_iam_tenants t CROSS JOIN flare_iam_permissions p
WHERE p.code='admin:assets' OR p.code LIKE 'admin:assets:%' ON CONFLICT DO NOTHING;
-- Explicit opt-in: append only this module's grants.
INSERT INTO flare_iam_role_permissions(role_id,permission_id)
SELECT r.id,p.id FROM flare_iam_roles r JOIN flare_iam_tenant_permissions tp ON tp.tenant_id=r.tenant_id JOIN flare_iam_permissions p ON p.id=tp.permission_id
WHERE r.code='admin' AND (p.code='admin:assets' OR p.code LIKE 'admin:assets:%') ON CONFLICT DO NOTHING;
