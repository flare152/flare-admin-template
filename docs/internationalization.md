# 国际化

前端使用 Vue I18n Composition API，内置简体中文（`zh-CN`）和英文（`en-US`）。登录页及后台顶栏提供语言按钮；优先读取当前项目保存的语言，其次匹配浏览器语言，最后回退简体中文。切换同步更新 `html.lang`、Naive UI、日期格式、导航和表格文案，不重新挂载页面，不清空表单和查询条件。

## 文件与约定

- `frontend/admin/src/i18n/index.ts`：语言注册、切换、回退、日期格式、系统菜单名称。
- `frontend/admin/src/i18n/locales/*.json`：平铺语言包。已有页面沿用中文源文案作为键，新业务推荐语义键，例如 `asset.status`。
- `frontend/admin/src/components/LanguageSelect.vue`：统一语言入口。
- `frontend/admin/scripts/test-i18n.mjs`：检查双语键集合、参数、特殊字符、切换、日期和业务数据边界；`make check` 自动执行。

```ts
import { computed } from 'vue';
import { t } from '@/i18n';

const columns = computed(() => [
  { title: t('asset.status'), key: 'status' },
]);
// 两份语言包分别添加："asset.status": "状态" / "Status"
// 句子使用命名参数，避免拼接后无法调整语序：
t('common.total', { count: 12 });
```

模板直接调用 `t()`。包含翻译的表头、选项数组必须放入 `computed()`，不要在组件初始化时把翻译结果永久存进普通数组。语言包保存原始文字；适配层处理 JSON 示例中的花括号及 `@`、`|` 字面量，`{name}` 形式保留为插值参数。

## 服务端错误与语言协商

HTTP 客户端发送 `Accept-Language`。服务端按语言及 q 权重匹配简体中文或英文，支持 en-GB 等区域别名，不支持的语言回退简体中文。响应包含 `Content-Language` 和 `Vary: Accept-Language`。

`resources/i18n/errors.json` 集中维护稳定错误键、中英文文案和现有领域错误的映射。HTTP 层负责翻译，领域层不依赖请求语言。错误保留原 HTTP 状态，返回 `error.message_key`、`error.params` 和本地化 message；未知错误按状态返回通用说明。新增领域错误应补充映射及前端同名语言键，检查脚本验证两端一致。

## 增加一种语言

1. 复制 `zh-CN.json` 为目标语言文件，例如 `ja-JP.json`，翻译值并保留键和参数。缺失条目运行时回退中文，发布前应补齐。
2. 在 `i18n/index.ts` 导入新语言包及 Naive UI 对应的 UI/date locale，在 `languages` 中添加一项。语言按钮和语言类型由此自动扩展，不需要修改页面。
3. 在后端 `src/localization.rs` 增加目标语言协商及通用错误回退，在 `resources/i18n/errors.json` 补齐目标语言文案。补充语言协商测试。
4. 检查脚本自动发现前端语言文件。运行 `make check`、`make test` 和 `make test-codegen`。

日期按所选语言格式化，始终使用浏览器本地时区；不会改变后端 UTC 毫秒契约或定时任务的 UTC 计划。语言偏好使用项目独立的 storagePrefix，不在租户间共享业务数据。

## 新项目品牌

创建项目时可同时设置中英文品牌：

```sh
python3 scripts/create-project.py /path/to/new-admin --title "管理工作台" --title-en "Admin Workspace"
```

只指定自定义 title 时，各语言回退该标题，避免新项目英文界面仍显示模板品牌。后续可通过系统配置维护其他翻译。

## 菜单与代码生成

内置菜单按权限码/路由名匹配，避免依赖数据库中的中文名称。新增菜单可在各语言包添加 `menu.<权限码>`，例如 `menu.admin:articles`；未知菜单保留服务端名称。页面标题也跟随切换。

生成器输出已接入公共按钮、查询、分页、确认提示及响应式表头。模块定义支持 `title_i18n`，字段支持 `label_i18n`：

```json
{
  "name": "article", "resource": "articles",
  "title": "内容管理", "title_i18n": { "en-US": "Articles" },
  "fields": [
    { "name": "content", "label": "正文", "label_i18n": { "en-US": "Content" }, "type": "string", "max_length": 2000 }
  ]
}
```

生成器同时输出 `frontend/admin/src/i18n/modules/<name>.json` 菜单翻译描述，由语言适配层自动加载。业务标题和字段使用 `localizedText(defaultText, translations)`，未提供目标语言时保留默认文字。生成后维护源文件，不重复覆盖已开发的模块。

## 字典与租户品牌

字典名称、分类名称支持 `name_i18n`，字典说明支持 `description_i18n`，字典项支持 `label_i18n`，格式都是语言代码到文字的对象，例如 `{"en-US":"Enabled"}`。编辑器的“翻译”区域可维护已注册语言，也保留已有的其他语言。缺少翻译时使用默认文字；值和编码不随语言变化。字典选择器在语言切换时重新读取当前租户选项，旧请求不会覆盖新语言结果。

迁移 `0011_dictionary_localization.sql` 添加 JSONB 字段，只为未改名的内置通用状态补充英文，不覆盖自定义内容。字典、分类及选项仍按 Actor 租户隔离。

系统配置支持 `site_name_i18n`、`login_title_i18n`、`login_description_i18n`。平台配置作为基础，租户可覆盖：
- 翻译字段为 null：继承上级翻译。
- 翻译字段为对象：使用本级完整翻译集合；空对象表示只使用默认文字。
- 修改默认文字时，不自动沿用上级对应翻译，防止租户自定义品牌被上级英文品牌遮盖；可同时填写本级翻译。

登录页、浏览器标题和后台品牌随语言即时更新。通用 `TranslationFields` 组件及 `localizedText()` 可用于后续业务的显式翻译字段。后端共享 `flare_kernel::localization` 校验语言标签、数量和文字长度。

## 业务数据边界

用户名称、资产名称、备注和任意任务输出保持原值。国际化不通过全局字符串替换篡改业务记录。需要多语言的业务字段应显式保存翻译对象；公共枚举状态优先使用数据字典。内置任务结果支持 message_key，自定义 JSON 输出保持原结构。

参考：[Vue I18n Composition API](https://vue-i18n.intlify.dev/guide/advanced/composition.html)。

错误契约、后端与前端模板及同步命令见 [统一错误处理](error-handling.md)。
