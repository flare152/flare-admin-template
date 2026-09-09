/**
 * 将导航接口返回的 `icon` 字符串映射为 `@vicons/ionicons5` 组件（见 `ioniconsMenuCatalog`）。
 */
import type { Component } from 'vue';
import { GridOutline } from '@vicons/ionicons5';
import { getCatalogIconComponent } from './ioniconsMenuCatalog';

export { MENU_ICON_CATALOG, getCatalogIconComponent } from './ioniconsMenuCatalog';

export function menuIconComponent(icon?: string | null): Component {
  const k = (icon ?? '').trim().toLowerCase();
  if (!k) return GridOutline;
  return getCatalogIconComponent(k) || GridOutline;
}

export { LogOutOutline } from '@vicons/ionicons5';
