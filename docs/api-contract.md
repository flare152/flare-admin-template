# API 契约

管理 API 在 `/api/v1/admin`，公开接口在 `/api/v1/public`。完整契约是 `contracts/management/management-v1.openapi.json`（由 `contracts/management/fragments/*.json` 与路由表构建，`make contract` 重生成，`make check` 校验漂移）。

## 认证

- 浏览器：`POST /api/v1/admin/auth/session` 登录后，服务端设置 HttpOnly 的 `__Host-flare_staff`（访问）与 `__Host-flare_staff_refresh`（刷新）Cookie，以及可读的 `__Host-flare_staff_csrf`。所有非 GET 请求把 CSRF 值放进 `x-csrf-token` 头（双提交）。访问 Cookie 过期后调用 `POST /api/v1/admin/auth/session/refresh`；`POST /api/v1/admin/auth/logout` 注销。开启 MFA 的账号登录后走 `POST /api/v1/admin/auth/session/mfa`。
- 程序：个人访问令牌（`/api/v1/admin/me/tokens` 签发），以 `Authorization: Bearer flare_pat_...` 调用，不需要 CSRF。
- 会话里的租户由服务端确定，请求头不能切换租户。

## 信封与错误

- 成功：`{"code":200,"data":...}`。文件下载直接返回字节。
- 失败：HTTP 4xx/5xx + `{"code":状态码,"data":null,"message":"本地化说明","reason":"稳定原因码","error":{...}}`。按 `Accept-Language` 返回 zh-CN 或 en-US 文案。
- 400 参数错误，401 身份失效，403 无权限，404 不可见对象，409 冲突或修订号过期，429 限流。

## 约定

- ID 以字符串传输，不转换为 JavaScript Number；时间为 Unix 毫秒。
- 列表使用 `page` / `page_size` / `keyword`，返回 `items` / `total` / `page` / `page_size`，`page_size` 上限 100。
- 修改类接口带 `revision`，冲突返回 409。
- 契约里标了 `x-audit-reason-required` 的命令必须带 `x-audit-reason` 头（URL 编码的操作原因）；标了 `Idempotency-Key` 的命令（如创建租户）必须带 UUID 幂等键，重放返回首次结果。
- 每条路由的权限码见契约的 `x-permission` 与 `contracts/admin/permissions.catalog.json`。
