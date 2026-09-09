# 小舟管理后台模板

独立的 Rust + Vue 管理后台开发基座。由原客服项目的 IAM、权限页面和基础组件抽取，移除了客服领域、消息队列、坐席实时连接和接入密钥依赖。

## 已包含

| 模块 | 能力 |
| --- | --- |
| 身份认证 | 员工登录、租户识别、JWT + 服务端会话、提前续签、退出撤销、停用/改密撤销、登录限流 |
| 多租户 | 平台租户管理、初始管理员、租户状态、权限池、JWT 固定租户、业务数据隔离 |
| 用户与角色 | 员工资料、启停、密码重置、角色绑定、角色权限树 |
| 权限 | 菜单/按钮/API、动态路由、HTTP 策略维护、缺少策略拒绝、变更实时生效 |
| 数据字典 | 字典及字典项 CRUD、排序、启停、租户内编码唯一、按编码读取有效选项 |
| 定时任务 | UTC Cron、注册处理器、启停、手动触发、数据库租约、30 秒超时、运行记录 |
| 操作日志 | 登录及管理写操作、操作人、所属租户、HTTP 结果、耗时、请求编号；只读、不记录请求体 |
| 管理前端 | 概览、动态菜单、主题、菜单搜索、通用列表、加载/错误/空状态 |
| 工程 | Cargo workspace、增量 SQLx 迁移、环境配置、Docker Compose、CI、真实数据库冒烟测试 |

技术栈：Rust Edition 2024 / Axum 0.8 / SQLx 0.8 / PostgreSQL；Vue 3 / TypeScript / Vite / Pinia / Naive UI。
默认只需要 PostgreSQL。IAM 使用无缓存实现，授权变更立即可见；保留 Redis 适配 crate 作为可选扩展。

## 本地启动

环境：Rust 1.94+、Node.js 22+、PostgreSQL 15+（验证使用本机 PostgreSQL 18；CI 使用 17）。

1. 创建独立数据库：

```sh
createdb xiaozhou_admin
cp .env.example .env
```

2. 修改 `.env`：
   - `DATABASE_URL`：本机 PostgreSQL 连接串。
   - `JWT_SECRET`：独立随机值，至少 32 字节，可用 `openssl rand -hex 32` 生成。
   - `BOOTSTRAP_PASSWORD`：首次初始化密码，至少 12 位。
   - `BIND_ADDRESS`：默认 `127.0.0.1:8088`。

3. 启动后端；自动执行尚未应用的迁移：

```sh
cargo run --bin admin-api
```

4. 另开终端启动前端：

```sh
cd frontend/admin
npm ci
npm run dev
```

打开 http://localhost:5188 。

首次初始化创建两个账号，密码均来自首次配置的 `BOOTSTRAP_PASSWORD`：
- `superAdmin`：平台管理员，不绑定租户；用于租户和权限管理。
- `admin`：默认租户管理员，租户编码 `default`；用于字典、任务、用户、角色、日志等。

账号存在时不会重置密码。首次登录后可分别修改密码；改密撤销全部已有会话。模板不包含可直接登录的固定密码。

## Docker

配置 `.env` 中的 `POSTGRES_PASSWORD`、`JWT_SECRET`、`BOOTSTRAP_PASSWORD` 后：

```sh
docker compose up --build -d
```

访问 http://localhost:5188 。数据库和 API 不向宿主开放端口，前端通过 Nginx 同源访问 API。Compose 内数据库 URL 使用 `POSTGRES_PASSWORD`，不是本地的 `DATABASE_URL`。密码用于 URL 时须避免未编码的 URL 特殊字符。生产入口接入 HTTPS；部署、备份与升级见 [部署指南](docs/deployment.md)。

## 验证

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --bin admin-api
python3 scripts/smoke.py
cd frontend/admin
npm run format:check
npm run build
```

冒烟脚本需要本机 PostgreSQL 客户端和创建数据库权限；通过标准 `PGHOST/PGPORT/PGUSER/PGPASSWORD` 配置。脚本创建随机测试库并在结束时清理，不使用应用数据库。

## 结构

```text
src/
  auth.rs             # 登录、续签、会话撤销、个人资料
  guard.rs            # 活跃账号验证、权限策略、请求编号、审计
  config.rs           # 配置与账号初始化
  scheduler.rs        # 数据库领取、租约与处理器执行
  modules/
    dictionary.rs
    jobs.rs
    logs.rs
crates/iam-*/          # IAM 契约、应用服务、仓储和 HTTP 适配
frontend/admin/src/
  modules/iam/         # IAM 类型、API、授权辅助
  views/              # 业务页面及 RBAC 页面
  components/ListPage/
migrations/           # 按版本执行，禁止升级时重灌授权
docs/
scripts/smoke.py
```

- [架构与边界](docs/architecture.md)
- [新增模块规范](docs/module-guide.md)
- [接口约定](docs/api-contract.md)
- [部署与运维](docs/deployment.md)
- [验证记录](docs/verification.md)

模板是可以运行和扩展的基础版本。任务处理器当前提供心跳和字典统计两个真实示例；不包含任意脚本执行、分布式工作流、SSO/MFA 或复杂行级数据权限。当前固定使用 UTC Cron，执行记录在界面按浏览器本地时区显示。
