# 完整示例：资产管理

> 资产模块现在位于 `crates/flare-admin-asset`、`server/src/interface/http/asset/` 与 `platform_asset` schema；生成器更新前它按手写模块维护。

入口：租户管理员登录 → 业务示例 → 资产管理。平台账号只管理平台范围，不显示租户资产。模板自带两条演示资产，可编辑和删除；新建租户资产列表为空。

## 能力与边界

维护资产编码、名称、存放位置、保管人、备注、数量和启停状态。支持按编码或名称搜索、分页、新增、编辑、删除、更新时间展示；按租户隔离，编码租户内唯一，数量为非负整数。这是资产台账示例，不包含折旧、采购或出入库流水。

页面沿用固定查询、可选操作栏、可滚动表格和固定分页。保管人暂为自由文本，展示生成单表后如何继续补充业务规则。

## 状态使用数据字典

列表标签通过 `useDictionary('common_status')` 获取，编辑表单复用 `DictionarySelect`。字典值 `enabled` 对应 `is_active=true`，`disabled` 对应 `false`；显示名称可按租户修改，业务值保持稳定。状态字典加载失败或选择无效时不提交；列表刷新会重新加载标签，未知值显示原始编码。

默认租户已内置“通用状态”。其他租户使用资产示例前，需在该租户的数据字典中创建并启用 `common_status`，添加 `enabled`、`disabled` 两项；无需授予业务用户字典管理权限。该示例仍是二态资产，不会将新增字典值自动扩展成新的领域状态。

## 从生成到业务实现

1. 生成源为 `examples/modules/asset.json`。实际执行了生成器的预览与 `--write --grant-admin`，生成清单保存在 `.flare/modules/asset.json`。
2. 生成骨架位于 `crates/flare-admin-asset`：domain 校验聚合，application/commands 与 queries 分离，通过独立 Repository/ReadModel 端口访问 PostgreSQL。
3. `src/modules/asset.rs` 只从已验证 Actor 提取租户身份并调用用例；生成器注册接口、权限策略和动态前端路由。
4. 在生成结果上补充非负数量规则、中文验证消息、资产编辑表单和状态标签。`0010_asset_example.sql` 追加数据库 CHECK、业务示例菜单分组及默认租户演示数据；保留原生成迁移 `0009_asset.sql`。
5. 已生成模块进入手工维护阶段，不再次覆盖生成。继续新增模块请从 `article.json` 修改定义开始。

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

`make check`、`make test`、`make test-codegen`。HTTP 测试自动发现模块清单，验证实际资产 CRUD、校验、唯一冲突、权限、跨租户与版本冲突。生成器测试使用独立 probe 模块，避免与内置资产重名。
