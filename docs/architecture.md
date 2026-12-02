# Flare 架构与边界

Flare 是模块化单体，采用 DDD + CQRS。领域模块作为独立 Cargo crate 发布/复用；命令和查询分离，当前共用 PostgreSQL，不引入消息总线、事件溯源或最终一致性作为必要依赖。

## 分层与依赖

```text
HTTP / Worker 入口
    ↓
Application: CommandHandler / QueryHandler
    ↓                       ↓
Domain aggregate         ReadModel port
    ↓                       ↓
Repository port         PostgreSQL projection
    ↑
Infrastructure adapter
```

- domain：聚合、值对象与业务不变量，禁止 Axum、SQLx、基础设施引用。
- application/commands：用例编排、聚合构造、事务仓储调用；写侧可读取数据完成业务校验。
- application/queries：只依赖读取端口，返回面向界面的读模型，不持有写仓储。
- infrastructure：SQLx、加密/JWT 适配、事务、持久化，向内实现端口。
- src：装配根、HTTP 协议、授权/审计中间件、跨域概览读投影与首次启动配置。
- HTTP 成功信封、状态码映射留在传输层，领域错误不依赖 HTTP。
- 命令返回对象 ID/执行结果；需要完整页面数据时，HTTP 再调用查询处理器，不让仓储直接构造 HTTP 响应。

## Crate 边界

| Crate | 领域/职责 |
| --- | --- |
| flare-admin-kernel | 独立错误类型、TenantId、分页契约、多语言值、十进制 ID 与雪花、UTC 毫秒时间、Argon2 密码、HS256 JWT；纯部分不依赖 SQLx，`sqlx` 特性下的 `infrastructure` 模块提供 SQLx 错误映射，只允许基础设施引用 |
| flare-admin-http | HTTP 机制库（非业务上下文）：Bearer 调用者提取、路由策略匹配、响应信封、IAM 错误到状态码映射 |
| flare-admin-iam | 租户、角色、员工、权限与会话认证、登录限流、令牌轮换、验证码、个人资料；domain / application(commands,queries 各含 rbac 与 identity) / infrastructure；独立 IamReadRepository/IamWriteRepository |
| flare-admin-dictionary | Dictionary 聚合、编码/字典项规则、保存/删除命令、详情/列表/统计查询 |
| flare-admin-scheduler | Job 聚合、Cron、处理器注册端口、租约执行、任务/运行记录查询 |
| flare-admin-audit | 操作预登记、结果完成命令、只读日志查询 |
| flare-admin-settings | 类型化配置、默认值继承、租户覆盖、域名绑定与部署入口查询 |
| flare-admin-files | FileName/FileAsset、文件上传/重命名/删除命令、元数据与内容查询 |

开发工具 tools/flare-codegen（schema、只读生成计划、文件写端口、嵌入式模板）不属于后台运行时依赖。IAM 管理端 HTTP 处理器与其它模块一样位于 src/modules（src/modules/iam）。

模块不能直接查询另一个业务模块的数据库表。跨模块调用在装配根中通过对方 application API 完成。例如 dictionary.statistics 处理器调用字典 QueryHandler。概览是明确的跨域只读 SQL 投影，位于 src/infrastructure/overview.rs。

调度领取时联查租户启停属于基础设施的身份有效性约束，不将 IAM 聚合引入任务领域。认证适配器同样负责屏蔽 IAM 的内部 DTO。

## 多租户与权限

TenantId 从经服务端会话校验的 JWT Actor 构造；请求头不能切换租户。查询、更新、删除、聚合都显式约束 tenant_id。文件内容以 (tenant_id,file_id) 复合外键绑定元数据。平台管理账号使用 NULL tenant，只访问平台管理域；字典/任务/文件需要租户账号。

每个路由必须存在策略，缺失即拒绝。角色权限不超过租户权限池；前端菜单和按钮只是体验层，后端每次请求重新校验。默认不缓存权限，撤权即时生效。

## 事务与故障语义

- 字典主表和选项整体更新在同一事务，更新主记录获得行锁，唯一约束防止租户内编码冲突。
- 文件元数据和 BYTEA 内容同事务保存；删除通过外键级联原子清理内容，列表不读取二进制。单文件 10 MB，适合快速启动；大量/大体积文件应实现新的存储适配及可靠补偿流程。
- 调度使用 FOR UPDATE SKIP LOCKED，租约 90 秒、执行上限 30 秒，以 run_id 作为 fencing token；过期运行记为 timed_out，失去租约的 worker 不能覆盖结果。
- 调度不是业务副作用恰好一次保证。处理器需用 run_id 或业务唯一键实现幂等；崩溃后的外部副作用可能已发生。
- 写请求在业务执行前预登记审计。预登记失败时拒绝写操作；响应结果回填失败会留下 status=0 待核查，不静默丢失意图记录。
- 会话轮换在事务内删除旧令牌摘要、创建新摘要；密码/账号/租户变化通过校验和触发器撤销登录状态。

## 数据库命名与兼容

活动业务表统一 flare_ 前缀：flare_iam_*、flare_dictionaries、flare_dictionary_items、flare_jobs、flare_job_runs、flare_operation_logs、flare_auth_sessions、flare_login_attempts、flare_files、flare_file_contents。

0001–0004 是已提交的迁移历史，保持原校验和。0005 原地改名并修复撤销会话触发函数，不复制/清空数据；0006 增加文件领域和权限。SQL 通用时间/ID 函数保留兼容名称。运行时代码不再访问 sys_* 或无前缀 iam_* 表。

CI 运行 scripts/check-architecture.py 约束依赖方向，单元测试验证不变量，scripts/smoke.py 验证真实 PostgreSQL/HTTP 行为。

登录入口、验证码与两种部署模式详见 [登录与配置](login-and-settings.md)。

## 生成代码的边界

生成器采用普通模板输出独立业务 crate，不引入泛型 CRUD 框架替代领域建模。生成的查询使用专用读模型，命令先验证聚合，更新与删除使用 revision；HTTP、数据库、前端各自持有明确契约。架构检查自动发现新业务 crate，`.flare/modules` 保存可验证的装配清单。详见 [开发规范](coding-standard.md)。
