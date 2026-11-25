# flare-admin-template

Rust + Vue 的通用管理后台模板。以独立领域 crate、DDD + CQRS、可信租户上下文和真实数据库测试作为开发基线。

## 快速启动

环境：Rust 1.94+、Node.js 22+、Python 3、运行中的 PostgreSQL 及 psql/createdb 客户端。

```sh
make setup     # 生成随机密钥、创建本地数据库、安装前端依赖；保留已有 .env
make dev       # 后端 127.0.0.1:8088，自动迁移
# 另开终端
make web       # 前端 127.0.0.1:5188
```

访问 http://127.0.0.1:5188 。首次账号为 superAdmin（平台管理）和 admin（default 租户）；密码读取本地 .env 的 BOOTSTRAP_PASSWORD。重复启动不会重置密码。若 PostgreSQL 使用密码或远程主机，先按 .env.example 配置 DATABASE_URL。

从模板生成独立项目：

```sh
python3 scripts/create-project.py ../my-admin --title 我的管理后台
```

排除密钥、Git 历史与构建产物，初始化独立仓库；新项目运行 make setup 即可开始。可复用模块保留 flare-* 命名。

## 已实现

| 模块 | 能力 |
| --- | --- |
| 身份与会话 | 登录、租户识别、限流、JWT 摘要会话、原子续签、退出/改密/停用撤销 |
| IAM / 多租户 | 平台租户管理、初始管理员、员工角色、租户权限池、菜单/按钮/API 策略、动态路由 |
| flare-dictionary | 字典/选项 CRUD、排序、启停、租户内编码唯一、按编码查询 |
| flare-scheduler | UTC Cron、注册处理器、手动执行、租约领取、fencing、超时与运行记录 |
| flare-audit | 写操作预登记、结果完成、操作者/租户/状态/耗时/请求编号查询 |
| flare-files | 真实上传、分页检索、下载、重命名、删除、SHA-256、10 MB 限制、租户隔离 |
| 管理前端 | Flare 折射光束登录页、响应式布局、密码显隐、动态菜单、主题、完整操作反馈 |
| 工程 | Cargo workspace、依赖方向检查、不可变迁移、项目生成器、Makefile、Docker Compose、CI |

默认只依赖 PostgreSQL；不强制 Redis/消息队列/对象存储。文件元数据与 BYTEA 内容在同一事务中保存。大量或大型文件可替换存储适配，扩展点见开发规范。

## 项目结构

```text
crates/
  flare-kernel/        # 领域错误、TenantId、分页、多语言值
  flare-persistence/   # 仅基础设施使用的 SQLx 错误映射
  flare-identity/      # 会话、登录限流、验证码与个人资料
  flare-settings/      # 类型化配置、租户覆盖、域名绑定
  flare-dictionary/    # 每个领域 crate：domain / application(commands,queries) / infrastructure
  flare-scheduler/     # Cron 任务与租约执行
  flare-audit/         # 操作日志
  flare-files/         # 文件上传、下载与内容存储
  flare-asset/         # 由 flare-codegen 生成的资产管理示例
  flare-codegen/       # 按需使用的模块生成器，不进入运行时
  iam-core/            # 不依赖 Axum 的基础值对象、错误与密码学
  iam-rbac-core/       # IAM 命令/查询处理器、独立读写仓储契约
  iam-rbac-sqlx/       # IAM PostgreSQL 仓储
  iam-rbac-axum/       # IAM HTTP 处理器、路由策略匹配、调用者提取
src/
  modules/             # 薄 HTTP 接口
  auth.rs / guard.rs   # 身份入口、权限、审计
  localization.rs      # 响应语言协商与错误文案
  scheduler.rs         # 注册跨模块任务处理器
  infrastructure/      # 初始化和概览读投影
tests/                 # 路由策略匹配测试
resources/i18n/        # 后端语言配置与文案，build.rs 编译期校验
frontend/admin/        # Vue 3 + Naive UI 管理前端
migrations/            # 不可变 SQLx 迁移，按编号追加
examples/modules/      # 代码生成定义示例
.flare/modules/        # 已生成模块的装配清单，供架构检查校验
deploy/                # API/Web Dockerfile 与 Nginx 配置
scripts/               # 初始化、项目生成、架构与 i18n 检查、真实 HTTP 测试
```

活动数据表统一 flare_ 前缀；0001–0004 作为历史迁移保留原始内容，0005 原地升级已有表及触发器，此后的功能（文件、配置与验证码、字典分类、资产示例、字典多语言）均以新增迁移交付。不会重新灌入或清空现有数据。

## 验证与部署

```sh
make check   # i18n 与架构检查、生成器测试、fmt、严格 Clippy、前端格式与构建（CI 同样执行）
make test    # Rust 测试、编译、隔离数据库 HTTP 测试
docker compose up --build -d
```

Docker 需配置 .env 中 POSTGRES_PASSWORD、JWT_SECRET、BOOTSTRAP_PASSWORD；Web 绑定本机 5188，数据库/API 不暴露宿主端口。文件上传的 Nginx 与 API 限制已对齐。

- [架构与一致性语义](docs/architecture.md)
- [新增模块与项目生成](docs/module-guide.md)
- [API 契约](docs/api-contract.md)
- [部署与运维](docs/deployment.md)

任务执行采用租约协调，业务副作用仍需处理器自行幂等。默认提供心跳和字典统计示例；SSO/MFA、自动重试、对象存储、防篡改审计与大文件分片不在当前实现范围。

### 单应用、多租户与登录验证码

设置 `APP_MODE=single` 使用单应用模式，`APP_MODE=multi` 使用域名识别租户。登录无需填写租户编码；在“系统配置”中设置品牌与图形验证码，可按租户覆盖默认配置。完整部署与接口说明见 [登录与系统配置](docs/login-and-settings.md)。

### 快速生成业务代码

从 JSON 定义生成租户 CRUD、DDD/CQRS crate、迁移、权限、类型化 API 与 Vue 页面：

```sh
cargo run -p flare-codegen -- --spec examples/modules/article.json
cargo run -p flare-codegen -- --spec examples/modules/article.json --write
cargo check
make fmt
make check
make test
```

默认预览、不覆盖文件、不修改已有角色授权。可显式添加 `--grant-admin` 用于快速开发验证。支持 string / integer / boolean 字段，内置租户隔离与 revision 乐观锁。

- [代码生成使用说明](docs/code-generation.md)
- [开发规范与质量门禁](docs/coding-standard.md)
- `make test-codegen` 验证生成后的真实项目，而不只检查模板文本。

完整示例：[资产管理](docs/asset-example.md)，包含生成源、独立业务 crate、业务校验与手动验收步骤。

中英文切换与新增语言请参阅 [国际化](docs/internationalization.md)。错误码、参数化校验和前端提示统一使用 [错误处理模板](docs/error-handling.md)，前端 `frontend/admin/src/i18n/locales/*.json` 与后端 `resources/i18n/locales/*.json` 独立维护，统一英文语义 key；通过 `make check-i18n` 校验。
