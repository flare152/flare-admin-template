import { defineStore } from 'pinia';
import { ref } from 'vue';

import { appConfig } from '@/config';
const DARK_KEY = appConfig.storagePrefix + '_theme_dark';
function readDark(): boolean {
  return typeof localStorage !== 'undefined' && localStorage.getItem(DARK_KEY) === '1';
}

export const useUiStore = defineStore('ui', () => {
  const isDark = ref(readDark());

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

  return { isDark, setDark, toggleTheme };
});
