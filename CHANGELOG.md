# 变更记录

## v0.5.1（2026-12-08）

- 升级时补建新增的内置平台角色。目录同步（`permission_catalog::sync` / `sync_in_transaction`）在已经建过内置平台角色的平台上，按新目录建出缺少的内置平台角色并授予它的默认权限；已有的内置平台角色只获得本次同步新增、且规则选中的权限码，管理员撤掉的旧权限不会回来。同步现在先取 RoleBundle 栅栏再锁目录；角色包由定时发布任务带到会话。没建过内置角色的平台仍由 `seed_new_defaults` 负责；租户内置角色不变。

## v0.5.0（2026-12-07）

- 员工个人偏好、多标签页与行级刷新。IAM 新增值对象 `StaffPreferences`，存于 `flare_iam_employees.preferences`（只存改过的键，未知键与非法值拒绝），`GET /api/v1/admin/me` 返回 `preferences`，`PUT /api/v1/admin/me/preferences` 整体保存、不吊销会话。前端偏好 store 先用本地副本画首屏、登录后以账号为准，覆盖主题、主色、表格密度、侧边 / 顶部 / 混合布局、面包屑、标签栏、标签页缓存、固定标签、行操作后的刷新方式与语言，默认值在 `appConfig.preferenceDefaults`，所有改变行为的项默认关闭。标签栏支持关闭其他 / 左侧 / 右侧、中键关闭、拖拽排序与固定；`useRowRefresh` 在「仅当前行」时按 id 重读一行原位替换，`flare-codegen` 生成的列表同样接入。

- MFA 绑定时选择验证器 App：`google`、`microsoft` 或 `flare`。Google Authenticator 与 Microsoft Authenticator 忽略绑定地址里的算法、只按 SHA-1 计算，所以这两种签发 SHA-1 的绑定地址；Flare 动态码保留 SHA-256。选择存于 `flare_staff_mfa_credentials.authenticator`，MFA 状态返回已绑定的 App。`POST /api/v1/admin/me/mfa/enrollment` 的请求体改为 `{current_password, authenticator}`，缺少或不认识的 App 返回 400；领域与端口的签名随之改变：`TotpSecret::generate(authenticator)`、`MfaCipher::open(…, authenticator)`、`begin_mfa_enrollment(…, authenticator)`。前端绑定卡片先选 App，手机 App 显示二维码与四位一组的密钥，Flare 显示绑定地址。

- MFA 状态、JIT 列表与 JIT 可申请角色这三个读接口不再 `SELECT … FOR UPDATE` 锁员工行，改用同样的校验但不加锁，因此可以跑在只读（SELECT-only）连接池上；此前把查询路由到只读池的宿主会得到 `permission denied`。

- 升级：初始模型新增上面两列。v0.4.0 建的库不能直接用新版本启动（启动时校验初始模型摘要）；开发环境请新建空库重新初始化。已有数据要保留时，先补列（已有 MFA 凭据都是 SHA-256 绑定的，记为 `flare`）：

  ```sql
  ALTER TABLE platform_iam.flare_iam_employees
    ADD COLUMN preferences jsonb DEFAULT '{}'::jsonb CONSTRAINT iam_employees_preferences_not_null NOT NULL;
  ALTER TABLE platform_iam.flare_staff_mfa_credentials
    ADD COLUMN authenticator text NOT NULL DEFAULT 'flare'
    CONSTRAINT flare_staff_mfa_credentials_authenticator_check
    CHECK (authenticator = ANY (ARRAY['google'::text, 'microsoft'::text, 'flare'::text]));
  ALTER TABLE platform_iam.flare_staff_mfa_credentials ALTER COLUMN authenticator DROP DEFAULT;
  ```

  再把 `platform_kernel.initial_schema` 的 `schema_sha256` 更新为新构建 `bootstrap::initial::schema::digest()` 的值，并运行一次初始化命令同步权限目录。

## v0.4.0（2026-12-06）

