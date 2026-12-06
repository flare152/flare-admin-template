# 新增模块规范

参考 crates/flare-admin-dictionary 与 modules/flare-admin-asset 作为完整 CRUD 示例，参考 flare-admin-files 学习事务性二进制管理。HTTP 适配器（模块的 `interface` 层）不写 SQL。

## 创建后端模块

1. 业务上下文在 `modules/<crate 名>` 创建 crate 并加入 workspace（依赖写 `path = "../../crates/flare-admin-kernel"`）；`crates/` 只放模板的平台层，不放业务，也不能依赖 `modules/`。顶层只有 lib.rs、api.rs、domain、application、infrastructure（可加 error.rs）；别的 crate 只能用它的 `api`。
2. domain 定义聚合与值对象，构造时验证规则；不引用 HTTP、数据库或其他模块。
3. application 定义写仓储与读取端口。CommandHandler 先构造/修改聚合再调用仓储；QueryHandler 只能依赖读模型。
4. infrastructure 实现端口。所有租户业务查询包含 tenant_id；多表写操作在单个事务内提交；唯一约束覆盖租户键。
5. 在本 crate 的 `resources/schema.sql`（经 `api::SCHEMA` 导出，并按依赖顺序登记进 `server/src/bootstrap/initial/schema.rs` 的 `SCHEMAS`）增加 `platform_<context>` schema、`platform_<context>_owner` 角色所有的表与授权（api / worker 读写，reader 只读），并把 owner 角色加入 `server/resources/db-roles.sql`、`server/src/bootstrap/initial/db_roles.rs` 与 `server/src/bootstrap/wire/pools.rs` 的清单。SQL 一律写 `platform_<context>.<表>`：运行连接的 search_path 只有 `pg_catalog,public`，`scripts/check-architecture.py` 检查。
6. 在本 crate 的 `src/interface.rs` 写薄处理函数（取 Actor → 调处理器 → 映射响应，对 `S: AdminHost` 泛型，用 `s.pool()` 取池），并在同一文件的 `routes<S: AdminHost>()` 里用 `routes!` 登记每条路由的方法、路径、命令或查询、权限码与标记；`api.rs` 写 `pub use crate::interface::routes;`，Cargo.toml 加 `flare-admin-http` 与 `axum`。最后在 `server/src/interface/http/routes.rs` 的业务模块段加一行 `flare_admin_<context>::api::routes(),`。
7. 在 `contracts/management/fragments/<context>.json` 写请求与响应契约，运行 `make contract`，评审路由快照、权限目录和契约的差异。
8. 增加领域规则单测与隔离/事务集成测试，运行 make check 与 make test。

## 新建业务项目

```sh
python3 scripts/create-project.py ../my-admin --title 我的管理后台 --title-en "My Admin"
cd ../my-admin
make setup
make dev
# 另一个终端
make web
```

脚本创建新的本地 Git 仓库，拒绝覆盖已有目录或模板内部的目录；排除 .git、.env*（保留 .env.example）、target、node_modules、dist 与 .local。`--title` 必填（1–64 个可见字符），`--title-en` 可选（不给则没有英文名），目录名即项目名（小写 kebab-case，3–55 字符）。

项目专属值只放在宿主自有的固定位置，脚本逐处改写，任何一处找不到或不唯一就报错退出：

| 值 | 唯一位置 | 读取方 |
| --- | --- | --- |
| 中文 / 英文应用名 | `server/src/bootstrap/project.rs` 的 `SITE_NAME` / `SITE_NAME_EN` | `wire::kernel::settings_defaults()`；库 crate 不带应用名，该文件也不是管理契约的源文件，改名后 `make check` 无需重写契约 |
| 前端名称、副标题、存储前缀 | `frontend/admin/src/config.ts` 的 `name` / `subtitle` / `storagePrefix` | 前端；`index.html` 的标题由 `vite.config.ts` 从 `appConfig.name` 注入 |
| Compose 项目名 | `compose.yaml` 的 `name:` | Compose（库与登录在 Compose 自己的 Postgres 里，不随项目改名） |
| 本地开发库名与登录前缀 | `scripts/setup.py` 的 `DATABASE` | `setup.py`（登录名为 `<DATABASE>_api` 等）；`.env.example` 的四个连接串同步改写 |

可复用 flare-* crate、二进制与数据表保留 Flare 命名。登录页视觉品牌可在 LoginView.vue 进一步定制。`make test` 里的 `scripts/test_create_project.py` 会实际生成一个项目，核对上述每一处都已改写、没有残留模板默认值。

## 前端

