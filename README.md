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
| 资产 | flare-admin-asset | 业务模块示例（位于 `modules/`） |

## 项目结构

```text
crates/                     模板拥有的平台层：kernel、http 等基础库与 iam、audit、tenancy 等平台上下文；
                            下游项目只随模板升级，不在这里写业务
crates/flare-admin-<ctx>/   一个上下文一个 crate：api.rs（对外面）、domain/、application/、infrastructure/、
                            resources/schema.sql（本上下文的初始模型，api::SCHEMA）
modules/<业务上下文>/        项目拥有的业务上下文，形状与平台上下文相同（示例 modules/flare-admin-asset，
                            flare-codegen 也生成到这里）；crates/ 不得依赖 modules/
crates/flare-admin-http/    通用 HTTP 层（库）：路由表类型与路由器、guard（会话、CSRF、权限、审计原因、幂等、
                            客户端 IP）、响应本地化、员工会话与 IAM 路由
crates/flare-admin-web/     平台上下文的 HTTP 适配器（库）：notices、settings、jobs、audit、tenancy、dictionary、
                            files 的薄处理函数与路由行（platform_routes / catalog_routes），经 PlatformHost 取宿主状态
server/                     可执行 crate flare-admin：interface/http/routes.rs（只拼接 IAM、平台与业务模块的路由行）、
                            bootstrap/（配置、装配、初始化、数据库角色）
contracts/admin/            由路由表导出的路由快照与权限目录
contracts/management/       管理面 OpenAPI 契约（片段 + 构建产物 + 源码指纹）
frontend/admin/             Vue 3 + Naive UI 管理前端
tools/flare-codegen/        单表 CRUD 上下文生成器（docs/code-generation.md）
scripts/                    setup、权限目录与契约构建、架构与 i18n 检查
```

## 宿主如何接入

模板自己零宿主代码就能运行：`server/src/bootstrap/wire/iam.rs` 的 `host()` 与 `AppState::tenants()` 接的都是下面的空实现。产品（例如 IM 控制台）把同一批上下文 crate 当库用，在自己的装配根换成自己的实现。端口方法都在调用方的事务里执行，拿到的是 kernel 的 `InTx`（不直接暴露 sqlx `Transaction`），只做本地数据库读写，不做远程调用。`InTx::of(&mut tx)` 只能从一个打开的事务构造，任意层级都行：`tx.begin()` 开出的保存点同样可以，保存点回滚时端口与审计写入一起撤销；适配器用 `tx.connection()` 拿到连接执行 SQL。审计写入 `record`、`record_current`、`record_change` 与 `jobs::effect` 同样接收 `&mut InTx<'_>`。所有端口 trait 都只收 `InTx`、不出现 sqlx `Transaction`：包括 settings 与 iam 的 `TenantParentGuard`、`ProjectionOutbox`、调度的 `RunEvidence` 与 `TenantParentFence`；父行锁 `tenant_parent::lock_existing_tenant` 与 `job_parent::{lock_existing, lock_active_claim_candidate}` 也收 `&mut InTx<'_>`，锁一直持有到调用方提交。