- Files 可选 S3 对象存储：新增 `flare-admin-storage-s3`，server 以 `files-s3` 特性启用；S3 后端有自己的元数据表与 `files.s3_cleanup` 清理任务，持久化上传预约、原子发布元数据并延迟删除对象，部署与 RustFS 验证见 [对象存储配置与验证](docs/object-storage.md)。

- HTTP 处理函数迁出 server。平台上下文（notices、settings、jobs、audit、tenancy、dictionary、files）的处理函数与路由行移入新库 crate `crates/flare-admin-web`，对宿主状态泛型，经 `PlatformHost`（继承 `AdminHost`）取任务注册表、文件存储、租户、设置与登录域名写入、任务仓储与语言包，导出 `platform_routes()` / `catalog_routes()`。业务模块增加 `interface` 层：资产的处理函数与路由行在 `modules/flare-admin-asset/src/interface.rs`，经 `api::routes()` 对外。`server/src/interface/http/routes.rs` 只拼接 IAM、平台与业务模块的路由行，已发布的路由与权限目录不变。`flare-codegen` 生成 `modules/<crate>/src/interface.rs`，并在路由表业务模块段追加一行 `api::routes()`，不再改 `server/src/interface/http/mod.rs`。`check-architecture.py` 新增：平台上下文不依赖 `flare-admin-web`，业务模块只有 `interface` 层可用 axum 与 `flare-admin-http`，`flare-admin-web` 与模块 `interface` 不执行 SQL。`management_contract.py`、路由快照与 `route_guards` 测试改为读取所有路由表，契约片段的源码路径随之更新。

- 目录按归属拆分：`crates/` 只放模板拥有的平台层（kernel、http、storage-s3 与 iam、audit、tenancy、settings、files、dictionary、notices 等平台上下文），项目业务上下文放新的顶层 `modules/`，资产示例移到 `modules/flare-admin-asset`。`flare-codegen` 改为生成到 `modules/<crate>`（workspace 成员与 server 依赖随之写 `modules/` 路径），与 `crates/` 或 `modules/` 里已有 crate 同名都会拒绝。`scripts/check-architecture.py` 把 `modules/` 当作上下文一并检查，并新增规则：`crates/` 里的 crate 不能在 Cargo.toml 或代码里依赖 `modules/`。`check-i18n.py` 扫描 `modules/`，`deploy/Dockerfile.api` 复制 `modules/`，资产契约片段与源码指纹改为新路径。

## v0.3.1（2026-12-05）

- IAM 增加库内授权快照读端口。每次快照只读平台或一个指定租户，返回有效授权、资源范围、到期时间和个人令牌摘要。权限版本和内容标识共同用于订阅确认，令牌吊销与资源范围变化可独立于权限版本被发现。部署范围的验证服务可单独读取已吊销的会话标识。

- 调度任务写入可在所有者事务内登记命令回执并记录调用方提供的审计效果。丢失响应后可按原命令键读取已提交的结果。

- 登录域名目录的写入支持所有者事务内审计和命令重放。

- 租户资料和启停更新可在租户事务内提交回执，并保留操作时的版本供命令重放。

## v0.3.0（2026-12-03）

- `flare-codegen` 改为生成现在的上下文布局，生成结果与手写模块同形状：`crates/flare-admin-<name>`（`api.rs` 唯一对外面、`resources/schema.sql` 经 `api::SCHEMA` 导出的 `platform_<name>` schema，归 `platform_<name>_owner`，api / worker 读写、reader 只读，无跨 schema 外键，表与约束按 `<resource>`、`uq_*`、`idx_*` 命名不再加 `flare_` 前缀）、`server/src/interface/http/<name>/`、路由表 `catalog()` 的五行、`contracts/management/fragments/<name>.json`，以及前端 `api/<name>.ts`、`viewmodels/<name>/use<Resources>.ts`、`views/<Name>View.vue`、语言包 key、菜单项与 `tests/viewmodels/test-<name>.mjs`。共享文件（workspace 与 server 的 Cargo.toml、http 模块与路由表、`SCHEMAS`、db-roles 与运行池的角色清单、菜单、语言包）一律在锚点处精确插入，任一锚点缺失或重复即整次拒绝、零写入。编号迁移、`src/modules`、模块独立语言文件（`src/i18n/modules`，连同前端加载它们的代码与检查）和 `--grant-admin` 删除：授权由 `make contract` 生成的目录与后台分配决定，生成器不写 SQL 授权。生成后步骤为 `cargo check --workspace`、`make contract`、`make check`、`make test`。新增 `make test-codegen`（并入 `make test`）：在临时模板副本里生成 `examples/modules/article.json` 并跑全部门禁，`--pg` 另跑初始化模型与运行池的 PostgreSQL 套件。过时的 `.flare/modules/asset.json` 删除。

