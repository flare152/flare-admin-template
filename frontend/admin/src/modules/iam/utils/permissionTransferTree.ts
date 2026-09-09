import { permissionLabel } from '@/i18n';
import type { TransferOption } from 'naive-ui';
import type { PermissionDetail } from '../api/types';

/** 与 n-transfer + NTree（keyField: value）对齐的节点 */
export interface PermissionTransferTreeNode {
  label: string;
  value: string;
  children?: PermissionTransferTreeNode[];
}

type FlatPerm = {
  code: string;
  name: string;
  parent_code: string | null;
  sort_order: number;
};

function visitPermissions(
  perms: PermissionDetail[],
  inferredParent: string | null,
  map: Map<string, FlatPerm>,
) {
  for (const p of perms) {
    if (!p.code) continue;
    const parent = p.parent_code?.trim() || inferredParent || '' || null;
    const next: FlatPerm = {
      code: p.code,
      name: permissionLabel(p.code, p.name),
      parent_code: parent,
      sort_order: p.sort_order ?? 0,
    };
    if (!map.has(p.code)) map.set(p.code, next);
    if (p.children?.length) visitPermissions(p.children, p.code, map);
  }
}

/** 将接口返回的树或扁平列表统一为 code → 节点，并补全嵌套结构下的 parent */
export function collectFlatPermissionMap(perms: PermissionDetail[]): Map<string, FlatPerm> {
  const map = new Map<string, FlatPerm>();
  visitPermissions(perms, null, map);
  return map;
}

function sortPerms(a: FlatPerm, b: FlatPerm): number {
  if (a.sort_order !== b.sort_order) return a.sort_order - b.sort_order;
  return a.code.localeCompare(b.code);
}

/** 根据 parent_code 建树，供左侧 NTree 使用 */
export function buildPermissionTransferTree(
  perms: PermissionDetail[],
): PermissionTransferTreeNode[] {
  const map = collectFlatPermissionMap(perms);
  if (map.size === 0) return [];

  const childrenByParent = new Map<string | null, FlatPerm[]>();
  for (const node of map.values()) {
    const parentKey = node.parent_code && map.has(node.parent_code) ? node.parent_code : null;
    const list = childrenByParent.get(parentKey) ?? [];
    list.push(node);
    childrenByParent.set(parentKey, list);
  }
  for (const list of childrenByParent.values()) list.sort(sortPerms);

  function toTreeNode(p: FlatPerm): PermissionTransferTreeNode {
    const rawKids = childrenByParent.get(p.code) ?? [];
    const children = rawKids.length ? rawKids.map(toTreeNode) : undefined;
    return {
      label: p.name?.trim() || p.code,
      value: p.code,
      ...(children?.length ? { children } : {}),
    };
  }

  const roots = (childrenByParent.get(null) ?? []).slice().sort(sortPerms);
  return roots.map(toTreeNode);
}

export function flattenPermissionTreeForTransfer(
  nodes: PermissionTransferTreeNode[],
): TransferOption[] {
  const out: TransferOption[] = [];
  function walk(list: PermissionTransferTreeNode[]) {
    for (const n of list) {
      out.push({ label: n.label, value: n.value });
      if (n.children?.length) walk(n.children);
    }
  }
  walk(nodes);
  return out;
}

/** 收集树中所有节点 value（用于合并 onCheck 结果，避免漏掉当前树数据外的已选编码） */
export function collectPermissionTreeValues(nodes: PermissionTransferTreeNode[]): Set<string> {
  const s = new Set<string>();
  function walk(list: PermissionTransferTreeNode[]) {
    for (const n of list) {
      s.add(n.value);
      if (n.children?.length) walk(n.children);
    }
  }
  walk(nodes);
  return s;
}

/**
 * 从完整权限树截取「已选」子树：节点自身在 selected 中，或存在已选后代时保留（父级作路径展示）。
 */
export function buildAssignedPermissionSubtree(
  nodes: PermissionTransferTreeNode[],
  selected: ReadonlySet<string>,
): PermissionTransferTreeNode[] {
  const out: PermissionTransferTreeNode[] = [];
  for (const n of nodes) {
    const childFiltered = n.children?.length
      ? buildAssignedPermissionSubtree(n.children, selected)
      : [];
    const selfIn = selected.has(n.value);
    if (selfIn || childFiltered.length > 0) {
      out.push({
        label: n.label,
        value: n.value,
        ...(childFiltered.length ? { children: childFiltered } : {}),
      });
    }
  }
  return out;
}
