# 架构与边界

模块化单体，DDD + CQRS + 六边形。一个上下文一个 crate、一个 PostgreSQL schema；服务端可执行 crate 只做入口和装配。

## 分层与依赖

```text
server/interface/http/<ctx>   取 Actor → 请求体转命令 / 查询 → 调一个 handler → 映射响应
        ↓ 只经 <ctx>::api
crates/<ctx>/application      CommandHandler / QueryHandler、作业
        ↓
crates/<ctx>/domain           聚合、值对象、端口；不依赖 sqlx / axum
        ↑ 实现端口
crates/<ctx>/infrastructure   PostgreSQL 读写仓储、适配器
```

- 跨 crate 只能 `use other::api::*`（`scripts/check-architecture.py` 拦截）。
- HTTP 层不执行 SQL；SQL 只在上下文的 infrastructure 和 `server/src/bootstrap`。
- 命令在同一事务里完成幂等记录、状态迁移、审计意图与 outbox；事务里不做远程调用。
- 查询路由只拿只读连接池（reader 登录），不写库。

## 路由与权限

`server/src/interface/http/routes.rs` 是唯一路由表：IAM 行来自 `flare-admin-http` 的 `session_routes()` / `staff_routes()`，其余是模板自己的行；每行写方法、路径、处理函数、命令或查询、访问级别（匿名 / 会话 / 权限码）、标记（审计原因必填、幂等键、请求体上限、不缓存）。`flare_admin_http::router` 由它挂 axum 路由并把 guard 挂在各自的行上，`route_catalog` 由它导出 `contracts/admin/fragments/platform-routes.json`；`scripts/permissions_catalog.py` 由快照生成权限目录，`scripts/management_contract.py` 校验每条路由都有契约。权限码由代码拥有，没有数据库里的菜单或路由策略。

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
