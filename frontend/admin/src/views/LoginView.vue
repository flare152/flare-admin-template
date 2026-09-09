<script setup lang="ts">
import { errorMessage } from '@/api/errors';
import { t, localizedText } from '@/i18n';

import LanguageSelect from '@/components/LanguageSelect.vue';
import { ref, onMounted, onBeforeUnmount, watchEffect } from 'vue';
import { useRouter } from 'vue-router';
import { login, loginOptions, issueCaptcha, type LoginOptions, type Challenge } from '@/api/admin';
import { useAuthStore } from '@/stores/auth';
import { syncDynamicAdminRoutes, resolvePostLoginNavigation } from '@/router';
const router = useRouter(),
  auth = useAuthStore();
const username = ref(''),
  password = ref(''),
  remember = ref(false),
  busy = ref(false),
  visible = ref(false),
  error = ref('');
async function submit() {
  if (busy.value || !options.value || loading.value) return;
  error.value = '';
  if (!username.value.trim() || !password.value) {
    error.value = t('login.credentialsRequired');
    return;
  }
  busy.value = true;
  try {
    const out = await login(username.value.trim(), password.value, {
      captcha_id: challenge.value?.id,
      captcha_answer: answer.value,
    });
    auth.setToken(out.access_token, remember.value, out.expires_in);
    await auth.ensureMe();
    await auth.ensureTenantContext();
    syncDynamicAdminRoutes(auth.menuTree);
    await router.replace(resolvePostLoginNavigation());
  } catch (e) {
    error.value = errorMessage(e);
    await loadOptions();
  } finally {
    busy.value = false;
  }
}
const options = ref<LoginOptions>();
watchEffect(() => {
  if (options.value)
    document.title = localizedText(
      options.value.settings.site_name,
      options.value.settings.site_name_i18n,
    );
});
const challenge = ref<Challenge>();
const answer = ref('');
const loading = ref(true),
  captchaLoading = ref(false),
  remaining = ref(0);
let deadline = 0,
  timer: ReturnType<typeof setInterval> | undefined;
