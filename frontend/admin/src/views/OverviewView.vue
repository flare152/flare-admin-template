<script setup lang="ts">
import { errorMessage } from '@/api/errors';
import { computed, ref, onMounted } from 'vue';
import { t, menuLabel, localizedDateTime } from '@/i18n';
import { fetchMyNotices, type MyNotice } from '@/api/admin';
import { useAuthStore } from '@/stores/auth';
import { menuLeaves, visibleMenu } from '@/router/menu';
const auth = useAuthStore(),
  notices = ref<MyNotice[]>([]),
  error = ref(''),
  loading = ref(false);
const links = computed(() =>
  menuLeaves(visibleMenu(auth.permissionCodes, !!auth.tenantId)).filter(
    (n) => n.route_name !== 'overview',
  ),
);
const alertType = (level: MyNotice['level']) =>
  level === 'critical' ? 'error' : level === 'warning' ? 'warning' : 'info';
async function load() {
  loading.value = true;
  error.value = '';
  try {
    notices.value = await fetchMyNotices();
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
    <n-card size="small" style="margin-bottom: 20px">
      <n-descriptions label-placement="left" :column="1" size="small">
        <n-descriptions-item :label="t('user.account')">{{ auth.meUsername }}</n-descriptions-item>
        <n-descriptions-item :label="t('overview.scope')">{{
          auth.appMode === 'single'
            ? t('overview.applicationScope')
            : auth.tenantId
              ? t('overview.tenantLabel', { id: auth.tenantId })
              : t('overview.platformScope')
        }}</n-descriptions-item>
      </n-descriptions>
    </n-card>
    <n-card :title="t('notice.mine')" style="margin-bottom: 20px">
      <n-alert v-if="error" type="error">{{ error }}</n-alert>
      <n-space v-else-if="notices.length" vertical>
        <n-alert v-for="n in notices" :key="n.id" :type="alertType(n.level)" :title="n.title"
          >{{ n.body }}
          <div v-if="n.ends_at" class="notice-meta">
            {{ t('notice.until', { time: localizedDateTime(n.ends_at) }) }}
          </div></n-alert
        >
      </n-space>
      <n-empty v-else :description="t('notice.none')" />
    </n-card>
    <n-card :title="t('overview.quickLinks')">
      <n-space v-if="links.length"
        ><router-link v-for="n in links" :key="n.key" :to="{ name: n.route_name }"
          ><n-button secondary
            ><template #icon><n-icon :component="n.icon" /></template>{{ menuLabel(n) }}</n-button
          ></router-link
        ></n-space
      >
      <n-empty v-else :description="t('navigation.noFeatures')" />
    </n-card>
  </section>
</template>
<style scoped>
.notice-meta {
  margin-top: 6px;
  font-size: 12px;
  opacity: 0.7;
}
</style>
