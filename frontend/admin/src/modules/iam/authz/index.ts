export type PermissionAction = 'read' | 'write';

export const ACT_READ: PermissionAction = 'read';
export const ACT_WRITE: PermissionAction = 'write';

export const OBJ_ADMIN_ME = 'admin:me';
export const OBJ_ADMIN_AGENTS = 'admin:agents';
export const OBJ_ADMIN_SKILL_GROUPS = 'admin:skill_groups';
export const OBJ_ADMIN_SESSIONS = 'admin:sessions';
export const OBJ_ADMIN_STATS = 'admin:stats';
export const OBJ_ADMIN_TICKETS = 'admin:tickets';
export const OBJ_ADMIN_KNOWLEDGE = 'admin:knowledge';
export const OBJ_ADMIN_CUSTOMERS = 'admin:customers';
export const OBJ_ADMIN_SETTINGS = 'admin:settings';

export function canWithCodes(
  obj: string,
  act: PermissionAction,
  permissionCodes: string[] | null | undefined,
): boolean {
  const code = `${obj}:${act}`;
  return !!permissionCodes && permissionCodes.includes(code);
}

export function defaultRouteNameForPermissions(
  permissionCodes: string[],
  hasTenant: boolean,
): string {
  if (!hasTenant) return 'rbac-tenants';
  // 与 migrations 中 IAM 菜单码 admin:* 对齐（旧 Casbin 风格 admin:stats:read 仍作兼容）
  if (
    permissionCodes.includes('admin:dashboard') ||
    permissionCodes.includes(`${OBJ_ADMIN_STATS}:${ACT_READ}`)
  ) {
    return 'dashboard';
  }
  if (
    permissionCodes.includes('admin:agents') ||
    permissionCodes.includes(`${OBJ_ADMIN_AGENTS}:${ACT_READ}`)
  ) {
    return 'agents';
  }
  if (
    permissionCodes.includes('admin:sessions') ||
    permissionCodes.includes(`${OBJ_ADMIN_SESSIONS}:${ACT_READ}`)
  ) {
    return 'sessions';
  }
  if (
    permissionCodes.includes('admin:desk') ||
    permissionCodes.includes(`${OBJ_ADMIN_ME}:${ACT_READ}`)
  ) {
    return 'agent-desk';
  }
  return 'rbac-tenants';
}
