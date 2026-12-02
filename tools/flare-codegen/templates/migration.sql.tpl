-- Generated once. Add a new migration for subsequent schema changes.
CREATE TABLE @@table@@ (
 id VARCHAR(20) PRIMARY KEY DEFAULT nextval('sq_global_numeric_id')::text,
 tenant_id VARCHAR(20) NOT NULL REFERENCES flare_iam_tenants(id) ON DELETE CASCADE,
 code VARCHAR(64) NOT NULL CHECK(length(trim(code))>0),
 name VARCHAR(128) NOT NULL CHECK(length(trim(name))>0),
@@sql_fields@@
 revision BIGINT NOT NULL DEFAULT 1 CHECK(revision>0),
 created_at BIGINT NOT NULL DEFAULT ms_now(),updated_at BIGINT NOT NULL DEFAULT ms_now(),
 UNIQUE(tenant_id,code)
);
CREATE INDEX ON @@table@@(tenant_id,created_at DESC,id DESC);
INSERT INTO flare_iam_permissions(code,name,resource_type,parent_code,route_name,route_path,component_path,sort_order) VALUES
('admin:@@resource@@',@@sql_title@@,'menu',NULL,'@@resource@@','/@@resource@@','views/@@Entity@@View.vue',80),
('admin:@@resource@@:create','新增','button','admin:@@resource@@',NULL,NULL,NULL,10),
('admin:@@resource@@:update','编辑','button','admin:@@resource@@',NULL,NULL,NULL,20),
('admin:@@resource@@:delete','删除','button','admin:@@resource@@',NULL,NULL,NULL,30);
INSERT INTO flare_iam_http_route_policies(method,path_pattern,permission_id,bypass,priority)
SELECT x.method,x.path,p.id,FALSE,1000 FROM (VALUES
('GET','/api/v1/admin/system/@@resource@@','admin:@@resource@@'),
('GET','/api/v1/admin/system/@@resource@@/*','admin:@@resource@@'),
('POST','/api/v1/admin/system/@@resource@@','admin:@@resource@@:create'),
('PUT','/api/v1/admin/system/@@resource@@/*','admin:@@resource@@:update'),
('DELETE','/api/v1/admin/system/@@resource@@/*','admin:@@resource@@:delete')
) AS x(method,path,code) JOIN flare_iam_permissions p ON p.code=x.code;
INSERT INTO flare_iam_tenant_permissions(tenant_id,permission_id)
SELECT t.id,p.id FROM flare_iam_tenants t CROSS JOIN flare_iam_permissions p
WHERE p.code='admin:@@resource@@' OR p.code LIKE 'admin:@@resource@@:%' ON CONFLICT DO NOTHING;
@@grants@@
