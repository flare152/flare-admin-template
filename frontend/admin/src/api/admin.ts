import { http, unwrap, type ApiResponse } from './http';
export interface AuthToken {
  access_token: string;
  token_type: string;
  expires_in: number;
}
export interface AdminMe {
  id: string;
  username: string;
  name: string;
  display_name: string;
  avatar?: string;
  phone?: string;
  email?: string;
  account_kind?: string;
  tenant_id?: string;
}
export interface AdminMenuNode {
  key: string;
  label: string;
  route_name?: string;
  route_path?: string;
  component_path?: string;
  icon?: string;
  children: AdminMenuNode[];
}
export interface AdminNavigation {
  menus: AdminMenuNode[];
  permission_codes: string[];
  home_route_name: string;
}
export const login = (username: string, password: string, tenant_code?: string) =>
  unwrap(
    http.post<ApiResponse<AuthToken>>('/api/v1/admin/rbac/auth/login', {
      username,
      password,
      tenant_code,
    }),
  );
export const fetchAdminMe = () => unwrap(http.get<ApiResponse<AdminMe>>('/api/v1/admin/me'));
export const updateAdminMe = (body: Partial<AdminMe> & { password?: string }) =>
  unwrap(http.put<ApiResponse<AdminMe>>('/api/v1/admin/me', body));
export const fetchAdminNavigation = () =>
  unwrap(http.get<ApiResponse<AdminNavigation>>('/api/v1/admin/me/navigation'));
export const revokeSession = () => http.post('/api/v1/admin/auth/logout');
