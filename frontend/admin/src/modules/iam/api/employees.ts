import { auditReason, http, unwrap, type ApiResponse } from '@/api/http';
import type { IamBinding, IamEmployee } from './types';

const base = '/api/v1/admin/rbac/employees';
const one = (id: string) => `${base}/${encodeURIComponent(id)}`;

/** `org_id` omitted: the caller's own tenant, or platform scope for platform staff. */
function scope(orgId?: string) {
  return orgId ? { org_id: orgId } : {};
}

export async function listEmployees(
  params: { keyword?: string; limit?: number; offset?: number } = {},
  orgId?: string,
) {
  return unwrap(
    http.get<ApiResponse<IamEmployee[]>>(base, { params: { ...params, ...scope(orgId) } }),
  );
}

export async function getEmployee(id: string, orgId?: string) {
  return unwrap(http.get<ApiResponse<IamEmployee>>(one(id), { params: scope(orgId) }));
}

export type EmployeeCreate = {
  username: string;
  display_name: string;
  password: string;
  avatar?: string | null;
  phone?: string | null;
  email?: string | null;
};

export async function createEmployee(body: EmployeeCreate, orgId?: string) {
  return unwrap(http.post<ApiResponse<IamEmployee>>(base, body, { params: scope(orgId) }));
}

export type EmployeeUpdate = {
  display_name?: string | null;
  is_active?: boolean | null;
  avatar?: string | null;
  phone?: string | null;
  email?: string | null;
};

export async function updateEmployee(id: string, body: EmployeeUpdate, orgId?: string) {
  return unwrap(http.put<ApiResponse<IamEmployee>>(one(id), body, { params: scope(orgId) }));
}

export async function setEmployeePassword(id: string, password: string, orgId?: string) {
  return unwrap(
    http.post<ApiResponse<null>>(`${one(id)}/password`, { password }, { params: scope(orgId) }),
  );
}

export async function resetEmployeeMfa(id: string, reason: string, orgId?: string) {
  return unwrap(
    http.post<ApiResponse<{ changed: boolean }>>(
      `${one(id)}/mfa/reset`,
      {},
      { params: scope(orgId), headers: auditReason(reason) },
    ),
  );
}

export async function deleteEmployee(id: string, reason: string, orgId?: string) {
  return unwrap(
    http.delete<ApiResponse<null>>(one(id), { params: scope(orgId), headers: auditReason(reason) }),
  );
}

export async function assignEmployeeRole(id: string, role_id: string, orgId?: string) {
  return unwrap(
    http.post<ApiResponse<{ changed: boolean }>>(
      `${one(id)}/roles`,
      { role_id },
      { params: scope(orgId) },
    ),
  );
}

export async function removeEmployeeRole(id: string, role_id: string, orgId?: string) {
  return unwrap(
    http.delete<ApiResponse<{ changed: boolean }>>(`${one(id)}/roles`, {
      data: { role_id },
      params: scope(orgId),
    }),
  );
}

export async function listEmployeeRoles(id: string, orgId?: string) {
  return unwrap(http.get<ApiResponse<IamBinding[]>>(`${one(id)}/roles`, { params: scope(orgId) }));
}

export async function getEmployeePermissions(id: string, orgId?: string) {
  return unwrap(
    http.get<ApiResponse<string[]>>(`${one(id)}/permissions`, { params: scope(orgId) }),
  );
}
