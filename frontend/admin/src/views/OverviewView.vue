<script setup lang="ts">
import { errorMessage } from '@/api/errors';
import { computed } from 'vue';

import { t } from '@/i18n';

import { ref, onMounted } from 'vue';
import { systemGet } from '@/api/system';
import { useAuthStore } from '@/stores/auth';
const auth = useAuthStore(),
  stats = ref<Record<string, number>>({}),
  error = ref(''),
  loading = ref(false);
const metrics = computed(() => [
  ['employees', t('overview.users')],
  ['dictionaries', t('dictionary.title')],
  ['jobs', t('job.title')],
  ['operations', t('overview.operations')],
]);
async function load() {
  loading.value = true;
  error.value = '';
  try {
    stats.value = await systemGet('/overview');
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    loading.value = false;
  }
}
onMounted(load);
</script>
<template>
  <section class="page">
    <header class="page-heading">
      <div>
        <h1>{{ t('overview.title') }}</h1>
        <p>{{ t('overview.welcome', { name: auth.meName }) }}</p>
      </div>
      <n-button @click="load" :loading="loading">{{ t('overview.refresh') }}</n-button>
    </header>
    <n-alert v-if="error" type="error">{{ error }}</n-alert>
    <div class="section-note">
      {{
        auth.appMode === 'single'
          ? t('overview.applicationScope')
          : auth.tenantId
            ? t('overview.tenantScope')
            : t('overview.platformScope')
      }}
    </div>
    <n-grid :cols="4" :x-gap="18" responsive="screen" item-responsive
      ><n-grid-item v-for="[key, label] in metrics" :key="key" span="2 m:1"
        ><n-card size="small" style="margin-bottom: 18px"
          ><span style="color: #7a8782; font-size: 13px">{{ label }}</span>
          <div style="font-size: 34px; font-weight: 500; margin-top: 14px">
            {{ stats[key] ?? '—' }}
          </div></n-card
        ></n-grid-item
      ></n-grid
    ><n-card :title="t('overview.attention')"
      ><n-alert v-if="stats.failed_runs" type="warning">{{
        t('overview.failedRuns', { count: stats.failed_runs })
      }}</n-alert
      ><n-empty v-else :description="t('overview.noFailures')" style="padding: 38px 0" /></n-card
    ><n-card :title="t('overview.about')" style="margin-top: 20px"
      ><n-grid :cols="3" :x-gap="24"
        ><n-grid-item
          ><strong>{{ t('overview.permissions') }}</strong>
          <p>{{ t('overview.permissionsHelp') }}</p></n-grid-item
        ><n-grid-item
          ><strong>{{ t('overview.ownership') }}</strong>
          <p>
            {{
              auth.appMode === 'single' ? t('overview.applicationData') : t('overview.tenantData')
            }}
          </p></n-grid-item
        ><n-grid-item
          ><strong>{{ t('login.audit') }}</strong>
          <p>{{ t('overview.auditHelp') }}</p></n-grid-item
        ></n-grid
      ></n-card
    >
  </section>
</template>