| 扩展点 | 默认 | 宿主提供自己的 |
| --- | --- | --- |
| 权限目录 `flare_admin_iam::api::PermissionCatalog` | 模板 server `include_str!` 自己的 `contracts/admin/permissions.catalog.json` | `PermissionCatalog::parse(include_str!(".../permissions.catalog.json"))?` 放进 `IamHost.catalog`；解析时一次校验（码、路由、内置角色、每角色上限）。`builtin_roles` 的声明顺序就是显示优先级：员工显示为所持内置角色里排在最前的一个（`StaffAuthority::actor`），宿主自己的内置角色照样按名显示。内置角色只来自目录：目录同步（迁移 / 初始化，`permission_catalog::sync` 或 `sync_in_transaction`）把 `builtin_roles` 逐条写进 `platform_iam.builtin_roles(key, scope_type)`（运行角色只读），`flare_iam_roles.(builtin_key, scope_type)` 以外键引用它，所以目录没声明的键或范围不对的内置角色写不进去；从目录删掉仍被角色引用的键、或改了它的范围时同步失败，不会静默删除。`permission_catalog::validate` 同时核对这张表与目录完全一致；`seed_new_defaults`（含 `initialization::initialize`）发现内置角色没同步就拒绝，要先跑目录同步。已建过内置平台角色的平台，目录同步还会建出新目录新增的内置平台角色（带默认权限），并只把本次新增的权限码按规则补给已有的内置平台角色；租户内置角色不动 |
| 租户资源 `flare_admin_kernel::api::resources::TenantResources` | `NoResources`：租户不拥有资源，会话不带资源 ID，带资源范围的审计事件一律拒绝 | 实现 `owned_by(tx, tenant)`（升序、去重、≤64，每个 ID 1–64 字节、无控制字符，规则见 `resources::resource_id`）与 `owner(tx, resource)`，放进 `IamHost.resources`，传给 `audit::api::Store::new(pool, resources)`；带资源范围的审计写入（`record`、`jobs::effect`、`record_change`）传 `ResourceScope { id, owners }`，所属租户一律由端口在同一事务里给出 |
| 角色额外授权 `flare_admin_iam::api::RoleGrants` | `NoRoleGrants`：角色只有目录码 | 实现 `codes(tx, tenant, roles) -> BTreeMap<角色 ID, 码集>`（一次调用回答同一租户的多个角色，按角色给出各自的码，没有的可省略；回答未被问到的角色、或任一角色的码不过 `PermissionCatalog::check_extra_grants`——不得是目录码、平台专属码或 IAM 平台 RBAC 码，格式合法且不超过每角色上限——整次读取拒绝）与 `check_assignable(tx, role, assigner)`（委派分配角色前否决），放进 `IamHost.grants`。租户范围的 `extended_authority` 取各角色码的并集（每个角色各自校验，并集不设上限：会话里带的是角色 ID 而不是码）；角色包编译时按租户分组，每个租户只调一次 `codes`，各角色的码与目录码合并进该角色的条目与内容哈希：宿主授权一变，下次发布就出新版本，不需要 `force`；校验不过或合并后超过每角色上限时整次发布拒绝、不写任何东西。平台角色从不带宿主授权 |
| 角色变更出口 `flare_admin_iam::api::ProjectionOutbox` | `IamHost::new(catalog, resources, grants)` 装 IAM 自己的 `platform_iam.role_change_events` 出口（版本取自 `platform_iam.role_change_version`） | 实现 `next_version(tx)`（必须严格大于已发布的版本，它就是会话的权限版本；不大于时整次发布拒绝）与 `insert_role_bundle(tx, version, payload)`，构造后替换 `IamHost.outbox`。IAM 的每条写路径（登录与会话、员工与角色管理、邮件找回、MFA、JIT、初始化、租户创建与停用、`role_bundle::publish`）都经这一个出口发布角色变更，版本只有一个来源 |
| 租户钩子 `flare_admin_tenancy::api::TenantHook` | `NoTenantHook` | 实现 `activity_changed(tx, tenant, active)`，在停用 / 恢复租户的同一事务里更新宿主自己的行；不建跨 schema 外键，用 `tenant_parent::lock_existing_tenant` 锁父行；作为 `tenancy::api::Postgres::new(..., hook)` 的最后一个参数 |
| 人机验证与邮件 | 未配置 Cap / SMTP 时 `Captcha::default()`、不起邮件投递 | 宿主从自己的配置读出后传 `Captcha::new(CaptchaConfig { .. })`、`SmtpDelivery::new(SmtpConfig { .. })`；上下文 crate 不读环境变量 |
| 定时任务处理器 | 模板注册 `system.heartbeat`（kernel `api::SEEDS`）与 `role_bundle_publish`、`iam_retention`（iam `api::SEEDS`），都是平台任务 | 处理器在代码里注册进 `Registry`，同时在自己上下文的 `api::SEEDS` 里登记 `INSERT INTO platform_kernel.job_handlers(handler,platform) VALUES('<code>',true\|false)` 并给出默认任务行；数据库外键要求任务的处理器已登记且范围一致（平台任务 `tenant_id='*'` 只能用 `platform=true` 的处理器，租户任务只能用 `platform=false` 的）。用了 kernel 的 `SEEDS` 就要注册 `jobs::Heartbeat`。启动时调用 `scheduler::infrastructure::verify_registered(&mut conn, &registry)`：注册表与登记行必须双向一致、范围相同，否则拒绝启动并列出缺行与多余行的处理器（模板 server 在 `main` 里调用） |
| 设置默认值 `flare_admin_settings::api::SettingsDefaults` | 模板 server `wire::kernel::settings_defaults()`：`bootstrap::project` 的 `SITE_NAME` / `SITE_NAME_EN`（「Flare 管理后台」，`create-project.py` 改写）与登录页文案 | `QueryHandler::new(reads, SettingsDefaults { site_name, site_name_i18n, login_title, .. })`；空库时返回这些值，已存的设置覆盖在上面 |
| 初始模型 | `server/src/bootstrap/initial/schema.rs` 按依赖顺序拼接各上下文的 `api::SCHEMA` / `api::SEEDS` | 宿主把这些常量与自己上下文的 SQL 拼成自己的初始模型，不复制 |

