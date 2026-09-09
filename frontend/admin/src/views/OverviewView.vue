<script setup lang="ts">
import { ref, onMounted } from 'vue';
import { systemGet } from '@/api/system';
import { useAuthStore } from '@/stores/auth';
const auth = useAuthStore(),
  stats = ref<Record<string, number>>({}),
  error = ref(''),
  loading = ref(false);
const metrics = [
  ['employees', '管理用户'],
  ['dictionaries', '数据字典'],
  ['jobs', '定时任务'],
  ['operations', '操作记录'],
];
async function load() {
  loading.value = true;
  error.value = '';
  try {
    stats.value = await systemGet('/overview');
  } catch (e) {
    error.value = String(e);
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
        <h1>工作概览</h1>
        <p>{{ auth.meName }}，欢迎回来。这里是你的管理工作空间。</p>
      </div>
      <n-button @click="load" :loading="loading">刷新概览</n-button>
    </header>
    <n-alert v-if="error" type="error">{{ error }}</n-alert>
    <div class="section-note">
      {{
        auth.appMode === 'single'
          ? '你正在管理当前应用的数据与任务。'
          : auth.tenantId
            ? '你正在管理当前租户的数据与任务。'
            : '你正在管理平台租户与权限。业务数据请使用对应租户账号管理。'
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
    ><n-card title="今日关注"
      ><n-alert v-if="stats.failed_runs" type="warning"
        >过去 24 小时有 {{ stats.failed_runs }} 次任务执行失败或超时，请查看运行记录。</n-alert
      ><n-empty v-else description="过去 24 小时暂无失败任务" style="padding: 38px 0" /></n-card
    ><n-card title="工作空间说明" style="margin-top: 20px"
      ><n-grid :cols="3" :x-gap="24"
        ><n-grid-item
          ><strong>权限有边界</strong>
          <p>菜单、按钮和接口遵循统一权限规则。</p></n-grid-item
        ><n-grid-item
          ><strong>数据有归属</strong>
          <p>
            {{
              auth.appMode === 'single'
                ? '业务数据由应用账号与权限保护。'
                : '业务数据随账号绑定的租户隔离。'
            }}
          </p></n-grid-item
        ><n-grid-item
          ><strong>操作可追溯</strong>
          <p>管理变更保存操作结果和请求编号。</p></n-grid-item
        ></n-grid
      ></n-card
    >
  </section>
</template>
