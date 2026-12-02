# 登录与配置

## 部署模式

```dotenv
APP_MODE=multi            # single：一个租户工作空间；multi：按域名区分的多租户
APP_DEFAULT_TENANT=default
APP_ENTRY_HOSTS=localhost,127.0.0.1,admin.example.com
```

- 主入口（`APP_ENTRY_HOSTS` 中的域名）同时允许平台账号与默认租户账号登录；凭据校验后确定身份与权限。
- 多租户模式下，平台管理员在“系统配置 → 租户登录域名”把域名绑定到租户；该域名只允许本租户账号登录。未知域名拒绝访问，停用租户不会回退到默认工作空间。
- 不接受 `X-Tenant-Id` 或 `X-Forwarded-Host` 切换登录范围；反向代理须保留原始 Host，客户端 IP 只从 `TRUSTED_PROXIES` 列出的代理取。

## 平台管理员

`flare-admin bootstrap` 创建 `platform_admin`（`BOOTSTRAP_USERNAME` 可改名），密码取 `BOOTSTRAP_PASSWORD`，未设置时只在首次创建时返回随机密码。首次登录必须改密。重放不会改密码或重复创建。

## 配置继承

`flare-admin-settings` 的类型化配置包括应用名称、登录标题、登录说明（含多语言）和登录人机验证开关。生效顺序为内置默认值 → 平台默认值 → 租户覆盖，`null` 表示继承。租户管理员只能改本租户，平台管理员可以选平台默认或目标租户。保存带 `revision` 乐观锁并写审计。

## 人机验证

登录人机验证使用 Cap（可自建）。配置 `CAP_INTERNAL_URL`、`CAP_PUBLIC_URL`、`CAP_SITE_KEY`、`CAP_SECRET_KEY` 后可在配置里开启；开启但未配置 Cap 时登录拒绝（失败即关闭）。`GET /api/v1/admin/auth/options` 返回当前入口的品牌、模式和人机验证参数，不返回任何秘密。

## 接口

- `GET /api/v1/admin/auth/options`：登录页配置。
- `POST /api/v1/admin/auth/session`、`/session/mfa`、`/session/refresh`、`POST /api/v1/admin/auth/logout`：会话。
- `POST /api/v1/admin/auth/password/request`、`/password/complete`：员工邮件找回密码（需配置员工邮件）。
- `GET/PUT /api/v1/admin/system/settings?tenant_id=...`：配置快照与修改。
- `GET/PUT /api/v1/admin/system/domains`：平台专用的租户域名绑定，PUT 整体替换。
