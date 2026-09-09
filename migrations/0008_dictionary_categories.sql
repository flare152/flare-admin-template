CREATE TABLE flare_dictionary_categories (
 id VARCHAR(20) PRIMARY KEY DEFAULT nextval('sq_global_numeric_id')::text,
 tenant_id VARCHAR(20) NOT NULL REFERENCES flare_iam_tenants(id) ON DELETE CASCADE,
 code VARCHAR(64) NOT NULL, name VARCHAR(128) NOT NULL, sort_order INTEGER NOT NULL DEFAULT 0,
 UNIQUE(tenant_id,code), UNIQUE(tenant_id,id)
);
ALTER TABLE flare_dictionaries ADD COLUMN category_id VARCHAR(20);
ALTER TABLE flare_dictionaries ADD CONSTRAINT dictionary_category_tenant_fk
 FOREIGN KEY(tenant_id,category_id) REFERENCES flare_dictionary_categories(tenant_id,id);
CREATE INDEX ON flare_dictionaries(tenant_id,category_id);
INSERT INTO flare_iam_permissions(code,name,resource_type,parent_code,sort_order)
 VALUES('admin:system','系统管理','menu',NULL,30);
UPDATE flare_iam_permissions SET parent_code='admin:system'
 WHERE code IN ('admin:dictionaries','admin:jobs','admin:files','admin:logs','admin:settings');
-- Ancestors are included by IAM when a child is granted; existing role grants stay intact.
INSERT INTO flare_iam_tenant_permissions(tenant_id,permission_id)
 SELECT t.id,p.id FROM flare_iam_tenants t CROSS JOIN flare_iam_permissions p WHERE p.code='admin:system';
-- Category administration follows the existing dictionary CRUD grants.
INSERT INTO flare_iam_http_route_policies(method,path_pattern,permission_id,bypass,priority)
 SELECT x.method,x.path,p.id,FALSE,1000 FROM (VALUES
 ('GET','/api/v1/admin/system/dictionary-categories','admin:dictionaries'),
 ('POST','/api/v1/admin/system/dictionary-categories','admin:dictionaries:create'),
 ('PUT','/api/v1/admin/system/dictionary-categories/*','admin:dictionaries:update'),
 ('DELETE','/api/v1/admin/system/dictionary-categories/*','admin:dictionaries:delete')
 ) AS x(method,path,code) JOIN flare_iam_permissions p ON p.code=x.code;
-- Authentication and tenant scope are still mandatory; business forms need no management grant.
INSERT INTO flare_iam_http_route_policies(method,path_pattern,bypass,priority)
 VALUES('GET','/api/v1/admin/system/dictionary-options/*',TRUE,1000);
