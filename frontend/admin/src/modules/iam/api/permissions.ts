import { http, unwrap, type ApiResponse } from '@/api/http';
import type {
  HttpRoutePolicy,
  PermissionDetail,
  PermissionPage,
  PermissionParentSelectNode,
} from './types';

export async function listPermissions() {
  return unwrap(http.get<ApiResponse<PermissionDetail[]>>('/api/v1/admin/rbac/permissions'));
}

/** 租户权限池（角色授权弹窗左侧树）。路由策略要求 `admin:rbac:roles:tenant_pool`（独立于「权限管理」整树读权限）。 */
export async function listTenantPoolPermissions(tenantId?: string) {
  const id = tenantId?.trim();
  return unwrap(
    http.get<ApiResponse<PermissionDetail[]>>('/api/v1/admin/rbac/permissions/tenant-pool', {
      params: id ? { tenant_id: id } : undefined,
    }),
  );
}

/** 父级权限树形选择（编辑时传 exclude 为当前权限编码，避免选自身或子节点） */
export async function listPermissionsParentSelectTree(exclude?: string) {
  return unwrap(
    http.get<ApiResponse<PermissionParentSelectNode[]>>(
      '/api/v1/admin/rbac/permissions/parent-select-tree',
      {
        params: exclude ? { exclude } : {},
      },
    ),
  );
}

export async function listPermissionsPage(params: {
  page: number;
  page_size: number;
  name?: string;
  code?: string;
  resource_type?: string;
}) {
  return unwrap(
    http.get<ApiResponse<PermissionPage>>('/api/v1/admin/rbac/permissions/page', { params }),
  );
}

export async function upsertPermission(body: {
  code: string;
  name: string;
  description?: string;
  resource_type?: string;
  parent_code?: string;
  route_name?: string;
  route_path?: string;
  component_path?: string;
  icon?: string;
  sort_order?: number;
  visible?: boolean;
  api_method?: string;
  api_path?: string;
  api_resources?: Array<{
    method: string;
    path_pattern: string;
    priority: number;
  }>;
}) {
  return unwrap(http.post<ApiResponse<PermissionDetail>>('/api/v1/admin/rbac/permissions', body));
}

export async function deletePermission(code: string) {
  return unwrap(
    http.delete<ApiResponse<string>>(`/api/v1/admin/rbac/permissions/${encodeURIComponent(code)}`),
  );
}

export async function listHttpRoutePolicies() {
  return unwrap(http.get<ApiResponse<HttpRoutePolicy[]>>('/api/v1/admin/rbac/http-route-policies'));
}

export async function upsertHttpRoutePolicy(body: {
  method: string;
  path_pattern: string;
  permission_id?: string | null;
  obj?: string;
  act?: string;
  bypass: boolean;
  priority: number;
}) {
  return unwrap(
    http.put<ApiResponse<HttpRoutePolicy>>('/api/v1/admin/rbac/http-route-policies', body),
  );
}

export async function deleteHttpRoutePolicy(method: string, path_pattern: string) {
  return unwrap(
    http.delete<ApiResponse<string>>('/api/v1/admin/rbac/http-route-policies', {
      params: { method, path_pattern },
    }),
  );
}
