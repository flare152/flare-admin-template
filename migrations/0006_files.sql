CREATE TABLE flare_files (
 id VARCHAR(20) PRIMARY KEY DEFAULT nextval('sq_global_numeric_id')::text,
 tenant_id VARCHAR(20) NOT NULL REFERENCES flare_iam_tenants(id) ON DELETE CASCADE,
 name VARCHAR(180) NOT NULL,size_bytes BIGINT NOT NULL CHECK(size_bytes BETWEEN 1 AND 10485760),
 sha256 VARCHAR(64) NOT NULL,created_by VARCHAR(20) NOT NULL,
 created_at BIGINT NOT NULL DEFAULT ms_now(),updated_at BIGINT NOT NULL DEFAULT ms_now(),UNIQUE(tenant_id,id)
);
CREATE INDEX ON flare_files(tenant_id,created_at DESC,id DESC);
CREATE TABLE flare_file_contents (
 tenant_id VARCHAR(20) NOT NULL,file_id VARCHAR(20) NOT NULL,content BYTEA NOT NULL,
 PRIMARY KEY(tenant_id,file_id),FOREIGN KEY(tenant_id,file_id) REFERENCES flare_files(tenant_id,id) ON DELETE CASCADE
);
INSERT INTO flare_iam_permissions(code,name,resource_type,parent_code,route_name,route_path,component_path,sort_order) VALUES
('admin:files','文件管理','menu',NULL,'files','/files','views/FilesView.vue',45),
('admin:files:upload','上传文件','button','admin:files',NULL,NULL,NULL,10),
('admin:files:update','重命名','button','admin:files',NULL,NULL,NULL,20),
('admin:files:download','下载文件','button','admin:files',NULL,NULL,NULL,30),
('admin:files:delete','删除文件','button','admin:files',NULL,NULL,NULL,40);
INSERT INTO flare_iam_http_route_policies(method,path_pattern,permission_id,bypass,priority)
SELECT x.method,x.path,p.id,FALSE,1000 FROM (VALUES
('GET','/api/v1/admin/system/files','admin:files'),
('POST','/api/v1/admin/system/files','admin:files:upload'),
('PUT','/api/v1/admin/system/files/*','admin:files:update'),
('DELETE','/api/v1/admin/system/files/*','admin:files:delete'),
('GET','/api/v1/admin/system/files/*/download','admin:files:download')
) AS x(method,path,code) JOIN flare_iam_permissions p ON p.code=x.code;
INSERT INTO flare_iam_tenant_permissions(tenant_id,permission_id) SELECT t.id,p.id FROM flare_iam_tenants t CROSS JOIN flare_iam_permissions p WHERE p.code='admin:files' OR p.code LIKE 'admin:files:%' ON CONFLICT DO NOTHING;
INSERT INTO flare_iam_role_permissions(role_id,permission_id) SELECT r.id,tp.permission_id FROM flare_iam_roles r JOIN flare_iam_tenant_permissions tp ON tp.tenant_id=r.tenant_id JOIN flare_iam_permissions p ON p.id=tp.permission_id WHERE r.code='admin' AND (p.code='admin:files' OR p.code LIKE 'admin:files:%') ON CONFLICT DO NOTHING;
