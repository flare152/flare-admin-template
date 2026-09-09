<script setup lang="ts">
import { ref } from 'vue';
import { useRouter } from 'vue-router';
import { useMessage } from 'naive-ui';
import { login } from '@/api/admin';
import { useAuthStore } from '@/stores/auth';
import { syncDynamicAdminRoutes, resolvePostLoginNavigation } from '@/router';
const router = useRouter(),
  auth = useAuthStore(),
  message = useMessage();
const username = ref(''),
  password = ref(''),
  tenant = ref(''),
  remember = ref(false),
  busy = ref(false);
async function submit() {
  if (!username.value || !password.value) {
    message.warning('请输入账号和密码');
    return;
  }
  busy.value = true;
  try {
    const out = await login(username.value, password.value, tenant.value || undefined);
    auth.setToken(out.access_token, remember.value, out.expires_in);
    await auth.ensureMe();
    await auth.ensureTenantContext();
    syncDynamicAdminRoutes(auth.menuTree);
    await router.replace(resolvePostLoginNavigation());
  } catch (e) {
    message.error(e instanceof Error ? e.message : '登录失败');
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <div class="login-page">
    <div class="login-story">
      <div class="login-wordmark">舟 / XIAOZHOU</div>
      <div>
        <small>ADMINISTRATION WORKSPACE</small>
        <h1>每一项管理，<br />都有清晰的秩序。</h1>
        <p>用户与权限 · 租户空间 · 数据字典 · 任务调度</p>
      </div>
      <footer>小舟管理后台开发模板</footer>
    </div>
    <main class="login-main">
      <n-card :bordered="false" style="max-width: 400px"
        ><h2>登录管理中心</h2>
        <p class="login-hint">使用你的管理账号继续</p>
        <n-form @submit.prevent="submit"
          ><n-form-item label="账号"
            ><n-input
              v-model:value="username"
              autocomplete="username"
              placeholder="请输入账号" /></n-form-item
          ><n-form-item label="密码"
            ><n-input
              v-model:value="password"
              type="password"
              show-password-on="click"
              autocomplete="current-password"
              placeholder="请输入密码" /></n-form-item
          ><n-form-item label="租户编码（可选）"
            ><n-input v-model:value="tenant" placeholder="用户名跨租户重复时填写" /></n-form-item
          ><n-checkbox v-model:checked="remember">记住登录</n-checkbox
          ><n-button
            attr-type="submit"
            type="primary"
            block
            size="large"
            :loading="busy"
            style="margin-top: 24px"
            >登录</n-button
          ></n-form
        ></n-card
      >
    </main>
  </div>
</template>
<style scoped>
.login-page {
  height: 100vh;
  display: grid;
  grid-template-columns: 46% 54%;
}
.login-story {
  background: #234d41;
  color: #e8efe8;
  padding: 52px;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
}
.login-wordmark {
  font-size: 15px;
  letter-spacing: 4px;
}
.login-story small {
  color: #a5bfa9;
  font-size: 10px;
  letter-spacing: 3px;
}
.login-story h1 {
  font-family: 'Songti SC', 'STSong', serif;
  font-size: clamp(32px, 3.5vw, 52px);
  font-weight: 500;
  line-height: 1.6;
}
.login-story p,
.login-story footer {
  font-size: 12px;
  color: #a5bfa9;
}
.login-main {
  display: grid;
  place-items: center;
  padding: 24px;
}
.login-main h2 {
  font-size: 25px;
  font-weight: 600;
  margin-bottom: 6px;
}
.login-hint {
  color: #88928e;
  margin-bottom: 32px;
}
@media (max-width: 760px) {
  .login-page {
    grid-template-columns: 1fr;
  }
  .login-story {
    display: none;
  }
}
</style>
