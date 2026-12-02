# 部署

## Docker Compose

1. 复制 `.env.example` 为 `.env`，替换所有密码，生成 IAM 签名密钥：
   `openssl genpkey -algorithm ed25519 -outform DER | base64`，写入 `FLARE_IAM_SIGNING_KEY`。
2. `docker compose up -d --build`。

首次启动时：

- `postgres` 在空数据卷上执行 `deploy/postgres-init.sh`：建 api / worker / reader / migrate 四个登录、`server/resources/db-roles.sql` 里的集群角色，以及归 migrate 登录所有的 `flare_admin` 库。
- `init` 用 migrate 登录执行 `flare-admin initialize`，再执行 `flare-admin bootstrap` 创建 `platform_admin`（密码为 `BOOTSTRAP_PASSWORD`）。两步都可以安全重放。
- `api` 以 `--role=all` 运行 API 与后台任务；`web` 在 `127.0.0.1:5188` 提供前端并把 `/api` 转给 `api`。

## 运行角色

- `--role=api`：只提供管理 API，需要 `DATABASE_URL` 与 `FLARE_PLATFORM_READER_DATABASE_URL`。
- `--role=worker`：只运行调度与员工邮件，需要 `FLARE_PLATFORM_WORKER_DATABASE_URL`。
- `--role=all`：两者都运行。

worker 只暴露 `/health` 与 `/ready`。`flare-admin db-roles --api <login> --worker <login> --reader <login> --migrator <login>` 打印集群角色 SQL，供数据库管理员在新集群里执行。

## 可选配置

- 员工 MFA：`FLARE_STAFF_MFA_ENCRYPTION_KEY`（独立于 IAM 签名密钥）。
- 员工邮件（邀请、找回密码）：`FLARE_STAFF_MAIL_ENCRYPTION_KEY`、`FLARE_STAFF_MAIL_ORIGINS` 与 SMTP 变量。
- 登录人机验证：`CAP_INTERNAL_URL`、`CAP_PUBLIC_URL`、`CAP_SITE_KEY`、`CAP_SECRET_KEY`。
- 反向代理：`TRUSTED_PROXIES` 列出可信代理网段，客户端 IP 只从这些代理取。
