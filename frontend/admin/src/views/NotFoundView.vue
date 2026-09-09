<script setup lang="ts">
import { t } from '@/i18n';
</script>
<template>
  <n-result
    status="404"
    :title="t('notFound.title')"
    :description="t('notFound.description')"
    style="padding: 20vh 0"
    ><template #footer
      ><n-button @click="$router.push('/')">{{ t('notFound.back') }}</n-button></template
    ></n-result
  >
</template>
