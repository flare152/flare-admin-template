<script setup lang="ts">
import { t } from '@/i18n';
</script>
<template>
  <n-result
    status="404"
    :title="t('页面不存在')"
    :description="t('页面可能已移除，或你没有访问权限。')"
    style="padding: 20vh 0"
    ><template #footer
      ><n-button @click="$router.push('/')">{{ t('返回工作空间') }}</n-button></template
    ></n-result
  >
</template>
