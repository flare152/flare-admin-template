/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_API_BASE: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}

import 'vue-router';

declare module 'vue-router' {
  interface RouteMeta {
    public?: boolean;
    requiresAuth?: boolean;
    /** 基于 RBAC 的菜单/路由权限点 */
    permission?: {
      obj: string;
      act: 'read' | 'write';
    };
  }
}
