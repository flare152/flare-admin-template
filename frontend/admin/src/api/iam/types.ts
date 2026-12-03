/** GET /api/v1/admin/tenants */
export interface IamTenant {
  tenant_id: string;
  code: string;
  name: string;
  is_active: boolean;
  revision: number;
  created_at: number;
  updated_at: number;
}

/** GET /api/v1/admin/rbac/employees */
export interface IamEmployee {
  id: string;
  /** Null for platform staff. */
  tenant_id: string | null;
  username: string;
  display_name: string;
  avatar: string | null;
  phone: string | null;
  email: string | null;
  has_password: boolean;
  is_active: boolean;
  must_change_password: boolean;
  mfa_state?: 'unbound' | 'pending' | 'bound';
  created_at: number;
  updated_at: number;
}

export interface IamRole {
  id: string;
  tenant_id: string | null;
  scope_type: 'platform' | 'tenant';
  code: string;
  name: string;
  description: string | null;
  /** Set for code-owned roles, which cannot be edited. */
  builtin_key: string | null;
  permission_codes: string[];
}

/** GET /api/v1/admin/rbac/employees/{id}/roles */
export interface IamBinding {
  role_id: string;
  code: string;
  name: string;
  builtin_key: string | null;
  scope_type: 'platform' | 'tenant';
  scope_id: string;
  expires_at: number | null;
  is_effective: boolean;
}

/** GET /api/v1/admin/permission-catalog */
export interface PermissionCatalogEntry {
  code: string;
  read_only: boolean;
  platform_only: boolean;
}
