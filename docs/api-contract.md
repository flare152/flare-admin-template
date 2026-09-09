# API 契约

管理 API 前缀 /api/v1/admin。除登录、登录配置与验证码签发外使用 Authorization: Bearer <access_token>。续签本身也验证已有服务端会话，必须在 access 到期前调用；过期后重新登录。默认有效期 1 小时，前端提前 5 分钟续签。

成功：{"code":200,"data":...}。
失败：HTTP 4xx/5xx + {"code":状态码,"data":null,"message":"说明"}。
所有管理响应返回 X-Request-Id；IAM 内部错误被入口规范化为 JSON。
HTTP 400 为参数错误，401 为身份失效，403 为无权限，404 为不可见对象，409 为冲突，429 为限流。

新系统列表使用 page/page_size/keyword，返回 items/total/page/page_size；page_size 上限 100。既有 IAM 员工列表保留 limit/offset，租户/角色列表保留数组契约，前端现有页面兼容。新增模块统一使用分页契约；不要误认为所有历史 IAM 接口均已改为分页。

| 路径 | 方法 | 用途 |
| --- | --- | --- |
| /rbac/auth/login | POST | username/password/platform/captcha_id/captcha_answer（租户由域名识别） |
| /rbac/auth/refresh | POST | 轮换 access token |
| /auth/options | GET | 当前入口登录配置 |
| /auth/captcha | POST | 签发一次性图形验证码 |
| /system/settings | GET/PUT | 配置继承与覆盖，revision 乐观锁 |
| /system/domains | GET/PUT | 平台管理租户域名绑定 |
| /auth/logout | POST | 撤销当前会话 |
| /me | GET/PUT | 当前用户与资料修改 |
| /me/navigation | GET | 菜单树、权限码、首页 |
| /rbac/tenants | GET/POST | 租户列表、创建（可附初始管理员） |
| /rbac/tenants/{id} | GET/PUT/DELETE | 租户详情、编辑、删除 |
| /rbac/tenants/{id}/permissions | GET/PUT | 租户权限池 |
| /rbac/employees | GET/POST | 用户管理 |
| /rbac/employees/{id} | GET/PUT/DELETE | 用户详情和修改 |
| /rbac/employees/{id}/roles | GET/POST/DELETE | 用户角色 |
| /rbac/roles | GET/POST | 角色 |
| /rbac/roles/{id}/permissions | GET/PUT | 角色授权 |
| /rbac/permissions | GET/POST | 权限元数据 |
| /rbac/http-route-policies | GET/PUT/DELETE | HTTP 策略 |
| /system/overview | GET | 当前作用域统计 |
| /system/dictionaries | GET/POST | 字典列表、新建 |
| /system/dictionaries/{id} | GET/PUT/DELETE | 字典及其项目整体保存 |
| /system/dictionaries/by-code/{code} | GET | 按编码读取有效字典项 |
| /system/jobs | GET/POST | 任务列表、新建 |
| /system/jobs/{id} | PUT/DELETE | 任务编辑、删除 |
| /system/jobs/{id}/run | POST | 排队执行一次 |
| /system/jobs/{id}/runs | GET | 运行历史 |
| /system/job-handlers | GET | 可选处理器 |
| /system/files | GET/POST | 文件分页 / multipart 单文件上传（file 字段） |
| /system/files/{id} | PUT/DELETE | 重命名 {name} / 删除元数据及内容 |
| /system/files/{id}/download | GET | 受权限保护的二进制附件下载 |
| /system/operation-logs | GET | 操作日志 |

/health 为进程存活检查；/ready 检查数据库。

日期值为 Unix 毫秒；浏览器负责展示时区。ID 以字符串传输，禁止转换为 JavaScript Number。
字典整体编辑通过事务替换项目；任务参数必须为 8KB 以内 JSON 对象，处理器来自白名单。

文件列表返回 id/name/size_bytes/sha256/created_by/created_at/updated_at，绝不包含二进制。上传限制为 1 字节至 10 MB。下载成功返回附件字节（该接口不使用 JSON 成功信封），错误仍为 JSON。服务端统一 application/octet-stream、attachment、nosniff、private no-store，文件名通过 UTF-8 filename* 编码。