- `scripts/create-project.py` 只改写宿主自有的固定位置（server `bootstrap/project.rs` 的 `SITE_NAME` / `SITE_NAME_EN`、前端 `config.ts`、`compose.yaml` 的 `name:`、`setup.py` 的 `DATABASE` 与 `.env.example`），任何一处找不到或不唯一即报错退出；此前它改写 settings crate 里已不存在的标题，新项目静默保留模板名。`--title` 改为必填，`--title-en` 不给时没有英文名。`index.html` 标题改由 `vite.config.ts` 从 `appConfig.name` 注入，`setup.py` 的四个登录名由 `DATABASE` 派生。`make test` 新增 `scripts/test_create_project.py`：实际生成项目并核对每一处与无残留模板默认值。

- 前端改为 MVVM：页面状态、请求、校验与权限判断移入 `src/viewmodels/`，只有 viewmodel 与 store 导入 `@/api`；`src/modules/iam/api` 并入 `src/api/iam`，上传下载与系统设置的请求收进 `src/api`。权限码常量由 `make contract` 生成到 `src/api/generated/permissions.ts`（`make check` 校验漂移），只经 `stores/auth` 的 `can()` 判断；`auth.hasButton` 与 `v-perm-btn` 指令删除，无权限的操作按钮不再渲染（此前以 `display:none` 隐藏）。`DictionaryView`、`LoginView` 拆为 viewmodel 与 `components/<area>/` 子组件。新增 `frontend/admin/tests/`（`node:test`）：每个 viewmodel 的单测与 `test-web-shape.mjs` 分层门禁，`npm test` 并入 `make check`。侧栏底部显示 `appConfig.name`，不再写死产品名与版本。

- 发版前评审修正：`create-project.py` 先在目标旁的临时目录里生成，全部成功才改名到位，任何失败不留半成品；`config.ts` 的位置不论 prettier 用单引号还是双引号都能再次找到，生成出的项目可以继续生成项目。登录页、登录场景与设置加载前的站点名一律取 `appConfig.name` / `appConfig.subtitle`，`app.name` 语言 key 删除，残留扫描不分大小写且只豁免终端用户看不到的位置。`flare-codegen` 预览时按当前权限目录检查新码的前端常量名（`admin:a-b` 与 `admin:a:b` 同为 `ADMIN_A_B`）冲突即拒绝；写入失败的回滚逐个恢复全部共享文件，失败项附在原错误后；生成的 delete 契约把 `revision` 查询参数标为必填（`asset.json` 同改）。生成器为新上下文生成 `#[ignore]` 的 PostgreSQL CRUD 测试 `tests/<name>_pg.rs` 并登记进 `scripts/test-pg.py`，资产模块补上同样的 `asset_pg`；`test-codegen.py --pg` 跑生成模块的这套测试。前端 W3 门禁另查以目录根开头、经模板串或 `+` 拼接的权限码。

## v0.2.6（2026-12-03）

