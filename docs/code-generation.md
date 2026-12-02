# 快速生成业务模块

> 生成器仍输出旧布局（单独的 `src/modules`、编号迁移），正在更新到当前布局；在此之前请按 [新增模块规范](module-guide.md) 手写模块。

独立 `flare-codegen` crate 输出可以继续手写维护的源代码，不依赖运行时低代码引擎。后台主应用不依赖此 crate，默认只构建主应用；需要时通过 `cargo run -p flare-codegen`、`cargo install --path tools/flare-codegen` 或库 API 按需使用。代码生成本身是纯 Rust，不需要 Python。适用场景是租户内的单表 CRUD，例如资产、分类、公告基础信息。复杂聚合、审批状态机、跨模块事务和文件上传继续使用对应领域模块实现。

## 三步开始

模板已内置完整的 [资产管理示例](asset-example.md)，`asset.json` 是其生成源，不可再次覆盖生成。新增模块可复制尚未生成的 `examples/modules/article.json`，修改名称、资源与字段；示例：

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

先预览，确认文件清单后写入：

```sh
cargo run -p flare-codegen -- --spec examples/modules/article.json
cargo run -p flare-codegen -- --spec examples/modules/article.json --write
cargo check
make fmt
make check
make test
```

`cargo check` 更新新 crate 的 Cargo.lock，提交时一起提交。生成器不启动服务、不连接数据库、不安装依赖；下一次启动 API 时由已有 SQLx 迁移机制执行新增迁移。请先审查迁移文件。

也可使用 `make generate SPEC=...` 与 `make generate-write SPEC=...`。目标项目可通过 `--root /absolute/path/to/project` 指定。

## 生成内容

以下以已经落地的资产模块说明产物：

| 产物 | 约定 |
| --- | --- |
| `crates/flare-admin-asset` | domain 聚合、Input 校验、命令/查询、读写端口、PostgreSQL 适配器 |
| `src/modules/asset.rs` | 薄 HTTP 入口，从 Actor 获取 tenant_id，自动注册路由 |
| `migrations/NNNN_asset.sql` | 新表、唯一约束、租户索引、菜单、按钮、接口策略 |
| `frontend/admin/src/api/asset.ts` | 类型化输入、输出、分页和 CRUD API |
| `frontend/admin/src/views/AssetView.vue` | ListPage 列表、搜索、分页、编辑表单、删除确认、权限按钮和错误反馈 |
| `.flare/modules/asset.json` | 定义、生成器版本、文件归属和迁移路径，用于检查与回归测试 |
| Cargo.toml / modules/mod.rs | workspace、应用依赖与路由装配 |

表名 `flare_assets`，接口 `/api/v1/admin/system/assets`，菜单权限 `admin:assets`，写权限分别为 `:create`、`:update`、`:delete`。字符串 ID 与 UTC 毫秒时间保持现有契约。

## 字段规则

所有模块内置 `code`、`name`，另外维护 `id`、`tenant_id`、`revision`、`created_at`、`updated_at`。这些字段不能重定义。

- `string`：Rust String、TypeScript string、PostgreSQL VARCHAR；max_length 为 1–4000，默认 255；额外字符串允许为空但不能超长。
- `integer`：Rust i32、TypeScript number、PostgreSQL INTEGER；表单限定 32 位整数，避免大整数精度丢失。
- `boolean`：Rust bool、TypeScript boolean、PostgreSQL BOOLEAN；前端开关。
- 额外字段均为非空、请求必传，表单初始化为 `''`、`0`、`false`；最多 20 个额外字段。
- name/resource 使用 kebab-case，字段使用 snake_case；拒绝保留字、重复字段、路径字符和不支持的类型。
- code 会去除首尾空格，并按租户唯一；name 去除首尾空格后不得为空。搜索匹配编码与名称，`%`、`_` 按普通字符匹配。

当前不生成 nullable、枚举、关系表、金额、文件字段或复杂筛选。金额应使用明确的精度类型，不能简单改成前端浮点数。后续扩展字段需同时修改领域校验、读模型、数据库迁移及前端契约。

## 权限与并发

默认将模块加入租户权限池，但不授予已有普通角色；租户超级管理员沿用模板的全权限策略。平台管理员调整租户权限池，租户管理员为相应角色分配新模块菜单及按钮后即可使用。快速验证项目可显式指定 `--grant-admin`，仅追加当前模块的 admin 角色权限，不重置原有授权。

新建请求直接发送 Input；更新发送 `{ "revision": 1, "input": { ... } }`；删除使用 `?revision=1`。每次更新递增版本，旧版本写入返回 409，跨租户或已删除对象返回 404。查询始终绑定 Actor 的租户，不读取客户端租户请求头。

## 防覆盖与演进

预览模式零文件写入。写入时先在临时目录渲染并使用已安装的 rustfmt/Prettier 格式化，然后更新项目；遇到普通文件写入异常会回滚本次文件内容。无格式化工具时可先生成，安装工具后执行 `make fmt`。同一项目的写入使用本地文件锁串行处理；预览与写入之间如果相关文件或文件清单改变，旧计划会拒绝写入。

已有模块、文件、表名、权限资源、路由冲突或装配入口不符合预期时拒绝生成。禁止使用生成器覆盖已修改的模块；`.flare` 是模块元数据，不是重新覆盖用户代码的授权。已有字段变化必须添加新迁移，不能修改已经发布的 SQL。文件系统崩溃/断电不属于跨文件原子事务保证，提交前始终检查 git diff。

## 验证生成器本身

```sh
make test-codegen
```

此命令在临时项目中生成样例模块，运行架构检查、Rust 格式/Clippy/测试、前端格式/类型/构建，再在临时 PostgreSQL 数据库验证 CRUD、参数错误、唯一冲突、乐观锁、权限与跨租户访问。临时项目和数据库会清理，不会在当前模板中添加业务模块。测试复用当前 Cargo 构建缓存，结束后 make 目标重建当前应用二进制。

库 API 和独立安装方式见 [flare-codegen README](../tools/flare-codegen/README.md)。


## 多语言生成

`title_i18n` 和字段 `label_i18n` 为可选翻译对象，键为语言标签。缺省时使用原 title/label。生成器输出 `src/i18n/modules/<name>/<locale>.json` 独立语言文件，键为 `module.<name>.title`、`module.<name>.field.<field>`；Vue 和菜单描述仅引用这些键，公共交互使用英文语义 key。生成中英文及规格声明的其他语言，未提供翻译时使用原 title/label；额外启用的界面语言需补齐对应模块文件。增加语言及错误映射见 [国际化](internationalization.md)。
