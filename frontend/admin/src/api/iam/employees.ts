import { auditReason, http, unwrap, type ApiResponse } from '@/api/http';
import type { IamBinding, IamEmployee } from './types';

const base = '/api/v1/admin/rbac/employees';
const one = (id: string) => `${base}/${encodeURIComponent(id)}`;

/** `tenant_id` omitted: the caller's own tenant, or platform scope for platform staff. */
function scope(tenantId?: string) {
  return tenantId ? { tenant_id: tenantId } : {};
}

export async function listEmployees(
  params: { keyword?: string; limit?: number; offset?: number } = {},
  tenantId?: string,
) {
  return unwrap(
    http.get<ApiResponse<IamEmployee[]>>(base, { params: { ...params, ...scope(tenantId) } }),
  );
}

export async function getEmployee(id: string, tenantId?: string) {
  return unwrap(http.get<ApiResponse<IamEmployee>>(one(id), { params: scope(tenantId) }));
}

export type EmployeeCreate = {
  username: string;
  display_name: string;
  password: string;
  avatar?: string | null;
  phone?: string | null;
  email?: string | null;
};

export async function createEmployee(body: EmployeeCreate, tenantId?: string) {
  return unwrap(http.post<ApiResponse<IamEmployee>>(base, body, { params: scope(tenantId) }));
}

export type EmployeeUpdate = {
  display_name?: string | null;
  is_active?: boolean | null;
  avatar?: string | null;
  phone?: string | null;
  email?: string | null;
};

export async function updateEmployee(id: string, body: EmployeeUpdate, tenantId?: string) {
  return unwrap(http.put<ApiResponse<IamEmployee>>(one(id), body, { params: scope(tenantId) }));
}

export async function setEmployeePassword(id: string, password: string, tenantId?: string) {
  return unwrap(
    http.post<ApiResponse<null>>(`${one(id)}/password`, { password }, { params: scope(tenantId) }),
  );
}

export async function resetEmployeeMfa(id: string, reason: string, tenantId?: string) {
  return unwrap(
    http.post<ApiResponse<{ changed: boolean }>>(
      `${one(id)}/mfa/reset`,
      {},
      { params: scope(tenantId), headers: auditReason(reason) },
    ),
  );
}

export async function deleteEmployee(id: string, reason: string, tenantId?: string) {
  return unwrap(
    http.delete<ApiResponse<null>>(one(id), {
      params: scope(tenantId),
      headers: auditReason(reason),
    }),
  );
}

export async function assignEmployeeRole(id: string, role_id: string, tenantId?: string) {
  return unwrap(
    http.post<ApiResponse<{ changed: boolean }>>(
      `${one(id)}/roles`,
      { role_id },
      { params: scope(tenantId) },
    ),
  );
}

export async function removeEmployeeRole(id: string, role_id: string, tenantId?: string) {
  return unwrap(
    http.delete<ApiResponse<{ changed: boolean }>>(`${one(id)}/roles`, {
      data: { role_id },
      params: scope(tenantId),
    }),
  );
}

export async function listEmployeeRoles(id: string, tenantId?: string) {
  return unwrap(
    http.get<ApiResponse<IamBinding[]>>(`${one(id)}/roles`, { params: scope(tenantId) }),
  );
}

export async function getEmployeePermissions(id: string, tenantId?: string) {
  return unwrap(
    http.get<ApiResponse<string[]>>(`${one(id)}/permissions`, { params: scope(tenantId) }),
  );
}
