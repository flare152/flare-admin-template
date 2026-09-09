import { http, unwrap, type ApiResponse } from '@/api/http';
import type { IamEmployee, IamRole } from './types';

function tenantHeader(tenantId?: string) {
  const id = tenantId?.trim();
  return id ? { params: { tenant_id: id } } : undefined;
}

export async function listEmployees(params?: {
  limit?: number;
  offset?: number;
  username?: string;
  display_name?: string;
  phone?: string;
  email?: string;
  tenant_id?: string;
}) {
  return unwrap(
    http.get<ApiResponse<IamEmployee[]>>('/api/v1/admin/rbac/employees', { params: params ?? {} }),
  );
}

export async function getEmployee(id: string) {
  return unwrap(http.get<ApiResponse<IamEmployee>>(`/api/v1/admin/rbac/employees/${id}`));
}

export async function createEmployee(
  body: {
    username: string;
    password: string;
    display_name?: string;
    avatar?: string;
    phone?: string;
    email?: string;
    attrs?: Record<string, unknown>;
  },
  tenantId?: string,
) {
  return unwrap(
    http.post<ApiResponse<IamEmployee>>(
      '/api/v1/admin/rbac/employees',
      body,
      tenantHeader(tenantId),
    ),
  );
}

export async function updateEmployee(
  id: string,
  body: {
    display_name?: string;
    is_active?: boolean;
    avatar?: string;
    phone?: string;
    email?: string;
    attrs?: Record<string, unknown>;
  },
) {
  return unwrap(http.put<ApiResponse<IamEmployee>>(`/api/v1/admin/rbac/employees/${id}`, body));
}

export interface EmployeePasswordResult {
  employee: IamEmployee;
  /** 仅重置（未传 password）时返回，供一次性展示与复制 */
  new_password?: string | null;
}

/** POST body：传入且非空的 `password` 为改密；缺省或空串为重置并返回 `new_password`。 */
export async function setEmployeePassword(
  employeeId: string,
  body: { password?: string },
  tenantId?: string,
) {
  return unwrap(
    http.post<ApiResponse<EmployeePasswordResult>>(
      `/api/v1/admin/rbac/employees/${encodeURIComponent(employeeId)}/password`,
      body,
      tenantHeader(tenantId),
    ),
  );
}

export async function deleteEmployee(employeeId: string, tenantId?: string) {
  return unwrap(
    http.delete<ApiResponse<string>>(
      `/api/v1/admin/rbac/employees/${encodeURIComponent(employeeId)}`,
      tenantHeader(tenantId),
    ),
  );
}

export async function assignEmployeeRole(
  employeeId: string,
  body: { role_id: string },
  tenantId?: string,
) {
  return unwrap(
    http.post<ApiResponse<string>>(
      `/api/v1/admin/rbac/employees/${encodeURIComponent(employeeId)}/roles`,
      body,
      tenantHeader(tenantId),
    ),
  );
}

export async function removeEmployeeRole(
  employeeId: string,
  body: { role_id: string },
  tenantId?: string,
) {
  return unwrap(
    http.delete<ApiResponse<string>>(
      `/api/v1/admin/rbac/employees/${encodeURIComponent(employeeId)}/roles`,
      { data: body, ...tenantHeader(tenantId) },
    ),
  );
}

export async function listEmployeeRoles(employeeId: string, tenantId?: string) {
  return unwrap(
    http.get<ApiResponse<IamRole[]>>(
      `/api/v1/admin/rbac/employees/${encodeURIComponent(employeeId)}/roles`,
      tenantHeader(tenantId),
    ),
  );
}

export async function getEmployeePermissions(employeeId: string, tenantId?: string) {
  return unwrap(
    http.get<ApiResponse<string[]>>(
      `/api/v1/admin/rbac/employees/${encodeURIComponent(employeeId)}/permissions`,
      tenantHeader(tenantId),
    ),
  );
}

/** 当前登录主体在租户下的扁平权限码（租户来自 JWT）。 */
export async function getMyPermissions() {
  return unwrap(http.get<ApiResponse<string[]>>('/api/v1/admin/me/permissions'));
}
