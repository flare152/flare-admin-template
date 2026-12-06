# 快速生成业务模块

独立 `flare-codegen` crate 生成可以继续手写维护的源代码，不依赖运行时低代码引擎。后台主应用不依赖此 crate；需要时通过 `cargo run -p flare-codegen`、`cargo install --path tools/flare-codegen` 或库 API 使用。生成本身是纯 Rust，不连接数据库、不下载依赖、不启动服务。

适用场景是租户内的单表 CRUD。生成结果与手写上下文同形状（参照 `modules/flare-admin-asset`、`crates/flare-admin-dictionary`）：一个上下文 crate、它自己的 schema、薄 HTTP 处理函数、路由表行、管理面契约片段、前端 MVVM 三件套与 viewmodel 单测。复杂聚合、审批状态机、跨上下文事务和文件上传继续手写。

## 步骤

复制尚未生成的 `examples/modules/article.json`，修改名称、资源与字段：

```json
{
  "name": "article",
  "resource": "articles",
  "title": "内容管理",
  "title_i18n": {"en-US": "Articles"},
  "fields": [
    {"name": "content", "label": "正文", "label_i18n": {"en-US": "Content"}, "type": "string", "max_length": 2000},
    {"name": "is_active", "label": "启用", "label_i18n": {"en-US": "Enabled"}, "type": "boolean"}
  ]
}
```

先预览，确认文件清单后写入，然后按顺序执行生成后的步骤：

```sh
cargo run -p flare-codegen -- --spec examples/modules/article.json           # 预览，零写入
cargo run -p flare-codegen -- --spec examples/modules/article.json --write   # 写入
cargo check --workspace   # 把新 crate 记进 Cargo.lock（之后的命令都带 --locked）
make contract             # 路由快照、权限目录、前端权限常量、管理面契约
make check
make test
make test-pg              # 可选：私有 PostgreSQL 集群上跑初始化模型、运行角色与新上下文的 CRUD
```

`make contract` 之前前端还没有新模块的 `PERMISSIONS.ADMIN_<RESOURCE>*` 常量，类型检查不会通过；这是预期顺序。提交前审查 `git diff`，`Cargo.lock` 与 `make contract` 的产物一起提交。目标项目可用 `--root /absolute/path/to/project` 指定。

初始模型的摘要随新 schema 改变，已初始化的数据库会被 `flare-admin` 拒绝（`Platform initial schema differs from this build`）。模板没有存量迁移：开发库删掉后重新 `make setup`，它会补建新的 owner 角色并初始化。

## 生成内容

以 `article.json` 为例：

| 产物 | 约定 |
| --- | --- |
| `modules/flare-admin-article/` | 上下文 crate：`api.rs`（唯一对外面，含 `api::SCHEMA`）、domain 聚合与 Input 校验（含单测）、application 的命令/查询处理器与读写端口、infrastructure 的 PostgreSQL 适配器 |
| `modules/flare-admin-article/tests/article_pg.rs` | `#[ignore]` 的 PostgreSQL CRUD 测试（`make test-pg`）：新建、按租户列表（别的租户看不到）、按 revision 更新、旧 revision 冲突、按 revision 删除 |
| `modules/flare-admin-article/resources/schema.sql` | `platform_article` schema 与 `platform_article.articles` 表，归 `platform_article_owner`；api / worker 读写、reader 只读；租户内编码唯一 `uq_articles_tenant_id_code`、列表索引 `idx_articles_tenant_id_created_at`；无跨 schema 外键 |
| `modules/flare-admin-article/src/interface.rs` | 薄处理函数（对 `S: AdminHost` 泛型）：取 Actor 的租户 → 调处理器 → 映射响应；`routes()` 里五行 `routes!`（GET/POST 列表与新建，GET/PUT/DELETE `{id}`），查询与命令分开，权限码 `admin:articles`、`:create`、`:update`、`:delete`；经 `api::routes` 对外 |
| `contracts/management/fragments/article.json` | 五个路由的请求与响应契约 |
| `frontend/admin/src/api/article.ts` | 类型化输入、输出、分页与 CRUD 请求 |
| `frontend/admin/src/viewmodels/article/useArticles.ts` | 状态、请求、校验、`canCreate` / `canUpdate` / `canDelete`（经 `stores/auth` 的 `can()` 与生成的权限常量） |
| `frontend/admin/src/views/ArticleView.vue` | ListPage 列表、搜索、分页、编辑表单、删除确认；不导入 API、不写权限码 |
| `frontend/admin/tests/viewmodels/test-article.mjs` | viewmodel 单测：权限布尔值、保存前校验、保存后重载 |
| `.flare/modules/article.json` | 定义、生成器版本、新建文件与登记过的共享文件 |

生成器在共享文件里精确插入登记（找不到或找到多处锚点就整次拒绝，不写任何文件）：

