import type { PermissionDetail } from './api/types';

/** 与后端 `tenant_permission_pool_forbidden_code` 对齐。 */
export function isTenantPoolForbiddenPermissionCode(code: string): boolean {
  const c = code.trim().toLowerCase();
  if (
    c === 'admin:rbac:tenants' ||
    c === 'admin:rbac:permissions' ||
    c === 'admin:rbac:assignments'
  ) {
    return true;
  }
  return (
    c.startsWith('admin:rbac:tenants:') ||
    c.startsWith('admin:rbac:permissions:') ||
    c.startsWith('admin:rbac:assignments:')
  );
}

export function stripForbiddenTenantPoolCodes(codes: string[]): string[] {
  return codes.filter((x) => !isTenantPoolForbiddenPermissionCode(x));
}

/** 租户权限分配弹窗：从整树中去掉平台级 RBAC 分支，避免误选。 */
export function filterPermissionTreeForTenantPool(nodes: PermissionDetail[]): PermissionDetail[] {
  const out: PermissionDetail[] = [];
  for (const n of nodes) {
    if (isTenantPoolForbiddenPermissionCode(n.code)) continue;
    const children = n.children?.length ? filterPermissionTreeForTenantPool(n.children) : undefined;
    out.push({ ...n, children });
  }
  return out;
}
