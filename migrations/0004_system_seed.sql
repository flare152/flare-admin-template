INSERT INTO iam_permissions(code,name,resource_type,parent_code,route_name,route_path,component_path,sort_order) VALUES
('admin:overview','工作概览','menu',NULL,'overview','/overview','views/OverviewView.vue',1),
('admin:dictionaries','数据字典','menu',NULL,'dictionaries','/dictionaries','views/DictionaryView.vue',30),
('admin:jobs','定时任务','menu',NULL,'jobs','/jobs','views/JobsView.vue',40),
('admin:logs','操作日志','menu',NULL,'operation-logs','/operation-logs','views/OperationLogsView.vue',50),
('admin:dictionaries:create','新建','button','admin:dictionaries',NULL,NULL,NULL,10),
('admin:dictionaries:update','编辑','button','admin:dictionaries',NULL,NULL,NULL,10),
('admin:dictionaries:delete','删除','button','admin:dictionaries',NULL,NULL,NULL,10),
('admin:jobs:create','新建','button','admin:jobs',NULL,NULL,NULL,10),
('admin:jobs:update','编辑','button','admin:jobs',NULL,NULL,NULL,10),
('admin:jobs:delete','删除','button','admin:jobs',NULL,NULL,NULL,10),
('admin:jobs:run','执行一次','button','admin:jobs',NULL,NULL,NULL,10);
INSERT INTO iam_http_route_policies(method,path_pattern,permission_id,bypass,priority) SELECT x.method,x.path,p.id,x.bypass,x.priority FROM (VALUES
('GET','/api/v1/admin/system/dictionaries','admin:dictionaries',FALSE,1000),
('POST','/api/v1/admin/system/dictionaries','admin:dictionaries:create',FALSE,1000),
('PUT','/api/v1/admin/system/dictionaries/*','admin:dictionaries:update',FALSE,1000),
('DELETE','/api/v1/admin/system/dictionaries/*','admin:dictionaries:delete',FALSE,1000),
('GET','/api/v1/admin/system/dictionaries/*','admin:dictionaries',FALSE,1000),
('GET','/api/v1/admin/system/jobs','admin:jobs',FALSE,1000),
('POST','/api/v1/admin/system/jobs','admin:jobs:create',FALSE,1000),
('PUT','/api/v1/admin/system/jobs/*','admin:jobs:update',FALSE,1000),
('DELETE','/api/v1/admin/system/jobs/*','admin:jobs:delete',FALSE,1000),
('GET','/api/v1/admin/system/jobs/*','admin:jobs',FALSE,1000),
('GET','/api/v1/admin/system/dictionaries/by-code/*','admin:dictionaries',FALSE,1000),
('GET','/api/v1/admin/system/jobs/*/runs','admin:jobs',FALSE,1000),
('POST','/api/v1/admin/system/jobs/*/run','admin:jobs:run',FALSE,1000),
('GET','/api/v1/admin/system/job-handlers','admin:jobs',FALSE,1000),
('GET','/api/v1/admin/system/overview','admin:overview',FALSE,1000),
('GET','/api/v1/admin/system/operation-logs','admin:logs',FALSE,1000),
('POST','/api/v1/admin/auth/logout',NULL::text,TRUE,1000)) AS x(method,path,code,bypass,priority) LEFT JOIN iam_permissions p ON p.code=x.code;
INSERT INTO iam_tenant_permissions(tenant_id,permission_id)
SELECT t.id,p.id FROM iam_tenants t CROSS JOIN iam_permissions p WHERE p.code NOT LIKE 'admin:rbac:tenants%' AND p.code NOT LIKE 'admin:rbac:permissions%' AND p.code NOT LIKE 'admin:rbac:assignments%';
INSERT INTO iam_role_permissions(role_id,permission_id) SELECT r.id,tp.permission_id FROM iam_roles r JOIN iam_tenant_permissions tp ON tp.tenant_id=r.tenant_id WHERE r.code='admin';
INSERT INTO sys_dictionaries(tenant_id,code,name,description) VALUES('1000000000000000001','common_status','通用状态','演示字典：通过编码读取启用的选项');
INSERT INTO sys_dictionary_items(tenant_id,dictionary_id,label,value,sort_order) SELECT tenant_id,id,'启用','enabled',0 FROM sys_dictionaries WHERE code='common_status';
INSERT INTO sys_dictionary_items(tenant_id,dictionary_id,label,value,sort_order) SELECT tenant_id,id,'停用','disabled',1 FROM sys_dictionaries WHERE code='common_status';
INSERT INTO sys_jobs(tenant_id,name,handler,cron,next_run_at) VALUES('1000000000000000001','系统心跳检查','system.heartbeat','0 */5 * * * *',ms_now()+300000);
