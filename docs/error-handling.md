# 错误处理与国际化规范

模板以稳定错误键和公开参数表达失败，HTTP 层决定状态码及语言。页面只决定提示放在哪里，不重复解析 Axios 或后端信封。资产模块和代码生成器是可直接复用的实现示例。

## 分层职责

| 位置 | 标准职责 |
| --- | --- |
| flare-admin-kernel::fault | FaultKind、稳定 message_key、公开 params；不依赖 HTTP 和数据库 |
| 领域 / 应用 | 返回 Fault，禁止拼接面向用户的译文；以业务规则决定失败类型 |
| 基础设施 | 将唯一约束、外键、服务异常转换为领域错误；内部细节仅安全记录 |
| flare-admin-http::error | 领域错误转换为 HTTP 状态；接口统一返回 ApiResult |
| flare-admin-http::guard::localization | `Localizer`：翻译、参数插值、字段标签与宿主改写规则、统一响应及 request_id |
| server/src/interface/http/localization.rs | 模板的语言包、字段标签与改写规则（经 `PlatformHost::localizer` 也供字典选项按请求语言翻译） |
| api/errors.ts | AppError、normalizeError、errorMessage、notifyError |
| api/http.ts | 认证恢复、响应解包、统一网络异常适配；不弹全局 toast |

## 后端模板

```rust
use flare_admin_kernel::{Result, fault::{Fault, FaultKind, string_length}};

fn validate(name: &str, available: bool) -> Result<()> {
    string_length(name, "name", 1, 128)?;
    if !available {
        return Err(Fault::new(FaultKind::Conflict, "error.order.unavailable").into());
    }
    Ok(())
}
```

新增错误键在后端独立语言包中分别填写译文，执行 `make check-i18n` 校验；不再复制或同步前端文件。

`server/resources/i18n/locales/zh-CN.json`：
```json
{ "error.order.unavailable": "订单当前不可操作" }
```

`server/resources/i18n/locales/en-US.json`：
```json
{ "error.order.unavailable": "This order cannot be changed right now." }
```

键使用 error.<模块>.<原因>，作为稳定的业务契约；不使用译文、错误序号或动态输入拼接键。参数通过 .param("field", "name") 传递，语言包使用 {field}。参数值不会再次作为模板解析。仅允许公开信息，禁止密码、令牌、SQL、堆栈和请求体。field 使用稳定字段标识，便于定位表单字段，不依赖当前语言。

FaultKind::Validation / Conflict / NotFound / Forbidden / Unavailable 对应 HTTP 400 / 409 / 404 / 403 / 503。Authentication 对应 401；登录失败使用 error.auth.failed，会话失效沿用 Unauthorized，限流沿用 RateLimited。旧 Error::bad 和 IAM 错误继续兼容，新模块采用 Fault。

HTTP 入口返回 ApiResult<T>，通过 ? 转换应用错误，通过 ok(result) 返回成功；不要自行构造错误 JSON。

## 响应契约

成功保留 { "code": 200, "data": ... }。错误保留真实 HTTP 状态，示例：

```json
{
  "code": 400,
  "data": null,
  "message": "name must contain between 1 and 128 characters.",
  "reason": "error.validation.length",
  "error": {
    "error_code": 400,
    "business_code": "error.validation.length",
    "message_key": "error.validation.length",
    "category": "validation",
    "params": {"field": "name", "min": "1", "max": "128"},
    "request_id": "request-identifier",
    "timestamp": 1788941690937
  }
}
```

顶层 code 和 error_code 保留兼容的 HTTP 数字；业务分支判断使用 business_code，绝不能比较 message。request_id 与 X-Request-Id 对齐。category 为 authentication、authorization、not_found、conflict、rate_limit、server 或 validation。

客户端发送 Accept-Language，响应返回 Content-Language 和 Vary。未知错误键、参数缺失、框架错误使用安全的状态回退，不将内部说明直接暴露给用户。HTTP 层兼容旧中文错误映射，迁移时不用一次性重写所有 IAM 模块。

## 前端模板

```ts
import { AppError, notifyError } from '@/api/errors';

// 请求使用统一 http + unwrap，组件内只选择一种展示位置。
try {
  await saveRecord(input);
  message.success(t('common.savedSuccess'));
} catch (error) {
  if (error instanceof AppError && error.status === 409) {
    // 保留输入，让用户刷新数据后再决定如何处理；不自动重放写请求。
  }
  notifyError(error, message.error); // 主动取消保持静默
}
```

列表读取失败放 ListPage.error 并提供重试，保存失败使用局部 toast 并保留表单。不要同时使用全局 toast 与页面 toast。AppError 保留 status、businessCode、messageKey、params、category、requestId；message 保留后端响应时的译文，前端不查找后端错误 key、不做二次翻译。语言切换后，新请求使用新语言，已有错误保持原语言。网络异常和本地校验使用前端语言包，在错误产生时翻译。

401 续签和跳转由 HTTP 层负责，页面不重复退出登录；限流仅允许现有 GET 重试；网络或业务失败不重放写操作。401 仅在续签成功后补发已被认证拒绝的请求。取消请求保持取消类型。网络错误和超时使用统一语言键。不要用 String(error)，否则会出现 Error: 前缀并丢失统一处理。

## 生成模板与质量门禁

生成器默认产出 string_length、Fault::validation 和 errorMessage 的用法；字段超过长度时返回字段标识及边界参数。复杂业务错误按上述方法追加，不重复生成覆盖已有模块。

1. 添加领域规则与稳定错误键。
2. 补齐 server/resources/i18n/locales/*.json 中所有已支持语言。
3. 运行 make check-i18n。
4. 为参数、状态、未知键回退和租户边界添加测试。
5. 运行 make check、make test；生成器变更额外运行 make test-codegen。

检查分别验证两端语言键、插值参数和资源边界；前端测试确认后端错误文案原样展示；接口回归验证业务键、参数、英文文案及 request_id。新增语言的注册步骤见 [国际化](internationalization.md)。
