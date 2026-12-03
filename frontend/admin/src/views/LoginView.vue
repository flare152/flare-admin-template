<script setup lang="ts">
import { t } from '@/i18n';
import { appConfig } from '@/config';
import { onBeforeUnmount, onMounted } from 'vue';
import LanguageSelect from '@/components/LanguageSelect.vue';
import LoginScene from '@/components/auth/LoginScene.vue';
import { useLogin } from '@/viewmodels/auth/useLogin';
const {
  username,
  password,
  busy,
  visible,
  error,
  captchaSolving,
  options,
  loading,
  mfa,
  factor,
  mfaRemaining,
  siteName,
  loginTitle,
  loginDescription,
  loadOptions,
  submit,
  start,
  stop,
} = useLogin();
onMounted(start);
onBeforeUnmount(stop);
</script>
<template>
  <div class="flare-login">
    <LoginScene :site-name="siteName" />
    <main class="access-panel">
      <div class="panel-top">
        <LanguageSelect />
        <span>{{ siteName || appConfig.name }}</span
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
        <span class="access-eyebrow">{{ siteName || appConfig.name }}</span>
        <h2>
          {{ loginTitle || t('login.title') }}
        </h2>
        <p class="access-hint">
          {{ loginDescription || t('login.settingsLoading') }}
        </p>
        <form @submit.prevent="submit" class="access-form">
          <template v-if="!mfa">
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
          </template>
          <div v-else class="field">
            <label for="flare-factor">{{ t('mfa.code') }}<span>MFA</span></label
            ><input
              id="flare-factor"
              v-model="factor"
              autocomplete="one-time-code"
              maxlength="128"
              :placeholder="t('mfa.codePlaceholder')"
              required
              autofocus
            />
            <p class="captcha-hint">
              {{ t('mfa.loginHelp') }}<span>{{ mfaRemaining }} {{ t('login.seconds') }}</span>
            </p>
          </div>
          <p v-if="captchaSolving" class="captcha-hint">{{ t('login.verifying') }}</p>
          <p v-if="error" role="alert" class="login-error">{{ error }}</p>
          <button
            class="enter-button"
            type="submit"
            :disabled="busy || loading || !options"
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
        <span>{{ appConfig.subtitle }}</span
        ><span>{{ t('login.tagline') }}</span>
      </footer>
    </main>
  </div>
</template>
<style scoped src="@/components/auth/login.css"></style>
