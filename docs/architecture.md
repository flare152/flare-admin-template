# 架构与边界

模块化单体，DDD + CQRS + 六边形。一个上下文一个 crate、一个 PostgreSQL schema；服务端可执行 crate 只做入口和装配。

## 目录归属

| 目录 | 归属 | 内容 |
| --- | --- | --- |
| `crates/` | 模板 | 基础库（kernel、http、storage-s3）、平台上下文（iam、audit、tenancy、settings、files、dictionary、notices）与它们的 HTTP 适配器 `flare-admin-web`。下游项目整体随模板升级，不在这里写业务。 |
| `modules/` | 项目 | 业务上下文，一个上下文一个 crate，从领域到 HTTP 自成一体：除 domain / application / infrastructure 外还有 `interface`（薄处理函数与本模块的路由行，经 `api::routes` 交给宿主）；`flare-codegen` 生成到这里，示例为 `modules/flare-admin-asset`。 |
| `server/` | 项目 | 装配根：配置、`AppState`（实现 `AdminHost` 与 `PlatformHost`）、初始化、语言包，以及只做拼接的路由表；不放处理函数，也不放领域模型。 |

依赖方向是 `server → modules → crates`：业务模块可以用平台上下文的 `api`，`crates/` 里的任何 crate 都不能依赖 `modules/`（`scripts/check-architecture.py` 检查 Cargo.toml 与代码引用）。

## 分层与依赖

```text
crates/flare-admin-web/<ctx>         平台上下文的 HTTP 适配器：取 Actor → 请求体转命令 / 查询 → 调一个 handler → 映射响应
modules/<ctx>/interface              业务模块自己的 HTTP 适配器与路由行（同上）
        ↓ 只经 <ctx>::api（模块的 interface 用本 crate 的 application）
{crates|modules}/<ctx>/application    CommandHandler / QueryHandler、作业
        ↓
{crates|modules}/<ctx>/domain         聚合、值对象、端口；不依赖 sqlx / axum
        ↑ 实现端口
{crates|modules}/<ctx>/infrastructure PostgreSQL 读写仓储、适配器
```

- 跨 crate 只能 `use other::api::*`（`scripts/check-architecture.py` 拦截）。
- HTTP 适配器（`flare-admin-http`、`flare-admin-web`、模块的 `interface`）不执行 SQL；SQL 只在上下文的 infrastructure 和 `server/src/bootstrap`。处理函数对宿主状态泛型（`S: AdminHost` / `S: PlatformHost`），用 `s.pool()` 取连接池，查询行拿到的就是只读池。
- 平台上下文不依赖 `flare-admin-http` / `flare-admin-web`；业务模块只有 `interface` 层可以用 axum 与 `flare-admin-http`。
- 命令在同一事务里完成幂等记录、状态迁移、审计意图与 outbox；事务里不做远程调用。
- 查询路由只拿只读连接池（reader 登录），不写库。

## 路由与权限

`server/src/interface/http/routes.rs` 是唯一路由表，只做拼接：IAM 行来自 `flare-admin-http` 的 `session_routes()` / `staff_routes()`，平台行来自 `flare-admin-web` 的 `platform_routes()` / `catalog_routes()`，业务行来自各模块的 `api::routes()`（行写在 `modules/<crate>/src/interface.rs`）；每行写方法、路径、处理函数、命令或查询、访问级别（匿名 / 会话 / 权限码）、标记（审计原因必填、幂等键、请求体上限、不缓存）。`flare_admin_http::router` 由它挂 axum 路由并把 guard 挂在各自的行上，`route_catalog` 由它导出 `contracts/admin/fragments/platform-routes.json`；`scripts/permissions_catalog.py` 由快照生成权限目录，`scripts/management_contract.py` 校验每条路由都有契约。权限码由代码拥有，没有数据库里的菜单或路由策略。

## 多租户与权限

- 员工属于平台（`tenant_id` 为空）或某个租户；会话里的租户来自服务端校验的会话，请求头不能切换。
- 角色绑定目标为平台或租户；租户角色的权限不超过租户权限池，平台专属权限码不进任何租户池。
- 内置角色：平台管理员、平台审计员、平台安全官、租户所有者、租户管理员、租户只读成员。
- 会话令牌里的 `resources` 是租户内资源列表，模板为空；宿主可经端口填充（如把业务应用注册为资源）。

## 角色变更事件

角色或绑定变化时，iam 在同一事务里写 `platform_iam.role_change_events`（含版本、角色授权、吊销会话、验证公钥）。模板自身不消费；需要把权限投影到其他系统的宿主读取并确认这些事件，`iam_retention` 任务清理已确认或超过 7 天的事件。

## 数据库

- 全新部署的唯一模型按上下文拆开：每个上下文 crate 的 `resources/schema.sql`（种子在 `resources/seeds.sql`）经 `api::SCHEMA` / `api::SEEDS` 导出，`server/src/bootstrap/initial/schema.rs` 按依赖顺序（kernel、tenancy、iam、audit、notices、dictionary、files、asset）拼接。`flare-admin initialize` 用 migrate 登录（库所有者，是各 owner 角色的成员）在一个事务里建 schema、种子、权限目录与版本，拒绝非空库和 api / worker / superuser 身份，完全一致的重放只做校验；服务只校验，不执行 DDL。每个上下文一个 schema，由 NOLOGIN 的 `platform_<ctx>_owner` 拥有，`*_read` 视图 schema 供跨上下文只读。宿主（如 IM 控制台）可以把这些常量与自己的上下文拼成它的初始模型，不复制 SQL。
- 每个上下文的 schema 由 NOLOGIN 的 `platform_<ctx>_owner` 拥有；api / worker / reader 三种运行登录权限各不相同，reader 只有 SELECT。
- 正式发布前只有一个初始模型，不写增量升级脚本。