宿主还可以直接用的通用能力：`role_bindings::extended_authority`（目录码 + 宿主授权 + 资源）、`iam::api::Postgres::credential_authority`（`session:` / `pat:` 凭证存活 + 扩展权限，一个 REPEATABLE READ 快照）、`BoundStaffSessions::{command_assurance, recheck_command_assurance_in}`（新鲜 MFA 会话对单个命令的再认证，带审计；复核在宿主的命令事务里执行并持有行锁到提交，`command_id` 由宿主去重）、`audit::api::transaction::record_change`（`<context>.<verb>` 变更证据）、`tenancy::api::Postgres::provision_tenant_in(tx, actor, input, authorized_by)`（在调用方事务里建租户与所有者；`authorized_by` 是授权这次开通的目录权限码，例如宿主审批入驻申请时用自己命令的码，执行者必须是平台员工并在同一事务里仍持有它，目录里没有的码直接拒绝，模板自己的 `create_tenant` 用 `catalog:tenants:create`；会给调用方事务设 2 s 锁等待与 5 s 语句上限并取全局角色包锁，应在工作单元早期调用）。`provision_tenant_in` 与 `recheck_command_assurance_in` 在调用方事务里开一个保存点做自己的工作：成功时并入调用方事务（锁持有到调用方提交），失败时只回滚自己的部分。

### HTTP 层：`flare-admin-http`

通用 HTTP 层是库 crate `crates/flare-admin-http`：路由表类型、guard（宿主凭证 / 员工 cookie / 个人令牌、CSRF 双提交、权限、强制改密、审计原因、请求审计）、幂等命令、可信代理后的客户端 IP、响应本地化，以及员工会话与 IAM 路由。它只经 `api` 依赖 kernel、iam 与 audit，自己不执行 SQL。平台上下文的处理函数在 `crates/flare-admin-web`（宿主状态再实现 `PlatformHost`：任务注册表、文件存储、租户、设置、登录域名与任务仓储的装配，以及语言包），业务模块的处理函数在各自 crate 的 `interface` 层；模板 server 只保留装配、路由拼接与 `main`。