- `tenancy::api::Postgres::provision_tenant_in(tx, actor, input, authorized_by)` 多一个参数：授权这次开通的目录权限码。宿主从自己的命令开通租户（例如 IM 控制台按 `im:applications:review` 审批入驻申请）时传自己的码，不再额外要求 `catalog:tenants:create`。执行者仍须是平台员工（租户员工 `Forbidden`），并在调用方事务里实时持有这个码；目录里没有的码以 `Validation` 拒绝。`create_tenant` 的调用方式不变，内部仍用 `catalog:tenants:create`。`tenancy_pg` 覆盖：只持有该码的平台员工能开通，不持有、租户员工与目录外的码都被拒绝。

## v0.2.5（2026-12-03）

内置角色改由宿主目录声明，IM 控制台的 11 个内置角色（多出 sre、support_operator、billing_ops、im_admin、im_operator）可以直接初始化。接入方式见 README「宿主如何接入」。

- iam 新表 `platform_iam.builtin_roles(key, scope_type)`（主键 `key`，唯一 `(key, scope_type)`，iam 所有，运行角色只读）。`flare_iam_roles` 删除写死模板六个键的 `flare_iam_roles_builtin_key_check` 与 `flare_iam_roles_builtin_scope`，改为只校验键的形状，并加外键 `flare_iam_roles_builtin_role_fkey (builtin_key, scope_type) → builtin_roles(key, scope_type)`：目录之外的键与范围不对的内置角色都被拒绝（23503），自定义角色的 `builtin_key` 为 NULL 不受约束。
- `permission_catalog::sync` / `sync_in_transaction` 按目录 `builtin_roles` 写这张表（只在不一致时写）：新增、改范围、删除不再声明的键；仍被角色引用的键删不掉、范围改不了，同步失败而不是静默删除。`permission_catalog::validate` 同时要求这张表与目录完全一致。`seed_new_defaults`（因而 `initialization::initialize`）在内置角色未同步时以 `Conflict` 拒绝；模板的初始化顺序本来就是先同步目录再建内置角色。目录里的内置角色键最长 64 字节。
- `permission_catalog_pg` 新增 CBR001–005：模板初始化后表里正好是模板六个角色且运行角色只读；未同步就播种被拒；带 `sre`（平台）与 `im_admin`（租户）的宿主目录同步、校验、播种出这两个角色而模板目录校验报漂移；目录外的键与错范围的键被外键拒绝；仍在用的键删不掉、不用后同步回模板目录。

无存量迁移：旧开发库重建。

## v0.2.4（2026-12-03）

补上 IM 控制台改用 `flare-admin-iam` 替换自有 IAM 时缺的四处。接入方式见 README「宿主如何接入」。

- `CommandAssurance` 加访问器 `credential_id()` 与 `now_ms()`，供宿主签发命令再认证声明（IM 控制台签发）；`staff_mfa_business_pg` 断言两者。
- 角色变更出口归 IAM：`ProjectionOutbox` 移到 `domain::ports`，`IamHost` 加字段 `outbox: Arc<dyn ProjectionOutbox>`，新增 `IamHost::new(catalog, resources, grants)` 装默认的 `role_change_events` 出口；`RoleChangeOutbox` 不再公开。所有写路径改经 `host.outbox`：`BoundStaffSessions::new`、`StaffManagementCommandHandler::new` 与 `tenancy::api::Postgres::new` 去掉单独的 `outbox` 参数，`StaffMail::new` 的 `outbox` 参数换成 `IamHost`；`RoleBundleTransaction::prepare(host, keys, force)`（与原先完全相同的 `prepare_persisted` 合并进它，后者删除）、`role_bundle::{compile(tx, host, keys), publish(pool, host, keys, force)}` 与 `initialization::initialize(pool, host, username, password, keys)` 收 `IamHost` 取代目录与出口参数；模板 server 的 `scheduler::registry` 与 `RoleBundlePublisher` 带上 `IamHost`。出口返回的版本成为会话的权限版本，必须严格大于已发布的版本，否则发布以 `Unavailable` 拒绝、什么都不写。`role_bundle_borrowed_pg` 证明变更路由到宿主出口且 `role_change_events` 不变，以及等于或小于当前版本的宿主版本被拒绝。
- `RoleGrants::codes(tx, tenant, roles)` 改为一次回答多个角色、按角色归属：返回 `BTreeMap<String, BTreeSet<String>>`（角色 ID → 宿主码，没有的可省略），`NoRoleGrants` 返回空表；回答未被问到的角色或任一角色的码不过 `check_extra_grants` 即整次读取拒绝。`extended_authority` 取并集；每个角色各自校验，并集不设上限（会话带角色 ID 而不是码），两个各带 600 个宿主码的角色照样能登录。
- 角色包含宿主授权：编译时按租户分组活跃的租户角色，每个租户调用一次 `IamHost.grants.codes`，把各角色的码（经 `check_extra_grants`，不合法即拒绝发布）并入该角色，计入内容哈希；每个角色的码都在 Rust 里按字节序排序（目录码在 SQL 里也按 `COLLATE "C"` 取），宿主省略某角色与返回空集得到同一个包与哈希；只改宿主授权也会发布新版本，不靠 `force`；合并后仍受每角色 1024 码上限；平台角色不带宿主授权。`role_bundle_borrowed_pg` 覆盖：租户角色带上、平台角色不带、两个租户三个角色只调两次 `codes`、宿主回答未问的角色即拒绝、只改宿主授权出新版本与新哈希而不变时不重发、非法码与合并超限时拒绝且不分配版本不写入。
- `StaffAuthority::actor(subject, catalog)` 按目录 `builtin_roles` 的声明顺序选显示角色，宿主的内置角色按名显示而非 `custom`；`BuiltinRoles` 保留声明顺序，`permissions_catalog.py` 按显示优先级声明内置角色（不再按键排序），模板目录只调了顺序。单元测试用多一个内置角色的目录。