- 使用 Vue + TypeScript + Naive UI，以及现有列表/抽屉结构。
- 页面包含加载、错误重试、空态、分页和提交反馈。保存失败保留输入。
- MVVM：页面 `views/**/XxxView.vue` 只做展示；状态、请求、校验和权限判断放 `viewmodels/<area>/useXxx.ts`。只有 `viewmodels/` 与 `stores/` 导入 `@/api`（`import type` 除外），API 客户端只在 `src/api/`；页面子组件与样式放 `components/<area>/`。
- 权限码常量由 `make contract` 从 `contracts/admin/permissions.catalog.json` 生成到 `src/api/generated/permissions.ts`。只经 `stores/auth` 的 `can(PERMISSIONS.X)` 判断；viewmodel 暴露具名布尔值（如 `canCreate`），页面和组件不写权限码；后端权限仍必须校验。
- 前端测试在 `frontend/admin/tests/`（`node:test`）：每个 viewmodel 一份单测，`tests/contracts/test-web-shape.mjs` 守住以上分层；`npm test` 与 `make check` 都会运行。
- 菜单 component_path 对应 views/ExampleView.vue，组件必须在前端构建产物内。
- IDs 始终用 string；UTC 毫秒按本地时区展示。
- 新增文件相关请求沿用 api/http，multipart 不手动设置 boundary。

业务表单需要枚举选项时，使用 [DictionarySelect 与 useDictionary](dictionaries.md)，无需重复请求或硬编码选项。

## 标准列表四区布局

页面身份由顶部导航提供，列表正文不重复显示页名。列表页容器使用 `page table-page`（高度继承内容区），内部使用 `ListPage`。查询区和分页不参与数据滚动，表格用 `flex-height` 占满剩余空间并固定表头。

```vue
<section class="page table-page" aria-label="业务管理">
  <ListPage :loading="loading" :error="error" @search="search" @reset="reset">
    <template #search><!-- 查询字段，推荐使用 ListPageSearchField --> </template>
    <template #actions>
      <n-button v-if="canCreate" @click="create">新建</n-button>
    </template>
    <template #table>
      <n-data-table flex-height :columns="columns" :data="rows" :bordered="false" />
    </template>
    <template #pagination>
      <n-pagination v-model:page="page" :item-count="total" :page-size="20" />
    </template>
  </ListPage>
</section>
```

操作区不放页面标题或占位说明；只读页面省略 actions 插槽。按钮权限使用 `v-if`，空插槽、注释和空 Fragment 不会创建操作栏。不要使用 CSS 隐藏按钮或在插槽里包一层始终存在的空容器。`actions-extra` 用于右侧操作，同样按实际内容决定显示。不要为各页再写视口高度计算或表格最小高度；调整查询条件和窗口尺寸后，中间表格会自动伸缩。小屏幕查询表单过高时在查询区域内部滚动，底部分页保持可达。

界面文案通过 `@/i18n` 的 `t()` 获取；新增文案使用英文语义 key 并维护前端中英文语言包，表头和选项使用 `computed()`。详情见 [国际化](internationalization.md)。

## 注册任务处理器

实现 `flare_admin_kernel::api::scheduler::application::TaskHandler`，提供 code、label、scope 和 execute(&Claim)，在 `server/src/bootstrap/wire/scheduler.rs` 的 registry 注册，并在拥有它的上下文的 `resources/seeds.sql` 里登记 `platform_kernel.job_handlers(handler, platform)` 一行（平台级任务同时给出默认任务行），任务的处理器与范围由数据库外键 `flare_jobs_handler_registered` 校验。任务下拉列表与校验共用注册表。

Claim 包含可信的租户、run_id、params。处理器调用其他模块的应用接口，不越界查询表、不执行用户提交的 shell/SQL。参数解析为有类型 DTO 并验证；副作用以 run_id 或业务唯一键去重。

## 文件存储扩展

默认 PostgreSQL 元数据/内容两表保存，限 10 MB，下载固定 attachment + application/octet-stream + nosniff。文件名不能含路径/控制字符；租户无法读取他人文件。可选 S3 适配器继续使用 FileRepository/FileReadModel 应用契约。它使用持久化上传预约、原子发布元数据和后台延迟删除，详见 [对象存储配置与验证](object-storage.md)。

## 最低验收

未登录 401、无权限 403、跨租户记录不可访问、非法输入 400、唯一冲突 409；写入失败无半成品；撤权即时生效；新库初始化通过；架构检查、Rust 测试、前端构建通过。

错误契约、后端与前端模板及校验命令见 [统一错误处理](error-handling.md)。
