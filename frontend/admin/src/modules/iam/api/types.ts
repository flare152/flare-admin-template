/** 与后端 `TenantAdminMeta` 一致。 */
export interface TenantAdminMeta {
  note?: string | null;
}

export interface TenantAdminUser {
  user_sub: string;
  username?: string | null;
  display_name?: string | null;
  role_code?: string | null;
  role_name?: string | null;
  source: 'role' | 'tenant_superuser' | string;
  is_active?: boolean | null;
}

export interface IamTenant {
  id: string;
  code: string;
  name: string;
  is_active: boolean;
  tenant_admin: TenantAdminMeta;
  tenant_admin_users: TenantAdminUser[];
  /** 除 tenant_admin 外的其它顶层 settings 键 */
  settings_extra: Record<string, unknown>;
}

/** POST /rbac/tenants 可选：创建后写入 `iam_employees` 并绑定租户内角色。 */
export interface TenantCreateInitialAdmin {
  username: string;
  password: string;
  display_name?: string;
  phone?: string;
  email?: string;
  attrs?: Record<string, unknown>;
  /** 默认 `admin` */
  role_code?: string;
}

/** GET/POST …/rbac/employees */
export interface IamEmployee {
  id: string;
  /** 归属租户 UUID；平台级账号为 `null`/`undefined` */
  tenant_id?: string | null;
  username: string;
  display_name: string;
  /** 头像 URL；未设置时可能缺省 */
  avatar?: string | null;
  /** 手机号 */
  phone?: string | null;
  /** 邮箱 */
  email?: string | null;
  /** 是否已设置登录密码（接口不返回哈希） */
  has_password: boolean;
  is_active: boolean;
  attrs: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface IamRole {
  id: string;
  tenant_id: string;
  code: string;
  name: string;
  description?: string | null;
}

export interface PermissionCode {
  code: string;
}

export interface PermissionDetail {
  code: string;
  name: string;
  description?: string | null;
  resource_type?: string;
  parent_code?: string | null;
  route_name?: string | null;
  route_path?: string | null;
  component_path?: string | null;
  icon?: string | null;
  sort_order?: number;
  visible?: boolean;
  api_method?: string | null;
  api_path?: string | null;
  api_resources?: Array<{
    method: string;
    path_pattern: string;
    priority: number;
  }>;
  children?: PermissionDetail[];
}

export interface PermissionPage {
  items: PermissionDetail[];
  total: number;
  page: number;
  page_size: number;
}

/** 与 naive-ui TreeSelectOption 字段一致，来自 GET .../permissions/parent-select-tree */
export interface PermissionParentSelectNode {
  key: string;
  label: string;
  children?: PermissionParentSelectNode[];
}

export interface HttpRoutePolicy {
  method: string;
  path_pattern: string;
  /** 绑定的 iam_permissions.id */
  permission_id?: string | null;
  /** 鉴权用权限码，与分配侧 iam_permissions.code 一致 */
  permission_code?: string | null;
  obj: string;
  act: string;
  bypass: boolean;
  priority: number;
}
