import { auditReason, http, unwrap, type ApiResponse } from '@/api/http';
import type { IamRole, PermissionCatalogEntry } from './types';

const base = '/api/v1/admin/rbac/roles';

/** `tenant_id` omitted: the caller's own tenant, or platform scope for platform staff. */
function scope(tenantId?: string) {
  return tenantId ? { tenant_id: tenantId } : {};
}

export type RoleWrite = { code: string; name: string; description?: string | null };

export async function listRoles(tenantId?: string) {
  return unwrap(http.get<ApiResponse<IamRole[]>>(base, { params: scope(tenantId) }));
}

export async function createRole(body: RoleWrite, tenantId?: string) {
  return unwrap(http.post<ApiResponse<IamRole>>(base, body, { params: scope(tenantId) }));
}

export async function getRole(roleId: string, tenantId?: string) {
  return unwrap(http.get<ApiResponse<IamRole>>(`${base}/${roleId}`, { params: scope(tenantId) }));
}

export async function updateRole(roleId: string, body: RoleWrite, tenantId?: string) {
  return unwrap(
    http.put<ApiResponse<IamRole>>(`${base}/${roleId}`, body, { params: scope(tenantId) }),
  );
}

export async function deleteRole(roleId: string, reason: string, tenantId?: string) {
  return unwrap(
    http.delete<ApiResponse<null>>(`${base}/${roleId}`, {
      params: scope(tenantId),
      headers: auditReason(reason),
    }),
  );
}

export async function getRolePermissions(roleId: string, tenantId?: string) {
  return unwrap(
    http.get<ApiResponse<string[]>>(`${base}/${roleId}/permissions`, { params: scope(tenantId) }),
  );
}

export async function grantRolePermissions(
  roleId: string,
  permission_codes: string[],
  tenantId?: string,
) {
  return unwrap(
    http.put<ApiResponse<null>>(
      `${base}/${roleId}/permissions`,
      { permission_codes },
      { params: scope(tenantId) },
    ),
  );
}

/** The read-only code catalog the role editor chooses from. */
export async function listPermissionCatalog(tenantId?: string) {
  return unwrap(
    http.get<ApiResponse<PermissionCatalogEntry[]>>('/api/v1/admin/permission-catalog', {
      params: scope(tenantId),
    }),
  );
}
