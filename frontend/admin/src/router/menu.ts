import type { Component } from 'vue';
import {
  BookOutline,
  BusinessOutline,
  CubeOutline,
  DocumentTextOutline,
  FolderOpenOutline,
  GridOutline,
  MegaphoneOutline,
  PeopleOutline,
  SettingsOutline,
  ShieldCheckmarkOutline,
  TimeOutline,
} from '@vicons/ionicons5';
import { PERMISSIONS, type PermissionCode } from '@/api/generated/permissions';

/** One code-owned menu entry; leaves are routes, shown only with their permission code. */
export interface AdminMenuNode {
  key: string;
  label: string;
  icon: Component;
  route_name?: string;
  path?: string;
  permission?: PermissionCode;
  /** Tenant-owned data: platform accounts have no tenant and never see it. */
  tenantOnly?: boolean;
  component?: () => Promise<unknown>;
  children?: AdminMenuNode[];
}

export const adminMenu: AdminMenuNode[] = [
  {
    key: 'overview',
    label: 'Overview',
    icon: GridOutline,
    route_name: 'overview',
    path: 'overview',
    component: () => import('@/views/OverviewView.vue'),
  },
  {
    key: 'admin:rbac',
    label: 'Access control',
    icon: ShieldCheckmarkOutline,
    children: [
      {
        key: 'rbac-employees',
        label: 'Users',
        icon: PeopleOutline,
        route_name: 'rbac-employees',
        path: 'rbac/employees',
        permission: PERMISSIONS.ADMIN_RBAC_EMPLOYEES,
        component: () => import('@/views/rbac/EmployeesView.vue'),
      },
      {
        key: 'rbac-roles',
        label: 'Roles',
        icon: ShieldCheckmarkOutline,
        route_name: 'rbac-roles',
        path: 'rbac/roles',
        permission: PERMISSIONS.ADMIN_RBAC_ROLES,
        component: () => import('@/views/rbac/RolesView.vue'),
      },
      {
        key: 'rbac-tenants',
        label: 'Tenants',
        icon: BusinessOutline,
        route_name: 'rbac-tenants',
        path: 'tenants',
        permission: PERMISSIONS.CATALOG_TENANTS_READ,
        component: () => import('@/views/rbac/TenantsView.vue'),
      },
    ],
  },
  {
    key: 'admin:system',
    label: 'System',
    icon: SettingsOutline,
    children: [
      {
        key: 'settings',
        label: 'Settings',
        icon: SettingsOutline,
        route_name: 'settings',
        path: 'system/settings',
        permission: PERMISSIONS.ADMIN_SETTINGS,
        component: () => import('@/views/SettingsView.vue'),
      },
      {
        key: 'notices',
        label: 'Notices',
        icon: MegaphoneOutline,
        route_name: 'notices',
        path: 'system/notices',
        permission: PERMISSIONS.ADMIN_NOTICES,
        component: () => import('@/views/NoticesView.vue'),
      },
      {
        key: 'dictionaries',
        label: 'Dictionaries',
        icon: BookOutline,
        route_name: 'dictionaries',
        path: 'system/dictionaries',
        permission: PERMISSIONS.ADMIN_DICTIONARIES,
        tenantOnly: true,
        component: () => import('@/views/DictionaryView.vue'),
      },
      {
        key: 'jobs',
        label: 'Jobs',
        icon: TimeOutline,
        route_name: 'jobs',
        path: 'system/jobs',
        permission: PERMISSIONS.ADMIN_JOBS,
        component: () => import('@/views/JobsView.vue'),
      },
      {
        key: 'files',
        label: 'Files',
        icon: FolderOpenOutline,
        route_name: 'files',
        path: 'system/files',
        permission: PERMISSIONS.ADMIN_FILES,
        tenantOnly: true,
        component: () => import('@/views/FilesView.vue'),
      },
      {
        key: 'operation-logs',
        label: 'Operation logs',
        icon: DocumentTextOutline,
        route_name: 'operation-logs',
        path: 'system/operation-logs',
        permission: PERMISSIONS.ADMIN_LOGS,
        component: () => import('@/views/OperationLogsView.vue'),
      },
    ],
  },
  {
    key: 'admin:examples',
    label: 'Examples',
    icon: CubeOutline,
    children: [
      {
        key: 'assets',
        label: 'Assets',
        icon: CubeOutline,
        route_name: 'assets',
        path: 'examples/assets',
        permission: PERMISSIONS.ADMIN_ASSETS,
        tenantOnly: true,
        component: () => import('@/views/AssetView.vue'),
      },
    ],
  },
];

export function menuLeaves(nodes: AdminMenuNode[] = adminMenu): AdminMenuNode[] {
  return nodes.flatMap((n) => (n.children ? menuLeaves(n.children) : [n]));
}

/** The menu `can` allows; empty groups disappear. */
export function visibleMenu(
  can: (code: PermissionCode) => boolean,
  hasTenant: boolean,
  nodes: AdminMenuNode[] = adminMenu,
): AdminMenuNode[] {
  return nodes.flatMap((n) => {
    if (!n.children)
      return (!n.permission || can(n.permission)) && (!n.tenantOnly || hasTenant) ? [n] : [];
    const children = visibleMenu(can, hasTenant, n.children);
    return children.length ? [{ ...n, children }] : [];
  });
}