无存量迁移。

## v0.2.3（2026-12-03）

补上 IM 控制台接入审计、设置与公告时遇到的三处缺口。接入方式见 README「宿主如何接入」。

- `InTx<'t>` 改为包住 `&'t mut PgConnection`，只能经 `InTx::of(&mut Transaction<'_, Postgres>)` 从任意层级的事务构造（含 `tx.begin()` 开出的保存点）；`InTx::new` / `transaction()` 删除，适配器用 `connection()`。审计写入 `record`、`record_current`、`record_change` 与 `jobs::effect` 改收 `&mut InTx<'_>`；`extended_authority` 及审计、IAM 内部为它加的 `'static` 要求全部去掉。`provision_tenant_in` 与 `recheck_command_assurance_in` 在调用方事务里开保存点工作；端口 trait 不再出现 sqlx `Transaction`：settings 与 iam 的 `TenantParentGuard::lock_existing_parent`、`ProjectionOutbox::{next_version, insert_role_bundle}`、`RunEvidence::{started, finished}`、`TenantParentFence::{lock_existing, lock_active_claim_candidate}` 都改收 `&mut InTx<'_>`；`tenant_parent::lock_existing_tenant` 与 `job_parent::{lock_existing, lock_active_claim_candidate}` 同样改收 `&mut InTx<'_>`，不能在自动提交连接上调用（行锁会随语句结束释放）。保存点内的数据库错误只回滚保存点：`tenancy_pg` 用重复编码、`staff_mfa_business_pg` 用审计插入故障证明调用方事务仍可继续写入并提交。新增 PostgreSQL 测试：保存点里的 `record_change` 随保存点释放提交、随保存点回滚消失。
- 定时任务处理器改为声明式登记：kernel 新表 `platform_kernel.job_handlers(handler, platform)`（运行角色只读），`flare_jobs` 加生成列 `is_platform` 与复合外键 `flare_jobs_handler_registered`，删除写死模板三个处理器的 `flare_jobs_handler_scope` 约束。各上下文在自己的 `api::SEEDS` 里登记处理器与默认任务：kernel 只留自己的 `system.heartbeat`，iam 登记 `role_bundle_publish` 与 `iam_retention`。启动时 `scheduler::infrastructure::verify_registered(conn, &registry)` 双向核对注册表与登记行（含范围），不一致即拒绝启动并列出处理器，模板 server 在 `main` 里调用。初始化与调度的 PostgreSQL 测试覆盖：未登记的处理器、租户任务用平台处理器、平台任务用租户处理器都被外键拒绝。
- 设置默认值由宿主提供：新增 `settings::api::SettingsDefaults`（应用名、登录标题与说明及各自的翻译、人机验证开关），`QueryHandler::new(reads, defaults)` 构造；删除 `Effective::default()` 里写死的「Flare 管理后台」，模板 server 在 `wire::kernel::settings_defaults()` 传原值。

