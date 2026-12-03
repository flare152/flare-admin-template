import { computed, ref, watchEffect } from 'vue';
import { localizedText, t } from '@/i18n';
import { errorMessage } from '@/api/errors';
import {
  completeMfaLogin,
  login,
  loginOptions,
  type LoginOptions,
  type MfaChallenge,
} from '@/api/admin';
import { solveCaptcha } from '@/api/humanVerification';
import { useAuthStore } from '@/stores/auth';
import { replaceAfterLogin, resolvePostLoginNavigation } from '@/router';

/** Password sign-in with an optional captcha proof and an MFA second step. */
export function useLogin() {
  const auth = useAuthStore();
  const username = ref(''),
    password = ref(''),
    busy = ref(false),
    visible = ref(false),
    error = ref(''),
    captchaSolving = ref(false),
    options = ref<LoginOptions>(),
    loading = ref(true);
  /** Second step after a password accepted for an MFA-enabled account. */
  const mfa = ref<MfaChallenge>(),
    factor = ref(''),
    mfaRemaining = ref(0);
  let mfaDeadline = 0,
    timer: ReturnType<typeof setInterval> | undefined;
  const setting = (key: 'site_name' | 'login_title' | 'login_description') =>
    localizedText(options.value?.settings[key] || '', options.value?.settings[`${key}_i18n`]);
  const siteName = computed(() => setting('site_name')),
    loginTitle = computed(() => setting('login_title')),
    loginDescription = computed(() => setting('login_description'));
  watchEffect(() => {
    if (options.value)
      document.title = localizedText(
        options.value.settings.site_name,
        options.value.settings.site_name_i18n,
      );
  });
  function clearMfa() {
    mfa.value = undefined;
    factor.value = '';
    mfaRemaining.value = 0;
  }
  async function loadOptions() {
    loading.value = true;
    options.value = undefined;
    try {
      options.value = await loginOptions();
    } catch (e) {
      error.value = errorMessage(e);
    } finally {
      loading.value = false;
    }
  }
  async function submit() {
    if (busy.value || !options.value || loading.value) return;
    error.value = '';
    const second = mfa.value;
    if (second ? !factor.value.trim() : !username.value.trim() || !password.value) {
      error.value = second ? t('mfa.codeRequired') : t('login.credentialsRequired');
      return;
    }
    busy.value = true;
    try {
      let out;
      if (second) out = await completeMfaLogin(second, factor.value.trim());
      else {
        captchaSolving.value = options.value.captcha.required;
        let token: string | undefined;
        try {
          token = await solveCaptcha(options.value.captcha);
        } catch {
          error.value = t('login.verificationUnavailable');
          return;
        } finally {
          captchaSolving.value = false;
        }
        out = await login(username.value.trim(), password.value, token);
      }
      if (out.status === 'mfa_required') {
        mfa.value = out;
        mfaDeadline = Date.now() + out.expires_in * 1000;
        mfaRemaining.value = out.expires_in;
        return;
      }
      password.value = '';
      clearMfa();
      auth.applySession(out);
      await replaceAfterLogin(resolvePostLoginNavigation());
    } catch (e) {
      error.value = errorMessage(e);
      factor.value = '';
      if (!second) await loadOptions();
    } finally {
      busy.value = false;
    }
  }
  /** Loads the sign-in options and counts down an open MFA challenge. */
  function start() {
    void loadOptions();
    timer = setInterval(() => {
      if (!mfa.value) return;
      mfaRemaining.value = Math.max(0, Math.ceil((mfaDeadline - Date.now()) / 1000));
      if (!mfaRemaining.value && !busy.value) {
        clearMfa();
        error.value = t('mfa.challengeExpired');
      }
    }, 1000);
  }
  const stop = () => clearInterval(timer);
  return {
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
  };
}
