import { defineStore } from 'pinia';
import { ref } from 'vue';

import { appConfig } from '@/config';
const DARK_KEY = appConfig.storagePrefix + '_theme_dark';
const ACCENT_KEY = appConfig.storagePrefix + '_accent';

export type AccentPreset = 'green' | 'blue';

function readDark(): boolean {
  return typeof localStorage !== 'undefined' && localStorage.getItem(DARK_KEY) === '1';
}

function readAccent(): AccentPreset {
  if (typeof localStorage === 'undefined') return 'green';
  const v = localStorage.getItem(ACCENT_KEY);
  return v === 'blue' ? 'blue' : 'green';
}

/** 顶栏：深色模式、主色预设（绿 / 蓝），均持久化到 localStorage。 */
export const useUiStore = defineStore('ui', () => {
  const isDark = ref(readDark());
  /** 默认绿色（与 Naive UI 浅色主色一致），可选蓝色品牌套 */
  const accentPreset = ref<AccentPreset>(readAccent());

  function setDark(v: boolean) {
    isDark.value = v;
    if (typeof localStorage !== 'undefined') {
      if (v) localStorage.setItem(DARK_KEY, '1');
      else localStorage.removeItem(DARK_KEY);
    }
  }

  function toggleTheme() {
    setDark(!isDark.value);
  }

  function setAccentPreset(p: AccentPreset) {
    accentPreset.value = p;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(ACCENT_KEY, p);
    }
  }

  return { isDark, accentPreset, setDark, toggleTheme, setAccentPreset };
});