| 共享文件 | 插入内容 |
| --- | --- |
| `Cargo.toml`、`server/Cargo.toml` | workspace 成员与 server 依赖 |
| `server/src/interface/http/routes.rs` | 业务模块段末尾加 `flare_admin_article::api::routes(),` |
| `server/src/bootstrap/initial/schema.rs` | `SCHEMAS` 末尾加 `flare_admin_article::api::SCHEMA`（长度加一）；测试里的 schema 归属与初始化后的 schema 清单 |
| `server/resources/db-roles.sql`、`bootstrap/initial/db_roles.rs`、`bootstrap/wire/pools.rs` | owner 角色 `platform_article_owner` 与 schema 进入角色 SQL、`ROLES`、快照、运行池的权限检查与其测试清单 |
| `frontend/admin/src/router/menu.ts`、`i18n/index.ts` | 一级菜单项（租户内数据，`tenantOnly`）与菜单标题 key |
| `scripts/test-pg.py` | `article_pg` 套件，用独立的上下文测试库 |
| `frontend/admin/src/i18n/locales/*.json` | `config.json` 每种语言的 `article.title`、`article.field.<字段>`、`permission.admin.articles[.create/.update/.delete]` |

接口 `/api/v1/admin/system/articles`，新增模块不需要后台任务处理器，也不写种子数据。写操作的请求审计由路由表的 Command 标记统一完成。生成器不授予任何角色权限：`make contract` 把新权限码写进目录，内置 `platform_admin` 按目录规则持有 `admin` 子树；租户权限池与自定义角色在后台按需分配。

## 字段规则

所有模块内置 `code`、`name`，另外维护 `id`、`tenant_id`、`revision`、`created_at`、`updated_at`。这些字段不能重定义。

- `string`：Rust String、TypeScript string、PostgreSQL `character varying`；max_length 为 1–4000，默认 255；额外字符串允许为空但不能超长；超过 255 用多行输入。
- `integer`：Rust i32、TypeScript number、PostgreSQL integer；表单限定 32 位整数。
- `boolean`：Rust bool、TypeScript boolean、PostgreSQL boolean；前端开关。
- 额外字段均为非空、请求必传，表单初始化为 `''`、`0`、`false`；最多 20 个额外字段。
- name/resource 使用 kebab-case（name 最长 36、resource 最长 38，派生的 schema、角色与索引名都在 PostgreSQL 63 字节以内），字段使用 snake_case；拒绝保留字、重复字段、路径字符和不支持的类型。
- code 去除首尾空格后按租户唯一；name 去除首尾空格后不得为空。搜索匹配编码与名称，`%`、`_` 按普通字符匹配。

不生成 nullable、枚举、关系表、金额、文件字段或复杂筛选。之后扩展字段需同时修改领域校验、读模型、`resources/schema.sql`、契约片段及前端。

## 冲突与并发

新建请求直接发送 Input；更新发送 `{ "revision": 1, "input": { ... } }`；删除使用 `?revision=1`。每次更新递增版本，旧版本写入返回 409，跨租户或已删除对象返回 404。查询始终绑定 Actor 的租户。

已有的 crate（`crates/` 或 `modules/` 里同名）、接口路径、权限码、schema 或 owner 角色、前端路由、语言 key 命名空间，以及与权限目录里已有码同名的前端常量（`admin:jobs-run` 与 `admin:jobs:run` 都是 `ADMIN_JOBS_RUN`）都会让生成拒绝。预览零写入；写入先在临时目录渲染，用项目里已安装的 rustfmt / Prettier 格式化，再在文件锁下核对预览快照未变、拒绝符号链接与覆盖已有文件，普通写入错误会回滚本次改动：逐个恢复每个文件，某一步恢复失败也继续，失败项附在原错误后报告。`.flare` 是模块元数据，不是重新覆盖用户代码的授权；文件系统崩溃或断电不在跨文件原子保证之内，提交前始终检查 `git diff`。

## 验证生成器本身

```sh
cargo test -p flare-codegen   # 计划与锚点：直接读本模板的共享文件，锚点一变即失败
make test-codegen             # 端到端，make test 也会运行
python3 scripts/test-codegen.py --pg   # 端到端，外加初始化模型、运行池与 article_pg 的 PostgreSQL 套件
```

`make test-codegen` 把工作区（已跟踪与未忽略的文件）复制到临时目录，生成 `article.json`，执行上面的生成后步骤，再跑 `cargo check` / `clippy -D warnings` / `fmt --check`、新 crate 与 server 的测试、架构 / i18n / 权限目录 / 管理面契约检查，以及前端格式、i18n、`npm test` 与 `npm run build`。前端复用模板已安装的 `node_modules`（符号链接），Cargo 用临时 `CARGO_TARGET_DIR`；结束后整个临时目录删除。`--pg` 经 `scripts/test-pg.py` 在私有集群（19886/19887）上运行，不用共享 PostgreSQL 与容器。

库 API 和独立安装方式见 [flare-codegen README](../tools/flare-codegen/README.md)。多语言与 key 归属见 [国际化](internationalization.md)。
