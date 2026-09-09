import { http, unwrap, type ApiResponse } from '@/api/http';
import type { IamTenant, TenantAdminMeta, TenantCreateInitialAdmin } from './types';

export async function listTenants() {
  return unwrap(http.get<ApiResponse<IamTenant[]>>('/api/v1/admin/rbac/tenants'));
}

export type TenantCreateBody = {
  code: string;
  name: string;
  tenant_admin?: TenantAdminMeta;
  settings_extra?: Record<string, unknown>;
  initial_admin?: TenantCreateInitialAdmin;
};

export type TenantUpdateBody = {
  code: string;
  name: string;
  is_active: boolean;
  tenant_admin?: TenantAdminMeta;
  settings_extra?: Record<string, unknown>;
};

export async function createTenant(body: TenantCreateBody) {
  return unwrap(http.post<ApiResponse<IamTenant>>('/api/v1/admin/rbac/tenants', body));
}

export async function getTenant(id: string) {
  return unwrap(http.get<ApiResponse<IamTenant>>(`/api/v1/admin/rbac/tenants/${id}`));
}

export async function updateTenant(id: string, body: TenantUpdateBody) {
  return unwrap(http.put<ApiResponse<IamTenant>>(`/api/v1/admin/rbac/tenants/${id}`, body));
}

export async function deleteTenant(id: string) {
  return unwrap(http.delete<ApiResponse<string>>(`/api/v1/admin/rbac/tenants/${id}`));
}

export async function getTenantPermissions(id: string) {
  return unwrap(http.get<ApiResponse<string[]>>(`/api/v1/admin/rbac/tenants/${id}/permissions`));
}

export async function grantTenantPermissions(id: string, permission_codes: string[]) {
  return unwrap(
    http.put<ApiResponse<string[]>>(`/api/v1/admin/rbac/tenants/${id}/permissions`, {
      permission_codes,
    }),
  );
}
