import { auditReason, http, unwrap, type ApiResponse } from '@/api/http';
import type { IamRole, PermissionCatalogEntry } from './types';

const base = '/api/v1/admin/rbac/roles';

/** `org_id` omitted: the caller's own tenant, or platform scope for platform staff. */
function scope(orgId?: string) {
  return orgId ? { org_id: orgId } : {};
}

export type RoleWrite = { code: string; name: string; description?: string | null };

export async function listRoles(orgId?: string) {
  return unwrap(http.get<ApiResponse<IamRole[]>>(base, { params: scope(orgId) }));
}

export async function createRole(body: RoleWrite, orgId?: string) {
  return unwrap(http.post<ApiResponse<IamRole>>(base, body, { params: scope(orgId) }));
}

export async function getRole(roleId: string, orgId?: string) {
  return unwrap(http.get<ApiResponse<IamRole>>(`${base}/${roleId}`, { params: scope(orgId) }));
}

export async function updateRole(roleId: string, body: RoleWrite, orgId?: string) {
  return unwrap(
    http.put<ApiResponse<IamRole>>(`${base}/${roleId}`, body, { params: scope(orgId) }),
  );
}

export async function deleteRole(roleId: string, reason: string, orgId?: string) {
  return unwrap(
    http.delete<ApiResponse<null>>(`${base}/${roleId}`, {
      params: scope(orgId),
      headers: auditReason(reason),
    }),
  );
}

export async function getRolePermissions(roleId: string, orgId?: string) {
  return unwrap(
    http.get<ApiResponse<string[]>>(`${base}/${roleId}/permissions`, { params: scope(orgId) }),
  );
}

export async function grantRolePermissions(
  roleId: string,
  permission_codes: string[],
  orgId?: string,
) {
  return unwrap(
    http.put<ApiResponse<null>>(
      `${base}/${roleId}/permissions`,
      { permission_codes },
      { params: scope(orgId) },
    ),
  );
}

/** The read-only code catalog the role editor chooses from. */
export async function listPermissionCatalog(orgId?: string) {
  return unwrap(
    http.get<ApiResponse<PermissionCatalogEntry[]>>('/api/v1/admin/permission-catalog', {
      params: scope(orgId),
    }),
  );
}
