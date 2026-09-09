# 配置驱动的国际化

admin 与 API 共用一套语言配置和译文，不再维护两份错误语言包。增加语言不需要修改 Rust 的语言分支或 TypeScript 的注册代码。

## 唯一来源

- `resources/i18n/config.json`：默认语言、启用语言、显示名称、组件库及日期适配器。
- `resources/i18n/locales/zh-CN.json`、`en-US.json`：每种语言一个平铺 JSON，只有 `key: 译文`。
- `resources/i18n/legacy-aliases.json`：旧错误源文本到稳定错误键的兼容映射，不保存译文。新业务直接返回 `Fault`，无需添加旧文本映射。

例如在两个语言文件分别添加：

```json
{ "error.order.unavailable": "订单当前不可操作", "order.total": "共 {count} 个订单" }
```

```json
{ "error.order.unavailable": "This order cannot be changed right now.", "order.total": "Total: {count} orders" }
```

前端使用 `t('order.total', { count: 3 })`；领域返回 `Fault::validation("error.order.unavailable")`，HTTP 层负责翻译。领域与应用层不依赖语言或 HTTP。错误仍保留稳定的 message_key、params、状态码和 request_id，前端可随当前语言重新显示错误。

## 新增语言

1. 复制完整的现有语言文件为 `locales/fr-FR.json`，保留所有键，翻译值。
2. 在 config.json 的 languages 中增加 `"fr-FR": { "label": "Français", "ui": "frFR", "date": "dateFrFR" }`。fallbackLocale 必须指向已注册语言。
3. 执行 `make check-i18n`、前端 `npm run test:i18n` 和构建检查。
4. 重新构建并部署 API 和 admin。

ui/date 对应 Naive UI 已提供的 locale 导出名；没有对应适配器时组件库回退英语，自定义页面仍使用配置的译文。新增组件库未支持的语言，需要另行提供组件库适配器。

API 在编译时嵌入已配置语言包，独立二进制部署无需携带 JSON；修改配置后必须重新构建并重启 API。admin 由 Vite 直接读取同一目录。这里不承诺生产热更新，也不依赖进程工作目录。

## 协商、回退与参数

admin 优先使用已保存语言，再匹配浏览器语言，最后使用 fallbackLocale；每次请求发送 Accept-Language。API 按 q 权重选择已注册语言，优先完整标签，再匹配相同主语言；未匹配时使用 fallbackLocale，并返回 Content-Language。大小写不敏感。相同主语言有多个地区时按语言标签排序选取，建议客户端发送完整标签。

缺失译文运行时回退默认语言；交付校验要求已启用语言键完整，避免发布不完整语言包。参数采用 `{name}`，各语言参数集合必须一致，参数值只插入一次，不能作为新的模板执行。未知错误键或缺少必要参数返回按 HTTP 状态确定的安全通用错误，不暴露原始异常。

历史页面保留中文字符串键以兼容，新功能使用 `模块.用途` 语义键，错误使用 `error.模块.原因`。不要将用户输入当作翻译键。

## 数据字典与租户边界

系统按钮、页面标题、标准错误属于共享配置；租户自行维护的字典名称、分类、选项、描述、品牌文案属于业务数据，继续使用数据库中的 name_i18n、label_i18n、description_i18n 等显式语言映射，不混入公共语言包。

字典业务值保持稳定，选择器随语言显示 label；保存的仍是 value。动态数据按完整语言、主语言、原始文本回退。新增系统语言后，字典翻译编辑器自动显示该语言，也保留已保存的其他语言。详见 dictionaries.md。

## 校验

`make check-i18n` 检查重复 JSON 键、语言标签、注册配置、空译文、缺失键、参数一致性及旧错误映射。`npm run test:i18n` 另外检查模板静态文案、Fault 键注册、每条译文编译、错误重译与业务数据边界。`make check` 执行上述检查；项目生成验收另行验证复制后的 Rust 和前端构建以及 HTTP 行为。
