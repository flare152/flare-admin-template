# 国际化：英文语义键与独立资源

admin 与 API 分别维护语言资源，统一语言标签、英文语义 key、参数格式和回退规则。前端构建不读取后端语言包，后端二进制不嵌入 UI 译文。两端可以独立增加文案、构建和发布。

## 目录与归属

```text
frontend/admin/src/i18n/
  config.json                    # 前端默认语言、语言名称、组件库及日期适配器
  locales/zh-CN.json              # 页面、菜单、按钮、表单校验、网络错误
  locales/en-US.json
  modules/<module>.json          # 生成模块的菜单编码和标题 key
  modules/<module>/zh-CN.json    # 生成模块的页面标题、字段名
  modules/<module>/en-US.json
server/resources/i18n/
  config.json                    # 后端默认语言和支持语言
  locales/zh-CN.json              # 业务错误、接口校验、服务端字段名称
  locales/en-US.json
  legacy-aliases.json             # 旧错误文本到稳定错误 key 的兼容映射，不含译文
```

新增业务错误只写后端语言包；新增页面文案只写前端语言包。不要复制同一条服务端错误译文到前端。legacy-aliases 是旧接口的兼容设施，后续模块直接返回 Fault。

## 命名与参数

每个语言文件都是平铺的 `key: 译文` 对象。key 必须为英文语义标识，如 `common.save`、`user.create`、`dictionary.deleteConfirmation`、`error.order.unavailable`。禁止中文原文、完整英文句子、自动编号或译文哈希作为 key；修改译文不修改 key。键至少包含命名空间和用途，允许英文字母、数字、下划线、短横线和层级点号。

前端中文：
```json
{ "common.save": "保存", "user.create": "新增用户", "common.deleteNamed": "删除“{name}”？" }
```

前端英文：
```json
{ "common.save": "Save", "user.create": "Add user", "common.deleteNamed": "Delete “{name}”?" }
```

代码使用 `t('common.save')` 或 `t('common.deleteNamed', { name: row.name })`。参数采用 `{name}`，所有语言的参数集合一致。必须翻译完整句子，不拼接“前半句 + 变量 + 后半句”，以适应不同语言的语序。表头、选项和页面标题通过 computed 响应语言切换。

菜单按稳定菜单编码映射 key；任务处理器按 handler code 查找 `job.handler.<code>`，不按接口返回的中文名称查译文。权限展示使用 `permission.admin.<resource>`，原权限编码及授权规则不变。`translateKey(key, fallback)` 只处理明确的系统 key，未知 key 使用回退文案。

## 错误处理边界

1. 前端在每次请求中发送当前语言 Accept-Language。
2. API 负责语言协商、参数插值，返回已翻译 message、稳定 business_code/message_key、params、request_id 和 HTTP 状态。
3. 前端 AppError 原样保存并展示 message。业务判断使用 businessCode/status，不比较译文，不把 message 当作翻译 key。
4. 切换语言只影响后续请求和新产生的本地提示。已有服务端错误保留产生时的语言；需要新语言时由用户重新执行查询，不自动重放写操作。
5. 断网、超时、前端表单校验由前端语言包处理。取消请求不显示错误，错误仅在一个展示位置提示。

未知后端错误或缺少模板参数时，API 返回安全的状态回退；畸形响应没有 message 时，前端使用本地通用提示。错误契约与示例见 error-handling.md。

## 新增语言

前端：复制 `src/i18n/locales/en-US.json` 为目标语言文件并翻译全部值，在同目录 config.json 的 languages 增加：
```json
"fr-FR": { "label": "Français", "ui": "frFR", "date": "dateFrFR" }
```
若有生成模块，还需补齐每个 `modules/<module>/fr-FR.json`。ui/date 对应 Naive UI locale 导出名；组件库没有对应适配器时回退英语，自定义 UI 仍显示目标译文。需要完整本地化组件库时另行提供适配器。

后端：复制 `server/resources/i18n/locales/en-US.json` 并翻译，在后端 config.json 增加 `"fr-FR": { "label": "Français" }`。不需要修改 Rust 的语言判断分支。仅更新某一端时可以单独配置；正式向用户提供完整的新语言体验时，应补齐并启用两端的目标语言。

两端的 fallbackLocale 必须指向各自已注册语言。前端优先保存的语言、浏览器偏好，再回退默认语言；API 按 Accept-Language 的 q 权重选择，完整标签优先于同主语言匹配。标签大小写不敏感，同主语言多个地区按标签排序匹配；建议客户端发送完整标签。未支持的语言回退 API 自身默认语言，响应 Content-Language 说明实际语言。

前端语言资源随 Vite 构建发布；API 编译时只嵌入后端语言资源，修改后需重新构建并重启。两端都不提供生产环境语言包热更新。

## 字典与生成模块

租户自行维护的字典分类、名称、选项、说明和品牌文案属于业务数据，继续使用 name_i18n、label_i18n、description_i18n 等数据库字段。选择器展示翻译后的标签，保存稳定 value。数据回退顺序是完整标签、主语言、原始文本；不能用任意业务文本查系统语言包。详见 dictionaries.md。

生成器将 title_i18n/label_i18n 转成模块独立语言文件；Vue 仅引用 `module.<name>.title` 和 `module.<name>.field.<field>`。生成中英文及规格中声明的其他语言，缺省译文沿用规格原始 title/label；新语言需补全配置已启用的模块语言文件。公共交互复用 common/record 等 key，后端沿用 Fault，不生成重复错误译文。手工修改后的业务模块不可重新生成覆盖。

## 质量门禁

- `make check-i18n`：分别检查两端语言键完整性、英文命名、重复 JSON key、参数一致性、资源归属；检查页面、生成模板引用及 Rust Fault 注册。
- `npm run test:i18n`（frontend/admin）：独立校验前端语言包、页面静态文案、模块语言包编译、菜单/权限、参数、业务数据边界，以及服务端错误不被前端重译。
- `make check`、`make test`：规范、构建与接口回归。
- `make test-codegen`：在临时项目验证生成后的语义 key、独立语言文件、构建和真实接口行为。
