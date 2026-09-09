<template>
  <n-transfer
    v-model:value="model"
    :options="permissionOptions"
    :render-source-list="renderPermissionSourceList"
    :render-target-list="renderPermissionTargetList"
    source-filterable
    target-filterable
    :titles="[titles[0] || t('permission.available'), titles[1] || t('permission.selected')]"
    :disabled="disabled"
    :style="transferStyle"
  />
</template>

<script setup lang="ts">
import { t } from '@/i18n';

import { computed, h } from 'vue';
import { NTransfer, NTree, type TransferRenderSourceList, type TreeOption } from 'naive-ui';
import type { PermissionDetail } from '@/modules/iam/api';
import {
  buildAssignedPermissionSubtree,
  buildPermissionTransferTree,
  collectPermissionTreeValues,
  flattenPermissionTreeForTransfer,
} from '@/modules/iam/utils/permissionTransferTree';

const model = defineModel<string[]>({ default: () => [] });

const props = withDefaults(
  defineProps<{
    /** 参与建树的权限列表（租户用全量；角色用租户池过滤后的子集） */
    permissions: PermissionDetail[];
    /** 左右列表标题 */
    titles?: [string, string];
    /** 穿梭框高度，如 `420px` */
    height?: string;
    disabled?: boolean;
  }>(),
  {
    titles: () => ['', ''],
    height: '420px',
    disabled: false,
  },
);

const transferStyle = computed(() => ({ height: props.height }));

const permissionTreeData = computed(() => buildPermissionTransferTree(props.permissions));
const permissionOptions = computed(() =>
  flattenPermissionTreeForTransfer(permissionTreeData.value),
);

const assignedPermissionTree = computed(() =>
  buildAssignedPermissionSubtree(permissionTreeData.value, new Set(model.value)),
);

const renderPermissionSourceList: TransferRenderSourceList = ({ onCheck, pattern }) =>
  h(NTree, {
    style: 'margin: 0 4px;',
    keyField: 'value',
    labelField: 'label',
    checkable: true,
    selectable: false,
    blockLine: true,
    checkOnClick: true,
    cascade: true,
    data: permissionTreeData.value as unknown as TreeOption[],
    pattern,
    checkedKeys: model.value,
    onUpdateCheckedKeys: (keys: Array<string | number>) => {
      onCheck(keys);
    },
  });

const renderPermissionTargetList: TransferRenderSourceList = ({ onCheck, pattern }) =>
  h(NTree, {
    style: 'margin: 0 4px;',
    keyField: 'value',
    labelField: 'label',
    checkable: true,
    selectable: false,
    blockLine: true,
    checkOnClick: true,
    cascade: true,
    data: assignedPermissionTree.value as unknown as TreeOption[],
    pattern,
    checkedKeys: model.value,
    onUpdateCheckedKeys: (keys: Array<string | number>) => {
      const strKeys = keys.map(String);
      const assignedVisible = collectPermissionTreeValues(assignedPermissionTree.value);
      const preserved = model.value.filter((c) => !assignedVisible.has(c));
      onCheck(Array.from(new Set([...preserved, ...strKeys])));
    },
  });
</script>