1. 宿主状态实现 `AdminHost`：`pool`、`staff_keys`、`trusted_proxies`、`deployment`、`captcha`、`iam_host` 是访问器；`login_settings(tenant)` 返回租户（`None` 为平台）的有效登录设置 `LoginSettings { captcha_enabled, site_name, site_name_i18n, extra }`：登录、找回密码与邀请读 `captcha_enabled`，`GET /me` 抄 `site_name` / `site_name_i18n`，`GET /auth/options` 把整个值（类型化字段与 `extra` 里的其余登录页字段，如标题、说明）发布为 `settings`（模板从 settings 上下文的 `Effective` 转换而来）。可选覆盖：`credential_sources`（默认空）、`request_correlation`（宿主信任的来源证明的请求 ID，默认 `Ok(None)` 即自己生成）、`replay_scope`（幂等重放时宿主自有路径参数的范围复核，默认 `None` 由库按 `{tenant_id}` 判定）。
2. 路由：`routes! { METHOD "path" => handler, Command|Query, Anonymous|Session|Permission("code"), [flags]; }` 生成 `Vec<Route<S>>`，标记有 `AuditReasonRequired`、`Idempotent`、`BodyLimit(n)`、`NoStore`（凭证类响应，拒绝也带 `Cache-Control: no-store`）。宿主表 = `iam_routes()`（或分开的 `session_routes()` / `staff_routes()`，模板为保持已发布的路由顺序把 `flare_admin_web::platform_routes()` 夹在中间）+ `catalog_routes()` + 各业务模块的 `api::routes()`；要换掉某条 IAM 行就先过滤掉再列自己的。`router(&routes, write, read)` 挂载：查询行拿只读池上的状态，命令行、guard 与幂等拿写池上的状态，同一方法与路径出现两次即 panic。`route_catalog(&routes)` 导出 `contracts/admin/fragments/platform-routes.json` 的 `routes`（见 `server/tests/permission_route_catalog.rs`）。
3. 宿主自己的凭证（例如网关签名的员工上下文）实现 `CredentialSource<S>::authenticate(&S, &HeaderMap)`，按顺序排在员工 cookie 与个人令牌之前：`None` 表示请求不带这种凭证，继续下一个；`Some(Err)` 直接拒绝；`Some(Ok(Authenticated { actor, credential: Credential::Host { credential_id, request_id } }))` 通过。之后 guard 照常做域名归属、权限与强制改密检查；写请求只要带着员工 cookie，不论由哪种凭证认证，都要过该 cookie 的 CSRF 双提交校验；`Host` 凭证本身不带 cookie 族，不能登出（`POST /auth/logout` 返回 403）。`credential_id` 为 `session:<会话族>` 时可用于需要交互会话的操作，IAM 会核对该会话属于此员工、此租户范围且仍存活；`request_id` 作为审计关联 ID。宿主状态里放凭证源的写法见 `server/src/lib.rs` 的 `credential_sources`（模板为空）。
4. 本地化：`Localizer::new(catalogs, fallback)?`，`catalogs` 是 `{"<语言>": {"<键>": "<文案>"}}`，回退语言必须含 `guard::localization::REQUIRED_KEYS` 及所有会出现的错误键（从模板的 `server/resources/i18n/locales` 起步，把自己的键并进去）；`with_field_labels` 给 `error::required` 的字段名配标签，`with_rewrite` 把未登记的错误文本改写成带参数的登记键。最外层挂 `middleware::from_fn_with_state(localizer, guard::localization::response_language)`。

## 质量门禁

```sh
make check   # 架构与 i18n 检查、权限目录与契约漂移、fmt、clippy、前端格式与构建
make test    # Rust 单元与集成测试（依赖数据库的测试默认忽略）
make contract  # 路由变更后重生成路由快照、权限目录与契约
make test-pg   # 依赖数据库的测试（--ignored），在私有临时集群上逐个运行
```

`make test-pg`（`scripts/test-pg.py`）用本机 PostgreSQL 16+（默认 Homebrew `postgresql@18`，可用 `PG_BIN` 指定 bin 目录）的 `initdb` 在 `/private/tmp/flare-id-lease.*` 建两个只监听 127.0.0.1、trust 认证的临时集群：19886 装平台角色，供各测试建自己的库；19887 不带平台角色，供连接池测试自己建角色。脚本为每个测试二进制准备好库、角色与环境变量，逐个运行，结束（含失败与中断）后停库并删除目录。它不连接任何已有集群，不用 5432/5433，也不起容器（podman 虚拟机时钟漂移会打断 ID 租约）；19886 或 19887 被占用时直接退出。只跑一部分：`python3 scripts/test-pg.py staff_mfa`。

更多说明见 [架构](docs/architecture.md)、[接口契约](docs/api-contract.md)、[登录与配置](docs/login-and-settings.md)。
