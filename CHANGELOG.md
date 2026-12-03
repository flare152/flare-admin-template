# 变更记录

## v0.2.1（未发布）

宿主扩展点：模板零宿主代码可独立运行，IM 控制台等宿主通过下列端口接入，全部经各 crate 的 `api.rs` 暴露。接入方式见 README「宿主如何接入」。

- 权限目录随 `IamHost` 注入：`PermissionCatalog::parse(&'static str)` 一次校验（含每角色 1024 码上限）；iam 不再内嵌模板的目录文件，同步、校验、内置角色、租户开通与目录读模型都读注入的目录。删除全局的平台专属码登记（`register_tenant_pool_forbidden_codes`），由目录的 `platform_only_roots` 表达。
- 上下文 crate 不读环境变量：`Captcha::new(CaptchaConfig)`、`SmtpDelivery::new(SmtpConfig)`，环境变量只在 server 启动处读取。
- 去掉 search_path 桥：运行连接只设 `search_path=pg_catalog,public`；`check-architecture.py` 要求 SQL 的 FROM / JOIN / INSERT INTO / UPDATE / DELETE FROM 目标是 `schema.table`、CTE 或 `pg_*`（带自测）。
- 租户资源端口 `kernel::api::resources::{TenantResources, NoResources}`：`extended_authority` 在同一事务里填入租户资源 ID；审计 `Store::new(pool, resources)` 把资源范围的事件记到所属租户；`Scope::of_resource`。审计列 `app_id` 改名 `resource_id`（初始模型与契约）。
- 角色额外授权端口 `iam::api::{RoleGrants, NoRoleGrants}`：并入租户范围的扩展权限，委派分配角色前可否决；`staff_authority` 与 `require_resource_permission` 只看目录码。`IamHost { catalog, resources, grants }`。
- 凭证存活读 `credential_authority(subject, tenant, credential)`：`session:` / `pat:` 存活与扩展权限在一个 REPEATABLE READ 快照里读。
- 命令再认证 `BoundStaffSessions::{command_assurance, recheck_command_assurance}` → `CommandAssurance`，审计 `staff_command_assurance_effect`。
- 通用变更证据 `audit::api::transaction::record_change(tx, Change { .. }, context)`，`Event::AccessChange` 的动作改为通用的 `<context>.<verb>`，`affected_apps` 改名 `affected`。
- 租户：`Postgres::provision_tenant_in(tx, actor, CreateTenant)` 在调用方事务里建租户与所有者；`TenantHook { activity_changed }` / `NoTenantHook`。
- 初始模型按上下文拆成各 crate 的 `resources/schema.sql`（`api::SCHEMA`，kernel 与 iam 另有 `api::SEEDS`），server 按依赖顺序拼接；删除 `initial/`。
- `make test-pg`（`scripts/test-pg.py`）：在私有临时 PostgreSQL 集群上逐个运行全部依赖数据库的测试。

无存量迁移：正式发布前全部按初始模型直接修改，旧开发库重建。
