# 字典分类与业务选择器

字典、分类和字典项属于 `flare-admin-dictionary` 上下文，命令与读取端口独立。分类编码在租户内唯一；字典可保持未分类。分类仍有字典时删除返回 409，需先移动字典。数据库复合外键保证分类与字典属于同一租户。

系统管理收纳数据字典、定时任务、文件管理、操作日志和系统配置。升级保留原有授权，IAM 自动补齐导航祖先，平台账号只显示其可用功能。

## 表单使用

```vue
<script setup lang="ts">
import { ref } from 'vue';
import { t } from '@/i18n';
import DictionarySelect from '@/components/DictionarySelect.vue';
const status = ref<string | string[] | null>(null);
</script>
<template>
  <DictionarySelect v-model:value="status" dictionary-code="common_status" :placeholder="t('请选择状态')" />
</template>
```

增加 `multiple` 启用多选。支持 `disabled`、`clearable`、搜索和 Naive UI Select 透传属性。组件暴露 `reload()`，修改字典后可主动刷新。选中值始终为字符串，清空返回 null，多选返回字符串数组。已有停用值不会自动清除，以免静默修改业务数据。

需要展示标签或自行渲染控件时，在页面的 viewmodel 里使用：

```ts
import { useDictionary } from '@/viewmodels/system/useDictionary';
const { options, loading, error, reload, labelOf } = useDictionary('common_status');
// options: { label: string; value: string }[]
// labelOf('enabled')，未找到时返回原始值。
```

响应式编码可传 ref 或 getter。状态按实例保存，编码、语言、租户或登录令牌改变即清空并重新查询；旧请求不能覆盖新请求。失败显示错误和重试，停用字典返回 404，停用项不返回，选项按 sort_order/id 排序。

## API 与授权

- `GET /api/v1/admin/system/dictionary-options/{code}`：已登录租户用户可读，返回启用选项的 label/value/label_i18n；label 按 Accept-Language 解析。它是业务公共枚举入口，不要求后台管理菜单权限；字典中不要存储敏感数据。
- `/api/v1/admin/system/dictionary-categories`：GET 查询分类及数量，POST 新建；`/{id}` PUT 修改、DELETE 删除。分别沿用字典查看、新建、编辑、删除权限。
- `/api/v1/admin/system/dictionaries`：支持 category_id 或 uncategorized=true，二者互斥，保留 keyword/page/page_size。
- 字典保存增加可选 category_id，传 null 移至未分类；旧请求未传该字段仍可使用。

租户身份只取已验证 Actor，平台账号不操作租户字典。迁移 `0008_dictionary_categories.sql` 保留旧数据与原有权限分配。


## 多语言数据

字典和分类的 `name_i18n`、字典项的 `label_i18n` 保存可选翻译对象，例如 `{"en-US":"Common status"}`。默认 name/label 始终保留。保存为完整替换语义，更新时应携带需要保留的翻译；未传对象等同空对象。后台编辑器自动读取、维护翻译。

`DictionarySelect` 和 `useDictionary` 自动响应语言变化，显示本地化标签，存储值保持不变。接口先匹配完整语言标签，再匹配基础语言，缺失时使用默认标签。参见 [国际化](internationalization.md)。


## 国际化落地规则

字典内容由租户维护，使用数据库翻译字段，不放入前端静态语言包。编码和值是业务契约，任何语言下都不变。

| 内容 | 默认字段 | 翻译字段 |
| --- | --- | --- |
| 分类名称 | name | name_i18n |
| 字典名称 | name | name_i18n |
| 字典说明 | description | description_i18n |
| 选项标签 | label | label_i18n |
| 编码、选项存储值 | code、value | 不翻译 |

后台进入“系统管理 → 数据字典”，编辑字典后展开“字典名称翻译”“字典说明翻译”“选项标签翻译”。分类编辑中展开“分类名称翻译”。默认文字必填（说明可空），目标语言可留空；空白输入删除该翻译，显示时回退默认值。

示例保存内容：

~~~json
{
  "code": "order_status",
  "name": "订单状态",
  "name_i18n": {"en-US": "Order status"},
  "description": "订单处理流程",
  "description_i18n": {"en-US": "Order processing workflow"},
  "is_active": true,
  "items": [
    {"label": "待处理", "label_i18n": {"en-US": "Pending"}, "value": "pending", "sort_order": 0, "is_active": true}
  ]
}
~~~

中文选择器显示“待处理”，英文显示“Pending”，提交内容始终为 pending。列表通过 useDictionary().labelOf(value) 展示，表单使用 DictionarySelect，页面不自行翻译值。管理列表支持搜索默认名称、编码和各语言名称，并保持分类过滤、分页总数一致；详情返回完整原始字段和翻译，避免切换语言后把翻译覆盖回默认文字。

后端仅返回启用选项。完整语言标签优先，其次基础语言，再回退默认文字。en-US/en-us 这样的大小写重复键会被拒绝，避免前后端选择不同译文。每个翻译对象最多 20 种语言；名称和选项最多 128 字符，说明最多 1000 字符。

迁移 0012 只新增说明翻译字段，不改写已有数据。所有翻译与字典本体一起按 tenant_id 保存，查询和公共选项接口仍使用当前 Actor；同编码可在不同租户拥有不同译文。前端按组件实例保存结果，语言、账号、租户或编码变化后重新读取，并丢弃旧请求结果。

后续增加语言：分别在前端和服务端 config.json 注册语言并补齐各自语言文件，然后为字典填写对应语言字段。已保存但尚未注册为界面语言的翻译仍保留在编辑器中，不会静默丢失。完整步骤见 [国际化](internationalization.md)。
