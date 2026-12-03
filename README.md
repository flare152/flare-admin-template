# flare-admin-template

Rust + Vue 的通用管理后台模板：模块化单体，DDD + CQRS，按上下文分 crate、分 schema，员工会话、角色权限、多租户、审计、任务调度开箱即用。

## 快速启动

环境：Rust 1.94+、Node.js 22+、Python 3、OpenSSL、本机 PostgreSQL 16+（当前系统用户能建角色和数据库）。

```sh
make setup     # 生成 .env 与随机密钥，建 4 个数据库登录与集群角色、建库、初始化、创建平台管理员、安装前端依赖
make dev       # 后端 127.0.0.1:8088（API + 后台任务）
# 另开终端
make web       # 前端 http://localhost:5188
```

用 `platform_admin` 登录，初始密码是 `.env` 里的 `BOOTSTRAP_PASSWORD`，首次登录须改密。数据库角色 `platform_*` 是集群级的，建议给本项目用独立的 PostgreSQL 实例（`PGHOST` / `PGPORT` 指定），不要和其他使用同名角色的项目共用集群。本地开发通过 `http://localhost` 访问（只有回环地址允许不走 HTTPS）。重复执行 `make setup` 不会重置已有数据库与密码。Docker Compose 部署见 [部署](docs/deployment.md)。

## 能力

| 上下文 | crate | 能力 |
| --- | --- | --- |
| 共享内核 | flare-admin-kernel | 错误与故障码、TenantId、分页、多语言、雪花 ID 与 ID 租约、JWT、加密、UnitOfWork、命令幂等、调度器（租约、栅栏、超时） |
| 身份与权限 | flare-admin-iam | Cookie 员工会话 + CSRF、刷新族、个人访问令牌、MFA、临时提权（JIT）、员工邮件、破窗账号、角色与绑定、代码所有的权限目录、租户权限池、Cap 人机验证、角色变更事件 |
| 租户 | flare-admin-tenancy | 租户创建（连同所有者）、改名、停用与恢复 |
| 审计 | flare-admin-audit | 写操作审计、请求与任务证据、审计原因 |
| 设置 | flare-admin-settings | 平台与租户两级配置、登录域名 |
| 公告 | flare-admin-notices | 平台公告与员工可见的生效公告 |
| 字典 | flare-admin-dictionary | 字典、分类、选项、多语言 |
| 文件 | flare-admin-files | 上传、下载、重命名、删除，10 MB 以内存库 |
| 资产 | flare-admin-asset | 业务模块示例 |

## 项目结构

```text
crates/flare-admin-<ctx>/   一个上下文一个 crate：api.rs（对外面）、domain/、application/、infrastructure/、
                            resources/schema.sql（本上下文的初始模型，api::SCHEMA）
server/                     可执行 crate flare-admin：interface/http/<ctx>/（薄处理函数 + DTO）、
                            interface/http/routes.rs（唯一路由表）、guard/（会话、CSRF、权限、审计原因、幂等）、
                            bootstrap/（配置、装配、初始化、数据库角色）
contracts/admin/            由路由表导出的路由快照与权限目录
contracts/management/       管理面 OpenAPI 契约（片段 + 构建产物 + 源码指纹）
frontend/admin/             Vue 3 + Naive UI 管理前端
tools/flare-codegen/        模块生成器（随 P5 更新到新布局）
scripts/                    setup、权限目录与契约构建、架构与 i18n 检查
```

## 宿主如何接入

模板自己零宿主代码就能运行：`server/src/bootstrap/wire/iam.rs` 的 `host()` 与 `AppState::tenants()` 接的都是下面的空实现。产品（例如 IM 控制台）把同一批上下文 crate 当库用，在自己的装配根换成自己的实现。端口方法都在调用方的事务里执行，拿到的是 kernel 的 `InTx`（不直接暴露 sqlx `Transaction`），只做本地数据库读写，不做远程调用。

