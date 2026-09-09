-- Evolve the generated module without editing its original migration.
ALTER TABLE flare_assets ADD CONSTRAINT asset_nonnegative_quantity CHECK(quantity >= 0);
INSERT INTO flare_iam_permissions(code,name,resource_type,parent_code,sort_order)
 VALUES('admin:examples','业务示例','menu',NULL,80);
UPDATE flare_iam_permissions SET parent_code='admin:examples' WHERE code='admin:assets';
INSERT INTO flare_iam_tenant_permissions(tenant_id,permission_id)
 SELECT t.id,p.id FROM flare_iam_tenants t CROSS JOIN flare_iam_permissions p WHERE p.code='admin:examples';
-- Demonstration data belongs only to the built-in development tenant; new tenants start empty.
INSERT INTO flare_assets(tenant_id,code,name,location,custodian,description,quantity,is_active)
 SELECT id,'DEMO-LAPTOP','办公笔记本电脑','总部 · 设备室','行政部','示例数据，可编辑或删除',5,TRUE FROM flare_iam_tenants WHERE code='default'
 ON CONFLICT(tenant_id,code) DO NOTHING;
INSERT INTO flare_assets(tenant_id,code,name,location,custodian,description,quantity,is_active)
 SELECT id,'DEMO-MONITOR','备用显示器','总部 · 仓库','行政部','示例数据，可编辑或删除',2,FALSE FROM flare_iam_tenants WHERE code='default'
 ON CONFLICT(tenant_id,code) DO NOTHING;
