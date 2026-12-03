# 完整示例：资产管理

> 资产模块位于 `crates/flare-admin-asset`、`server/src/interface/http/asset/` 与 `platform_asset` schema，按手写模块维护。

入口：租户管理员登录 → 业务示例 → 资产管理。平台账号只管理平台范围，不显示租户资产。模板自带两条演示资产，可编辑和删除；新建租户资产列表为空。

## 能力与边界

维护资产编码、名称、存放位置、保管人、备注、数量和启停状态。支持按编码或名称搜索、分页、新增、编辑、删除、更新时间展示；按租户隔离，编码租户内唯一，数量为非负整数。这是资产台账示例，不包含折旧、采购或出入库流水。

页面沿用固定查询、可选操作栏、可滚动表格和固定分页。保管人暂为自由文本，展示生成单表后如何继续补充业务规则。

## 状态使用数据字典

列表标签通过 `useDictionary('common_status')` 获取，编辑表单复用 `DictionarySelect`。字典值 `enabled` 对应 `is_active=true`，`disabled` 对应 `false`；显示名称可按租户修改，业务值保持稳定。状态字典加载失败或选择无效时不提交；列表刷新会重新加载标签，未知值显示原始编码。

默认租户已内置“通用状态”。其他租户使用资产示例前，需在该租户的数据字典中创建并启用 `common_status`，添加 `enabled`、`disabled` 两项；无需授予业务用户字典管理权限。该示例仍是二态资产，不会将新增字典值自动扩展成新的领域状态。

## 从生成到业务实现

1. 生成源为 `examples/modules/asset.json`，当初由旧版生成器（编号迁移与 `src/modules` 布局）生成，随后手工迁到现在的上下文布局。现在的生成器对同一定义产出相同的骨架：`crates/flare-admin-asset`（`api.rs`、`resources/schema.sql`、domain / application / infrastructure）、`server/src/interface/http/asset/`、路由表行、`contracts/management/fragments/asset.json` 与前端 api / viewmodel / view。
2. 在生成结果上补充了非负数量规则（领域校验与数据库 CHECK）、资产编辑表单、状态字典与“业务示例”菜单分组。
3. 已生成模块进入手工维护阶段，不再次覆盖生成。继续新增模块请从 `article.json` 修改定义开始，见 [快速生成业务模块](code-generation.md)。

## 手动验收

- 新增 `LAPTOP-001`，填写名称、位置、保管人和数量，保存后搜索该编码。
- 编辑数量与启停状态，确认更新时间变化。
- 重复创建相同编码应提示冲突；负数应被拒绝。
- 两个浏览器打开同一资产，先后保存：后保存的旧版本返回冲突，输入不会丢失；关闭后刷新列表获取新版本再编辑。
- 删除前显示确认；删除后搜索该编码为空。
- 普通角色只授权 `admin:assets` 时可查询，无新增、编辑、删除按钮，接口同样拒绝写入。
- 切换另一租户不能查看、修改或删除原租户资产。

API 基址 `/api/v1/admin/system/assets`，GET 列表及 `/{id}` 详情，POST 新建，PUT 更新，DELETE 删除。更新携带 `{revision,input}`，删除携带 `?revision=`；旧版本返回 409，跨租户 ID 返回 404，未登录 401，无权限 403。

## 验证命令

`make check`、`make test`（含 `make test-codegen`：在模板副本里生成 `article.json` 并跑全部门禁）。
