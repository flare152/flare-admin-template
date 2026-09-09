import type { Directive } from 'vue';
import { useAuthStore } from '@/stores/auth';

type PermEl = HTMLElement & { __permBtnDisplay?: string };

function applyPermission(el: PermEl, code: string | undefined) {
  if (!code) return;
  const auth = useAuthStore();
  const visible = auth.hasButton(code);
  if (el.__permBtnDisplay === undefined) {
    el.__permBtnDisplay = el.style.display || '';
  }
  el.style.display = visible ? el.__permBtnDisplay : 'none';
}

export const permBtnDirective: Directive<PermEl, string> = {
  mounted(el, binding) {
    applyPermission(el, binding.value);
  },
  updated(el, binding) {
    applyPermission(el, binding.value);
  },
};
