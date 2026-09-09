ALTER TABLE flare_dictionaries ADD COLUMN name_i18n JSONB NOT NULL DEFAULT '{}' CHECK(jsonb_typeof(name_i18n)='object');
ALTER TABLE flare_dictionary_items ADD COLUMN label_i18n JSONB NOT NULL DEFAULT '{}' CHECK(jsonb_typeof(label_i18n)='object');
ALTER TABLE flare_dictionary_categories ADD COLUMN name_i18n JSONB NOT NULL DEFAULT '{}' CHECK(jsonb_typeof(name_i18n)='object');
-- Only translate unchanged built-in defaults; tenant-maintained labels are preserved.
UPDATE flare_dictionaries SET name_i18n='{"en-US":"Common status"}' WHERE code='common_status' AND name='通用状态';
UPDATE flare_dictionary_items i SET label_i18n=jsonb_build_object('en-US',CASE i.value WHEN 'enabled' THEN 'Enabled' ELSE 'Disabled' END)
FROM flare_dictionaries d WHERE i.dictionary_id=d.id AND i.tenant_id=d.tenant_id AND d.code='common_status'
AND ((i.value='enabled' AND i.label='启用') OR (i.value='disabled' AND i.label='停用'));
