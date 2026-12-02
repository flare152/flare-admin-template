# 登录与应用配置

Flare 支持同一代码库部署为单应用或多租户应用。登录表单不再接收租户编码；租户身份由实际访问域名解析，业务数据仍由服务器校验过的 JWT 和会话确定。

## 快速选择部署模式

在 `.env` 设置并重启 API：

```dotenv
APP_MODE=single
APP_DEFAULT_TENANT=default
APP_ENTRY_HOSTS=localhost,127.0.0.1,admin.example.com
```

单应用模式使用默认工作空间的 `admin` 账号。禁止平台账号登录、其他租户会话、独立租户域名及租户管理接口。内部保留 tenant_id 作为隔离键，方便以后切换为多租户，切换模式不复制或合并任何数据。

多租户设置 `APP_MODE=multi`。主入口使用默认工作空间；平台账号 `superAdmin` 与应用账号共用 `/login` 的同一个表单，不需要切换入口或选择身份。后端校验凭据后确定身份和权限；平台账号只能在 APP_ENTRY_HOSTS 中的主入口使用。进入“系统配置 → 租户登录域名”，绑定域名和租户。不同租户可使用同名账号，凭据始终在解析出的租户中校验。

域名需在 DNS/hosts 中指向部署入口，反向代理保留原始 Host。端口不属于绑定内容。未知域名拒绝访问；停用租户不会回退到默认工作空间。应用不接受 X-Tenant-Id 或 X-Forwarded-Host 切换登录范围。受信任的主入口允许既有租户会话访问，数据仍按会话隔离；独立租户域名同时限制会话租户一致。

本地验证域名可在 hosts 配置 `127.0.0.1 team.example.test`，再在平台绑定该域名；Vite 的 allowedHosts 需显式加入开发域名，生产通过 Nginx 配置域名与 TLS。不要将 allowedHosts 设置为 true。

## 配置继承

独立 `flare-admin-settings` crate 采用 Domain / Commands / Queries / PostgreSQL 适配器，类型化配置包括：应用名称、登录标题、登录说明、图形验证码开关。

生效顺序为内置默认值 → 系统默认值 → 租户覆盖。`null` 表示继承；显式 `false` 可以覆盖系统的 `true`。租户管理员只能编辑当前租户，平台管理员可以选择系统默认或目标租户。配置保存使用 revision 乐观锁，并登记操作日志。单应用仍使用默认工作空间的设置，未来切换模式可继续复用。

系统配置中的验证码为“账号密码 + 图形验证码”，不是短信/邮箱免密码登录。默认关闭，在配置页可开启。开启后登录 POST 每次读取当前配置，即使客户端删除验证码字段也无法绕过。共用主入口同时允许平台和默认应用账号，因此只要系统默认或默认应用任一开启验证码，所有账号都必须验证，且不按输入账号暴露身份配置。独立租户域名仍按自己的最终配置处理，单应用模式只按默认应用配置处理。

## 验证码与接口

- `GET /api/v1/admin/auth/options`：当前入口公开品牌、模式与验证码开关；不返回内部配置或秘密。
- `POST /api/v1/admin/auth/captcha`，请求 `{}`：返回 id、PNG data URL、expires_in。每个入口范围和直接连接 IP 每分钟最多 30 次；反向代理下共享代理 IP，需按实际负载扩展可信代理限流适配。
- `POST /api/v1/admin/rbac/auth/login`：username、password、captcha_id、captcha_answer；不接受 platform 或 tenant_code 身份选择字段。
- `GET/PUT /api/v1/admin/system/settings?tenant_id=...`：配置快照与修改；PUT 接收 overrides、revision。租户不能指定其他 tenant_id。
- `GET/PUT /api/v1/admin/system/domains`：平台专用域名绑定列表；PUT 整体替换，失败事务回滚。

验证码为 CSPRNG 生成的 5 位数字、2 分钟有效、作用域绑定，回答以带密钥 HMAC 保存；图片不嵌入答案文本。验证操作原子消费，答错也失效。前端错误后刷新，过期要求刷新。多实例共享 PostgreSQL 和同一 JWT_SECRET 即可验证，登录账号另有限流。简单图形验证码用于基础防刷；高对抗场景可替换 CaptchaProvider 接入专业风控或无障碍验证服务。

0007 迁移仅新增配置/域名/验证码表和权限，保留既有数据及历史迁移。运行 `make check`、`make test` 验证架构和端到端行为。smoke 使用独立临时数据库注入已知验证码摘要测试成功/失败路径，生产不提供答案获取接口。