无存量迁移：旧开发库重建。

## v0.2.2（2026-12-03）

通用 HTTP 层抽成库 crate `crates/flare-admin-http`，IM 控制台等宿主直接复用，不再各留一份副本。接入方式见 README「宿主如何接入」的 HTTP 层一节。

- 新 crate 收纳 guard（凭证与域名归属、CSRF 双提交、权限、强制改密、审计原因、请求审计）、幂等命令、可信代理与客户端 IP、响应本地化、员工会话与 IAM 路由处理函数、路由表类型；只经 `api` 依赖 kernel、iam 与 audit，不执行 SQL。`check-architecture.py` 把它当库检查：依赖只限这三个 crate 的 `api`、不得出现 SQL、上下文 crate 不得依赖它（带自测）。
- 公开面：`AdminHost`（宿主状态，`login_settings` 端口返回类型化的 `LoginSettings`，取代对 settings 上下文的直接依赖）、`CredentialSource<S>` 与 `Credential::Host`、`Route<S>` 与 `routes!`、`router(&routes, write, read)`、`route_catalog`、`iam_routes` / `session_routes` / `staff_routes`、`Actor`、`ApiError`、响应信封 `Envelope` / `ok`、`Localizer`、`StaffKeys`。
- 一张路由表：模板表 = IAM 行 + 模板自己的行，guard 直接挂在各自的行上；`permissions_catalog.py`、`management_contract.py` 与路由快照同时读 crate 与 server 两处表行，生成的 `contracts/admin/*` 与管理契约除源码指纹（`source_files`、`x-source-files`、`.sources.json`）外不变。
- 从 IM 控制台移植的通用能力：宿主凭证源（取代控制台写死的网关员工上下文分支，`credential_id` 为 `session:<会话族>` 时可做交互会话再认证）、宿主证明的请求关联 ID（`AdminHost::request_correlation`，与凭证携带的 ID 不一致即拒绝）、审计原因保留原始编码供转发（`AuditReason::require_encoded`）、幂等重放的宿主范围复核（`AdminHost::replay_scope`）、`guard::scope::audited` 给响应标注目标租户。
- 行为变化：本地化中间件不再按路径给 `/api/v1/admin/apps/*/service-accounts` 与 `/api/v1/admin/apps/*/api-keys` 的响应加 `Cache-Control: no-store` / `Pragma: no-cache`；宿主须给这类返回凭证或凭证元数据的行标 `Flag::NoStore`（模板没有这类行）；本地化的字段标签与插件安装冲突改写移到模板 server，经 `Localizer::with_field_labels` / `with_rewrite` 注册；`StaffKeys` 的错误文本不再提环境变量名。
- guard：写请求只要带员工 cookie，不论由宿主凭证还是 cookie 认证，都校验该 cookie 的 CSRF（cookie 验不过即拒绝）；`POST /auth/logout` 只登出认证本请求的 cookie 会话，个人令牌仍是 400，宿主凭证 403，不再重新解析请求里的 cookie。
- IAM：`issue_personal_token_for_session` 给出会话 ID 时，先核对它是本员工、本租户范围的存活会话；此前未启用 MFA 的员工只看 MFA 新鲜度，会话 ID 未与员工绑定。
- 新增 PostgreSQL HTTP 测试（`make test-pg` 的 `staff_cookie_session_http`）：经 crate 的 `router` 与模板真实路由表、状态走完登录、带 cookie 读 `/me/permissions`、无 `x-csrf-token` 的写被拒而带上通过、租户创建与 `Idempotent` 中间件的幂等重放、登出后 cookie 被拒；宿主凭证源（`Credential::Host`）走权限行与命令行：缺权限被拒、缺审计原因被拒且留下审计记录、带员工 cookie 的写缺 CSRF 被拒、借用他人会话 ID 铸令牌或读 MFA 被拒、不能登出他人 cookie 会话。
- 删除无调用方的 RBAC 调用方提取器与旧响应类型（`guard/rbac/`）以及未用到的路由查找 `find`。