async function refreshCaptcha() {
  if (captchaLoading.value) return;
  captchaLoading.value = true;
  challenge.value = undefined;
  answer.value = '';
  try {
    challenge.value = await issueCaptcha();
    deadline = Date.now() + challenge.value.expires_in * 1000;
    remaining.value = challenge.value.expires_in;
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    captchaLoading.value = false;
  }
}
async function loadOptions() {
  loading.value = true;
  options.value = undefined;
  try {
    options.value = await loginOptions();
    if (options.value.settings.captcha_enabled) await refreshCaptcha();
    else {
      challenge.value = undefined;
      answer.value = '';
    }
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    loading.value = false;
  }
}
onMounted(() => {
  void loadOptions();
  timer = setInterval(() => {
    remaining.value = Math.max(0, Math.ceil((deadline - Date.now()) / 1000));
  }, 1000);
});
onBeforeUnmount(() => clearInterval(timer));
</script>
<template>
  <div class="flare-login">
    <section class="flare-scene" :aria-label="t('login.workspaceLabel')">
      <header class="flare-brand">
        <svg viewBox="0 0 32 36" aria-hidden="true">
          <path d="M8 3H29L25 10H13L10 16H23L19 23H7L2 33H-2Z" fill="currentColor" /></svg
        ><span>FLARE<span class="brand-caption">ADMIN WORKSPACE</span></span>
      </header>
      <div class="flare-art" aria-hidden="true">
        <svg viewBox="0 0 800 650" class="light-field">
          <defs>
            <linearGradient id="glass" x1="0" y1="0" x2="1" y2="1">
              <stop stop-color="#e9f4ff" stop-opacity=".8" />
              <stop offset=".48" stop-color="#82e7f4" stop-opacity=".12" />
              <stop offset="1" stop-color="#4b7cff" stop-opacity=".65" />
            </linearGradient>
            <linearGradient id="edge">
              <stop stop-color="#82e7f4" stop-opacity=".08" />
              <stop offset=".6" stop-color="#e9f4ff" />
              <stop offset="1" stop-color="#4b7cff" stop-opacity=".05" />
            </linearGradient>
            <radialGradient id="halo">
              <stop stop-color="#4b7cff" stop-opacity=".27" />
              <stop offset="1" stop-color="#4b7cff" stop-opacity="0" />
            </radialGradient>
            <filter id="bloom"><feGaussianBlur stdDeviation="5" /></filter>
          </defs>
          <ellipse cx="412" cy="323" rx="325" ry="250" fill="url(#halo)" />
          <g fill="none" stroke="#82e7f4" stroke-opacity=".13">
            <ellipse cx="400" cy="342" rx="284" ry="109" transform="rotate(-28 400 342)" />
            <ellipse
              cx="400"
              cy="342"
              rx="324"
              ry="150"
              transform="rotate(-28 400 342)"
              stroke-dasharray="2 10"
            />
          </g>
          <g class="beam" fill="none" stroke="url(#edge)">
            <path d="M0 504L373 306L796 102" stroke-width="3" filter="url(#bloom)" />
            <path d="M0 504L373 306L796 102" />
            <path d="M399 326L800 236" stroke-opacity=".6" />
            <path d="M388 340L773 442" stroke-opacity=".35" />
            <path d="M382 352L689 582" stroke-opacity=".25" />
          </g>
          <g class="prism">
            <path
              d="M331 175L540 175L510 232L383 232L353 288L476 288L446 346L321 346L258 465L198 465Z"
              fill="url(#glass)"
              stroke="#82e7f4"
              stroke-opacity=".75"
            />
            <path
              d="M331 175L352 152H561L540 175M540 175L561 152L531 209L510 232M476 288L497 265L467 323L446 346M258 465L279 442L342 323"
              fill="none"
              stroke="#e9f4ff"
              stroke-opacity=".4"
            />
            <path d="M198 465L220 442L352 152" fill="none" stroke="#4b7cff" />
            <path d="M353 288L374 265H497" fill="none" stroke="#82e7f4" stroke-opacity=".4" />
          </g>
          <circle cx="375" cy="310" r="7" fill="#82e7f4" filter="url(#bloom)" />
          <circle cx="375" cy="310" r="2" fill="#e9f4ff" />
        </svg>
        <span class="art-caption">ONE WORKSPACE. CLEAR FOCUS.</span>
      </div>
      <div class="flare-story">
        <p class="eyebrow">{{ t('login.workspaceBadge') }}</p>
        <h1>
          {{ t('login.headlineLead') }}<br />{{ t('login.headlineFocus')
          }}<span>{{ t('login.period') }}</span>
        </h1>
        <p class="story-copy">{{ t('login.welcomeLead') }}<br />{{ t('login.welcomeDetail') }}</p>
      </div>
      <footer class="scene-footer">
        <span>{{
          localizedText(options?.settings.site_name || '', options?.settings.site_name_i18n) ||
          t('login.workspace')
        }}</span
        ><i></i><span>{{ t('login.permissions') }}</span
        ><i></i><span>{{ t('login.audit') }}</span>
      </footer>
    </section>
    <main class="access-panel">
      <div class="panel-top">
        <LanguageSelect />
        <span>{{
          localizedText(options?.settings.site_name || '', options?.settings.site_name_i18n) ||
          t('app.name')
        }}</span
        ><svg viewBox="0 0 24 24" aria-hidden="true">
          <path
            d="M12 3l8 3v6c0 5-8 9-8 9s-8-4-8-9V6zM8 11l3 3 5-5"
            fill="none"
            stroke="currentColor"
            stroke-width="1.5"
          />
        </svg>
      </div>
      <div class="access-content">
        <span class="access-eyebrow">{{
          localizedText(options?.settings.site_name || '', options?.settings.site_name_i18n) ||
          'FLARE ADMIN'
        }}</span>
        <h2>
          {{
            localizedText(
              options?.settings.login_title || '',
              options?.settings.login_title_i18n,
            ) || t('login.title')
          }}
        </h2>
        <p class="access-hint">
          {{
            localizedText(
              options?.settings.login_description || '',
              options?.settings.login_description_i18n,
            ) || t('login.settingsLoading')
          }}
        </p>
        <form @submit.prevent="submit" class="access-form">
          <div class="field">
            <label for="flare-username">{{ t('login.account') }}<span>ACCOUNT</span></label
            ><input
              id="flare-username"
              v-model="username"
              autocomplete="username"
              :placeholder="t('login.accountPlaceholder')"
              required
              maxlength="128"
              :aria-invalid="!!error"
            />
          </div>
          <div class="field">
            <label for="flare-password">{{ t('login.password') }}<span>PASSWORD</span></label>
            <div class="password-field">
              <input
                id="flare-password"
                v-model="password"
                :type="visible ? 'text' : 'password'"
                autocomplete="current-password"
                :placeholder="t('login.passwordPlaceholder')"
                required
                maxlength="256"
                :aria-invalid="!!error"
              /><button
                type="button"
                class="reveal"
                @click="visible = !visible"
                :aria-label="visible ? t('login.hidePassword') : t('login.showPassword')"
                :aria-pressed="visible"
              >
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path
                    d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.5"
                  />
                  <circle
                    cx="12"
                    cy="12"
                    r="3"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.5"
                  />
                  <path v-if="visible" d="M3 3l18 18" stroke="currentColor" stroke-width="1.5" />
                </svg>
              </button>
            </div>
          </div>
          <div v-if="options?.settings.captcha_enabled" class="field">
            <label for="flare-captcha">{{ t('login.captcha') }}<span>VERIFICATION</span></label>
            <div class="captcha-row">
              <input
                id="flare-captcha"
                v-model="answer"
                inputmode="numeric"
                autocomplete="off"
                maxlength="5"
                pattern="[0-9]{5}"
                :placeholder="t('login.captchaPlaceholder')"
                required
              />
              <button
                type="button"
                class="captcha-image"
                :disabled="captchaLoading"
                @click="refreshCaptcha"
                :aria-label="t('login.refreshCaptcha')"
              >
                <img
                  v-if="challenge && remaining > 0"
                  :src="challenge.image"
                  :alt="t('login.captchaImage')"
                /><span v-else>{{ captchaLoading ? t('login.loading') : t('login.refresh') }}</span>
              </button>
            </div>
            <p class="captcha-hint">
              {{ remaining > 0 ? t('login.captchaHelp') : t('login.captchaExpired')
              }}<span v-if="challenge && remaining > 0"
                >{{ remaining }} {{ t('login.seconds') }}</span
              >
            </p>
          </div>
          <label class="remember"
            ><input v-model="remember" type="checkbox" /><span>{{
              t('login.remember')
            }}</span></label
          >
          <p v-if="error" role="alert" class="login-error">{{ error }}</p>
          <button
            class="enter-button"
            type="submit"
            :disabled="
              busy ||
              loading ||
              !options ||
              (options.settings.captcha_enabled && (!challenge || remaining === 0))
            "
            :aria-busy="busy || loading"
          >
            <span>{{
              busy
                ? t('login.signingIn')
                : loading
                  ? t('login.loadingWorkspace')
                  : t('login.submit')
            }}</span
            ><span aria-hidden="true">{{ busy ? '···' : '↗' }}</span>
          </button>
        </form>
        <p class="access-help">{{ t('login.contactAdmin') }}</p>
        <button v-if="!options && !loading" class="entry-link" @click="loadOptions">
          {{ t('login.reloadSettings') }}
        </button>
      </div>
      <footer class="panel-footer">
        <span>FLARE ADMIN</span><span>{{ t('login.tagline') }}</span>
      </footer>
    </main>
  </div>
