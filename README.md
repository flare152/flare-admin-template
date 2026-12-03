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
crates/flare-admin-<ctx>/   一个上下文一个 crate：api.rs（对外面）、domain/、application/、infrastructure/
server/                     可执行 crate flare-admin：interface/http/<ctx>/（薄处理函数 + DTO）、
                            interface/http/routes.rs（唯一路由表）、guard/（会话、CSRF、权限、审计原因、幂等）、
                            bootstrap/（配置、装配、初始化、数据库角色）
initial/                    全新部署 SQL：按上下文分 schema，api / worker / reader / migrate 四种登录
contracts/admin/            由路由表导出的路由快照与权限目录
contracts/management/       管理面 OpenAPI 契约（片段 + 构建产物 + 源码指纹）
frontend/admin/             Vue 3 + Naive UI 管理前端
tools/flare-codegen/        模块生成器（随 P5 更新到新布局）
scripts/                    setup、权限目录与契约构建、架构与 i18n 检查
```

## 质量门禁

```sh
make check   # 架构与 i18n 检查、权限目录与契约漂移、fmt、clippy、前端格式与构建
make test    # Rust 单元与集成测试（依赖数据库的测试默认忽略）
make contract  # 路由变更后重生成路由快照、权限目录与契约
make test-pg   # 依赖数据库的测试（--ignored），在私有临时集群上逐个运行
```

`make test-pg`（`scripts/test-pg.py`）用本机 PostgreSQL 16+（默认 Homebrew `postgresql@18`，可用 `PG_BIN` 指定 bin 目录）的 `initdb` 在 `/private/tmp/flare-id-lease.*` 建两个只监听 127.0.0.1、trust 认证的临时集群：19886 装平台角色，供各测试建自己的库；19887 不带平台角色，供连接池测试自己建角色。脚本为每个测试二进制准备好库、角色与环境变量，逐个运行，结束（含失败与中断）后停库并删除目录。它不连接任何已有集群，不用 5432/5433，也不起容器（podman 虚拟机时钟漂移会打断 ID 租约）；19886 或 19887 被占用时直接退出。只跑一部分：`python3 scripts/test-pg.py staff_mfa`。

更多说明见 [架构](docs/architecture.md)、[接口契约](docs/api-contract.md)、[登录与配置](docs/login-and-settings.md)。