## v0.2.1（2026-12-03）

宿主扩展点：模板零宿主代码可独立运行，IM 控制台等宿主通过下列端口接入，全部经各 crate 的 `api.rs` 暴露。接入方式见 README「宿主如何接入」。

- 权限目录随 `IamHost` 注入：`PermissionCatalog::parse(&'static str)` 一次校验（含每角色 1024 码上限）；iam 不再内嵌模板的目录文件，同步、校验、内置角色、租户开通与目录读模型都读注入的目录。删除全局的平台专属码登记（`register_tenant_pool_forbidden_codes`），由目录的 `platform_only_roots` 表达。
- 上下文 crate 不读环境变量：`Captcha::new(CaptchaConfig)`、`SmtpDelivery::new(SmtpConfig)`，环境变量只在 server 启动处读取。
- 去掉 search_path 桥：运行连接只设 `search_path=pg_catalog,public`；`check-architecture.py` 要求 SQL 的 FROM / JOIN / INSERT INTO / UPDATE / DELETE FROM 目标是 `schema.table`、CTE 或 `pg_*`（带自测）。
- 租户资源端口 `kernel::api::resources::{TenantResources, NoResources}`：`extended_authority` 在同一事务里填入租户资源 ID；审计 `Store::new(pool, resources)` 与带 `ResourceScope { id, owners }` 的 `record` / `jobs::effect` / `record_change` 都经端口在同一事务里取所属租户，写入方声明的租户与之不符即拒绝；资源 ID 统一由 `resources::resource_id` 校验（1–64 字节、无控制字符）。审计列 `app_id` 改名 `resource_id`（初始模型与契约）。
- 角色额外授权端口 `iam::api::{RoleGrants, NoRoleGrants}`：先经 `PermissionCatalog::check_extra_grants` 校验（不得铸造目录码或平台专属码）再并入租户范围的扩展权限，委派分配角色前可否决；`staff_authority` 与 `require_resource_permission` 只看目录码。`IamHost { catalog, resources, grants }`。
- 凭证存活读 `credential_authority(subject, tenant, credential)`：`session:` / `pat:` 存活与扩展权限在一个 REPEATABLE READ 快照里读；HTTP 认证用的 `authority` 同样是 REPEATABLE READ READ ONLY。
- 命令再认证 `BoundStaffSessions::{command_assurance, recheck_command_assurance_in}` → `CommandAssurance`，审计 `staff_command_assurance_effect`；复核在宿主的命令事务里锁住会话与 MFA 凭证行直到提交，`command_id` 由宿主去重。
- 通用变更证据 `audit::api::transaction::record_change(tx, Change { .. }, context)`，`Event::AccessChange` 的动作改为通用的 `<context>.<verb>`，`affected_apps` 改名 `affected`。
- 租户：`Postgres::provision_tenant_in(tx, actor, CreateTenant)` 在调用方事务里建租户与所有者（设本上下文的锁等待与语句上限，只取一次全局角色包锁）；`TenantHook { activity_changed }` / `NoTenantHook`。
- 初始模型按上下文拆成各 crate 的 `resources/schema.sql`（`api::SCHEMA`，kernel 与 iam 另有 `api::SEEDS`），server 按依赖顺序拼接；删除 `initial/`。
- `make test-pg`（`scripts/test-pg.py`）：在私有临时 PostgreSQL 集群上逐个运行全部依赖数据库的测试。

无存量迁移：正式发布前全部按初始模型直接修改，旧开发库重建。