</template>
<style scoped>
.captcha-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 145px;
  gap: 12px;
}
.captcha-image {
  border: 1px solid #92a7ba40;
  border-radius: 5px;
  background: #e0edf7;
  padding: 0;
  overflow: hidden;
  cursor: pointer;
  color: #1e4470;
  height: 50px;
}
.captcha-image img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: contain;
}
.captcha-hint {
  display: flex;
  justify-content: space-between;
  font-size: 11px;
  color: var(--muted);
  margin: 8px 0 0;
}
.entry-link {
  border: 0;
  background: none;
  padding: 0;
  margin-top: 24px;
  font-size: 12px;
  color: var(--ice);
  cursor: pointer;
}
.access-hint {
  line-height: 1.7;
  overflow-wrap: anywhere;
}

.flare-login {
  --deep: #071320;
  --surface: #102338;
  --ice: #82e7f4;
  --blue: #4b7cff;
  --ink: #e9f4ff;
  --muted: #92a7ba;
  min-height: 100dvh;
  height: 100%;
  overflow: auto;
  display: grid;
  grid-template-columns: minmax(0, 1.16fr) minmax(440px, 1fr);
  background: var(--deep);
  color: var(--ink);
  font-family: 'PingFang SC', 'Microsoft YaHei', sans-serif;
}
.flare-scene {
  position: relative;
  isolation: isolate;
  min-height: 740px;
  padding: 44px 8%;
  overflow: hidden;
  background: radial-gradient(ellipse at 55% 39%, #102338 0%, #071320 65%);
}
.flare-brand {
  display: flex;
  align-items: center;
  gap: 15px;
  font-family: 'Arial Black', 'Helvetica Neue', sans-serif;
  font-weight: 800;
  font-size: 24px;
  letter-spacing: 5px;
}
.flare-brand svg {
  width: 28px;
  height: 32px;
  color: var(--ice);
}
.brand-caption {
  display: block;
  font:
    9px 'SFMono-Regular',
    Consolas,
    monospace;
  letter-spacing: 2.8px;
  color: var(--muted);
  margin-top: 3px;
}
.flare-art {
  position: absolute;
  inset: 50px -80px 160px -15px;
  z-index: -1;
}
.light-field {
  width: 100%;
  height: 100%;
  max-height: 650px;
}
.art-caption {
  position: absolute;
  top: 64%;
  right: 11%;
  writing-mode: vertical-rl;
  font:
    9px 'SFMono-Regular',
    Consolas,
    monospace;
  letter-spacing: 3px;
  color: var(--muted);
}
.flare-story {
  position: absolute;
  bottom: 132px;
  left: 8%;
  right: 8%;
}
.eyebrow {
  font-size: 11px;
  letter-spacing: 4px;
  color: var(--ice);
  margin: 0 0 18px;
}
.flare-story h1 {
  font-weight: 500;
  font-size: clamp(38px, 3.7vw, 60px);
  line-height: 1.3;
  letter-spacing: 2px;
  margin: 0 0 22px;
}
.flare-story h1 span {
  color: var(--ice);
}
.story-copy {
  font-size: 13px;
  line-height: 1.9;
  color: var(--muted);
  margin: 0;
}
.scene-footer {
  position: absolute;
  bottom: 42px;
  left: 8%;
  right: 8%;
  display: flex;
  gap: 18px;
  align-items: center;
  font-size: 11px;
  color: var(--muted);
  border-top: 1px solid #92a7ba25;
  padding-top: 24px;
}
.scene-footer i {
  height: 3px;
  width: 3px;
  background: var(--ice);
}
.access-panel {
  position: relative;
  display: flex;
  flex-direction: column;
  min-height: 740px;
  padding: 43px 11%;
  border-left: 1px solid #92a7ba20;
  background: linear-gradient(145deg, #10233845, transparent 45%), #0a1726;
}
.panel-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  color: var(--muted);
  font-size: 10px;
  letter-spacing: 2px;
}
.panel-top svg {
  width: 20px;
  height: 20px;
  color: var(--ice);
}
.access-content {
  width: 100%;
  max-width: 400px;
  margin: auto;
}
.access-eyebrow {
  font:
    10px 'SFMono-Regular',
    Consolas,
    monospace;
  letter-spacing: 3px;
  color: var(--ice);
}
.access-content h2 {
  font-size: 30px;
  font-weight: 500;
  letter-spacing: 1px;
  margin: 16px 0 10px;
}
.access-hint {
  color: var(--muted);
  font-size: 13px;
  margin: 0 0 38px;
}
.field {
  margin-bottom: 23px;
}
.field label {
  display: flex;
  align-items: center;
  font-size: 13px;
  margin-bottom: 10px;
  gap: 8px;
}
.field label > span {
  margin-left: auto;
  font:
    9px 'SFMono-Regular',
    Consolas,
    monospace;
  letter-spacing: 1px;
  color: var(--muted);
}
.field small {
  font-size: 10px;
  color: var(--muted);
}
.field input {
  display: block;
  width: 100%;
  height: 50px;
  padding: 0 15px;
  background: #10233866;
  border: 1px solid #92a7ba40;
  border-radius: 5px;
  color: var(--ink);
  font: 13px inherit;
  transition:
    border-color 0.2s,
    box-shadow 0.2s;
}
.field input::placeholder {
  color: var(--muted);
  font-size: 12px;
}
.field input:focus {
  outline: none;
  border-color: var(--ice);
  box-shadow: 0 0 0 3px #82e7f412;
}
.password-field {
  position: relative;
}
.password-field input {
  padding-right: 50px;
}
.reveal {
  position: absolute;
  right: 2px;
  top: 2px;
  width: 46px;
  height: 46px;
  background: none;
  border: none;
  color: var(--muted);
  cursor: pointer;
  border-radius: 4px;
}
.reveal svg {
  width: 19px;
  height: 19px;
}
.remember {
  display: flex;
  align-items: center;
  gap: 9px;
  color: var(--muted);
  font-size: 12px;
  cursor: pointer;
  width: fit-content;
}
.remember input {
  accent-color: var(--ice);
  width: 15px;
  height: 15px;
  margin: 0;
}
.enter-button {
  width: 100%;
  height: 52px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-top: 28px;
  padding: 0 20px;
  border: 1px solid var(--ice);
  border-radius: 5px;
  background: var(--ice);
  color: var(--deep);
  font-size: 14px;
  font-weight: 600;
  cursor: pointer;
  transition:
    box-shadow 0.2s,
    transform 0.2s;
}
.enter-button > span:last-child {
  font-size: 23px;
  font-weight: 400;
}
.enter-button:hover:not(:disabled) {
  box-shadow: 0 0 28px #82e7f425;
  transform: translateY(-1px);
}
.enter-button:disabled {
  opacity: 0.65;
  cursor: wait;
}
.access-help {
  color: var(--muted);
  font-size: 11px;
  margin: 22px 0 0;
}
.login-error {
  font-size: 12px;
  line-height: 1.6;
  border-left: 2px solid var(--ice);
  padding: 8px 12px;
  background: #102338;
  color: var(--ink);
  margin: 18px 0 -10px;
}
.panel-footer {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  color: var(--muted);
  font:
    9px 'SFMono-Regular',
    Consolas,
    monospace;
  letter-spacing: 1.5px;
  padding-top: 30px;
}
.flare-login button:focus-visible,
.remember input:focus-visible {
  outline: 2px solid var(--ice);
  outline-offset: 4px;
}
.prism {
  animation: arrive 1.4s ease-out both;
}
.beam {
  animation: arrive 2.2s ease-out both;
}
@keyframes arrive {
  from {
    opacity: 0;
    transform: translateY(8px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}
@media (min-width: 1600px) {
  .flare-scene,
  .access-panel {
    min-height: 840px;
  }
  .flare-art {
    inset: 70px -20px 170px;
  }
  .flare-story {
    bottom: 160px;
  }
}
@media (max-width: 1000px) {
  .flare-login {
    grid-template-columns: 1fr 1fr;
  }
  .access-panel {
    padding: 36px 8%;
  }
  .flare-art {
    inset: 80px -150px 170px -90px;
  }
  .scene-footer {
    gap: 10px;
    font-size: 10px;
  }
  .art-caption {
    display: none;
  }
}
@media (max-width: 760px) {
  .flare-login {
    display: block;
    height: 100%;
    overflow-y: auto;
  }
  .flare-scene {
    min-height: 125px;
    height: 125px;
    padding: 28px 7%;
    border-bottom: 1px solid #92a7ba25;
  }
  .flare-brand {
    font-size: 22px;
  }
  .flare-art {
    inset: -160px -70px -210px 35%;
    opacity: 0.6;
  }
  .flare-story,
  .scene-footer {
    display: none;
  }
  .access-panel {
    min-height: calc(100dvh - 125px);
    padding: 30px 7%;
    border: 0;
  }
  .panel-top {
    display: none;
  }
  .access-content {
    margin: 16px auto 45px;
    max-width: 420px;
  }
  .access-content h2 {
    font-size: 27px;
  }
  .access-hint {
    margin-bottom: 28px;
  }
  .panel-footer {
    margin-top: auto;
    max-width: 420px;
    width: 100%;
    align-self: center;
  }
  .access-eyebrow {
    font-size: 9px;
  }
}
@media (prefers-reduced-motion: reduce) {
  .prism,
  .beam {
    animation: none;
  }
  .flare-login * {
    transition: none;
  }
}
</style>
