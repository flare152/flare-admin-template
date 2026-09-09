import { http, unwrap, type ApiResponse } from '@/api/http';
import type { IamRole } from './types';

function tenantHeader(tenantId?: string) {
  const id = tenantId?.trim();
  return id ? { params: { tenant_id: id } } : undefined;
}

/** 普通账号租户上下文来自 JWT；全局超级管理通过 `tenant_id` 查询参数选择管理对象。 */
export async function listRoles(tenantId?: string) {
  return unwrap(
    http.get<ApiResponse<IamRole[]>>('/api/v1/admin/rbac/roles', tenantHeader(tenantId)),
  );
}

export async function createRole(
  body: { code: string; name: string; description?: string },
  tenantId?: string,
) {
  return unwrap(
    http.post<ApiResponse<IamRole>>('/api/v1/admin/rbac/roles', body, tenantHeader(tenantId)),
  );
}

export async function getRole(roleId: string, tenantId?: string) {
  return unwrap(
    http.get<ApiResponse<IamRole>>(`/api/v1/admin/rbac/roles/${roleId}`, tenantHeader(tenantId)),
  );
}

export async function updateRole(
  roleId: string,
  body: { code: string; name: string; description?: string },
  tenantId?: string,
) {
  return unwrap(
    http.put<ApiResponse<IamRole>>(
      `/api/v1/admin/rbac/roles/${roleId}`,
      body,
      tenantHeader(tenantId),
    ),
  );
}

export async function deleteRole(roleId: string, tenantId?: string) {
  return unwrap(
    http.delete<ApiResponse<string>>(`/api/v1/admin/rbac/roles/${roleId}`, tenantHeader(tenantId)),
  );
}

export async function grantRolePermissions(
  roleId: string,
  permission_codes: string[],
  tenantId?: string,
) {
  return unwrap(
    http.put<ApiResponse<string[]>>(
      `/api/v1/admin/rbac/roles/${roleId}/permissions`,
      {
        permission_codes,
      },
      tenantHeader(tenantId),
    ),
  );
}

export async function getRolePermissions(roleId: string, tenantId?: string) {
  return unwrap(
    http.get<ApiResponse<string[]>>(
      `/api/v1/admin/rbac/roles/${roleId}/permissions`,
      tenantHeader(tenantId),
    ),
  );
}
