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

## 增加一种语言

1. 复制 `zh-CN.json` 为目标语言文件，例如 `ja-JP.json`，翻译值并保留键和参数。缺失条目运行时回退中文，发布前应补齐。
2. 在 `i18n/index.ts` 导入新语言包及 Naive UI 对应的 UI/date locale，在 `languages` 中添加一项。语言按钮和语言类型由此自动扩展，不需要修改页面。
3. 检查脚本自动发现语言文件。运行 `npm run test:i18n`、`npm run build`。

日期按所选语言格式化，始终使用浏览器本地时区；不会改变后端 UTC 毫秒契约或定时任务的 UTC 计划。语言偏好使用项目独立的 storagePrefix，不在租户间共享业务数据。

## 菜单与代码生成

内置菜单按权限码/路由名匹配，避免依赖数据库中的中文名称。新增菜单可在各语言包添加 `menu.<权限码>`，例如 `menu.admin:articles`；未知菜单保留服务端名称。页面标题也跟随切换。

生成器输出已接入公共按钮、查询、分页、确认提示及响应式表头。新业务标题和字段标签使用 `systemText()`：在语言包中补充对应键后自动翻译，尚未提供翻译时保留定义中的原文。生成后维护源文件，不重复覆盖已开发的模块。

## 界面与业务数据的边界

用户名称、资产名称、备注、租户品牌、自定义登录文案和字典标签属于业务数据，不批量改写或自动翻译。默认登录文案可翻译，管理员自定义文案保留原值。字典仍按当前租户获取；如需同一个字典项按语言显示不同标签，应另行扩展字典的多语言数据契约，不能通过全局文字替换实现。

HTTP 请求携带 `Accept-Language`。前端优先解析服务端 `error.message_key` 与 `params`，兼容映射已有的常见登录、验证码、权限、版本冲突和资产校验文案；未知服务端说明保留原文。后端 API 暂未承诺按请求语言返回本地化文案。新增错误优先使用稳定键与参数，并在各语言包添加对应消息。

参考：[Vue I18n Composition API](https://vue-i18n.intlify.dev/guide/advanced/composition.html)。