| 扩展点 | 默认 | 宿主提供自己的 |
| --- | --- | --- |
| 权限目录 `flare_admin_iam::api::PermissionCatalog` | 模板 server `include_str!` 自己的 `contracts/admin/permissions.catalog.json` | `PermissionCatalog::parse(include_str!(".../permissions.catalog.json"))?` 放进 `IamHost.catalog`；解析时一次校验（码、路由、内置角色、每角色上限） |
| 租户资源 `flare_admin_kernel::api::resources::TenantResources` | `NoResources`：租户不拥有资源，会话不带资源 ID，带资源范围的审计事件一律拒绝 | 实现 `owned_by(tx, tenant)`（升序、去重、≤64，每个 ID 1–64 字节、无控制字符，规则见 `resources::resource_id`）与 `owner(tx, resource)`，放进 `IamHost.resources`，传给 `audit::api::Store::new(pool, resources)`；带资源范围的审计写入（`record`、`jobs::effect`、`record_change`）传 `ResourceScope { id, owners }`，所属租户一律由端口在同一事务里给出 |
| 角色额外授权 `flare_admin_iam::api::RoleGrants` | `NoRoleGrants`：角色只有目录码 | 实现 `codes(tx, tenant, roles)`（并入租户范围的 `extended_authority`，先经 `PermissionCatalog::check_extra_grants` 校验：不得是目录码、平台专属码或 IAM 平台 RBAC 码，格式合法且不超过每角色上限，否则整次读取拒绝）与 `check_assignable(tx, role, assigner)`（委派分配角色前否决），放进 `IamHost.grants` |
| 租户钩子 `flare_admin_tenancy::api::TenantHook` | `NoTenantHook` | 实现 `activity_changed(tx, tenant, active)`，在停用 / 恢复租户的同一事务里更新宿主自己的行；不建跨 schema 外键，用 `tenant_parent::lock_existing_tenant` 锁父行；作为 `tenancy::api::Postgres::new(..., hook)` 的最后一个参数 |
| 人机验证与邮件 | 未配置 Cap / SMTP 时 `Captcha::default()`、不起邮件投递 | 宿主从自己的配置读出后传 `Captcha::new(CaptchaConfig { .. })`、`SmtpDelivery::new(SmtpConfig { .. })`；上下文 crate 不读环境变量 |
| 初始模型 | `server/src/bootstrap/initial/schema.rs` 按依赖顺序拼接各上下文的 `api::SCHEMA` / `api::SEEDS` | 宿主把这些常量与自己上下文的 SQL 拼成自己的初始模型，不复制 |

宿主还可以直接用的通用能力：`role_bindings::extended_authority`（目录码 + 宿主授权 + 资源）、`iam::api::Postgres::credential_authority`（`session:` / `pat:` 凭证存活 + 扩展权限，一个 REPEATABLE READ 快照）、`BoundStaffSessions::{command_assurance, recheck_command_assurance_in}`（新鲜 MFA 会话对单个命令的再认证，带审计；复核在宿主的命令事务里执行并持有行锁到提交，`command_id` 由宿主去重）、`audit::api::transaction::record_change`（`<context>.<verb>` 变更证据）、`tenancy::api::Postgres::provision_tenant_in`（在调用方事务里建租户与所有者；会给调用方事务设 2 s 锁等待与 5 s 语句上限并取全局角色包锁，应在工作单元早期调用）。

## 质量门禁

```sh
make check   # 架构与 i18n 检查、权限目录与契约漂移、fmt、clippy、前端格式与构建
make test    # Rust 单元与集成测试（依赖数据库的测试默认忽略）
make contract  # 路由变更后重生成路由快照、权限目录与契约
make test-pg   # 依赖数据库的测试（--ignored），在私有临时集群上逐个运行
```

`make test-pg`（`scripts/test-pg.py`）用本机 PostgreSQL 16+（默认 Homebrew `postgresql@18`，可用 `PG_BIN` 指定 bin 目录）的 `initdb` 在 `/private/tmp/flare-id-lease.*` 建两个只监听 127.0.0.1、trust 认证的临时集群：19886 装平台角色，供各测试建自己的库；19887 不带平台角色，供连接池测试自己建角色。脚本为每个测试二进制准备好库、角色与环境变量，逐个运行，结束（含失败与中断）后停库并删除目录。它不连接任何已有集群，不用 5432/5433，也不起容器（podman 虚拟机时钟漂移会打断 ID 租约）；19886 或 19887 被占用时直接退出。只跑一部分：`python3 scripts/test-pg.py staff_mfa`。

更多说明见 [架构](docs/architecture.md)、[接口契约](docs/api-contract.md)、[登录与配置](docs/login-and-settings.md)。
