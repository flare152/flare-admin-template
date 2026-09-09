# 新增模块规范

参考 crates/flare-dictionary 作为完整 CRUD 示例，参考 flare-files 学习事务性二进制管理。不要在 src/modules 中直接写 SQL。

## 使用代码生成器

标准租户 CRUD 可先运行 `cargo run -p flare-codegen -- --spec examples/modules/asset.json` 预览，再加 `--write` 生成完整前后端。详细字段、授权、版本控制与验收见 [代码生成](code-generation.md)。

## 创建后端模块

1. 在 crates/flare-<context> 创建 Cargo crate，加入 workspace。目录固定为 domain.rs、application/{mod,commands,queries}.rs、infrastructure.rs。
2. domain 定义聚合与值对象，构造时验证规则。禁止引用 HTTP、数据库、其他模块基础设施。
3. application/mod 定义写仓储与读取端口。CommandHandler 先构造/修改聚合，再调用仓储；QueryHandler 泛型只能依赖 ReadModel。
4. infrastructure 实现端口。所有租户业务查询包含 tenant_id；多表写操作在单个事务内提交。唯一约束同时覆盖租户键。
5. src/modules 仅提取请求、调用处理器、映射响应；模块装配使用 AppState 的依赖。不要将 PgPool/HTTP 响应传入 application/domain。
6. 新增不可变 SQLx 迁移，使用 flare_<context>_<entity> 表名、字符串 ID、UTC 毫秒时间、租户索引。
7. 同一迁移登记菜单、按钮及精确 HTTP 策略。新项目初始 admin 授权可以在种子中明确配置；升级不要重灌已有角色授权。
8. 增加领域规则单测及隔离/事务集成测试。运行 make check 与 make test。

## 新建业务项目

```sh
python3 scripts/create-project.py ../my-admin --title 我的管理后台
cd ../my-admin
make setup
make dev
# 另一个终端
make web
```

脚本创建新的本地 Git 仓库，拒绝覆盖目录；排除 .git、.env、构建产物和依赖目录。应用包名、存储命名空间、Compose 名称和默认开发库随项目名变化；可复用 flare-* crate 与数据表保留 Flare 命名。登录页视觉品牌可在 LoginView.vue 进一步定制。

## 前端

- 使用 Vue + TypeScript + Naive UI，以及现有列表/抽屉结构。
- 页面包含加载、错误重试、空态、分页和提交反馈。保存失败保留输入。
- 所有操作按钮使用 auth.hasButton / v-perm-btn；后端权限仍必须校验。
- 菜单 component_path 对应 views/ExampleView.vue，组件必须在前端构建产物内。
- IDs 始终用 string；UTC 毫秒按本地时区展示。
- 新增文件相关请求沿用 api/http，multipart 不手动设置 boundary。

业务表单需要枚举选项时，使用 [DictionarySelect 与 useDictionary](dictionaries.md)，无需重复请求或硬编码选项。

## 注册任务处理器

实现 flare_scheduler::application::TaskHandler，提供 code、label 和 execute(&Claim)。在 src/scheduler.rs 的 registry 注册；任务下拉列表与校验共用注册表，无需维护第二份硬编码列表。

Claim 包含可信 TenantId、run_id、params。处理器调用其他模块的应用接口，不越界查询表、不执行用户提交的 shell/SQL。自定义参数解析为有类型 DTO 并验证。副作用以 run_id 或业务唯一键去重，最长执行 30 秒。

## 文件存储扩展

默认 PostgreSQL 元数据/内容两表保存，限 10 MB，下载固定 attachment + application/octet-stream + nosniff。文件名不能含路径/控制字符；租户无法读取他人文件。新的对象存储实现应保持 FileRepository/FileReadModel 应用契约，并设计暂存、提交失败清理、删除补偿，不能假定 SQL 与远程存储能够同事务提交。

## 最低验收

未登录 401、无权限 403、跨租户记录不可访问、非法输入 400、唯一冲突 409；写入失败无半成品；撤权即时生效；新库和既有数据库升级通过；领域/应用依赖检查、Rust 测试、前端构建通过。
