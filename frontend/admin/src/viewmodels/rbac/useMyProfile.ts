import { computed, ref } from 'vue';
import { useMessage } from 'naive-ui';
import { t } from '@/i18n';
import { notifyError } from '@/api/errors';
import { fetchAdminMe, updateAdminMe, type AdminMe, type ProfileUpdate } from '@/api/admin';
import { useAuthStore } from '@/stores/auth';

export type ProfileForm = {
  display_name: string;
  password: string;
  current_password: string;
  avatar: string;
  phone: string;
  email: string;
};

/**
 * The update body for the changed fields, or the i18n key of the first validation failure.
 * A new password or recovery email must be confirmed with the current password.
 */
export function profileUpdate(
  detail: AdminMe | null,
  form: ProfileForm,
): { body: ProfileUpdate; passwordChanged: boolean } | { invalid: string } {
  const body: ProfileUpdate = { display_name: form.display_name.trim() };
  const pw = form.password.trim();
  const current = form.current_password;
  const prevEm = detail?.email?.trim() ?? '';
  const em = form.email.trim();
  if ((pw || em !== prevEm) && !current) return { invalid: 'profile.currentPasswordRequired' };
  if (pw) body.password = pw;
  if (current) body.current_password = current;
  const prevAv = detail?.avatar?.trim() ?? '';
  const av = form.avatar.trim();
  if (av !== prevAv) body.avatar = av || null;
  const prevPh = detail?.phone?.trim() ?? '';
  const ph = form.phone.trim();
  if (ph !== prevPh) body.phone = ph || null;
  if (em !== prevEm) body.email = em || null;
  if (!body.display_name) return { invalid: 'profile.displayNameHelp' };
  return { body, passwordChanged: !!pw };
}

export function useMyProfile() {
  const message = useMessage();
  const auth = useAuthStore();
  const loading = ref(false);
  const saving = ref(false);
  const detail = ref<AdminMe | null>(null);
  const form = ref<ProfileForm>({
    display_name: '',
    password: '',
    current_password: '',
    avatar: '',
    phone: '',
    email: '',
  });
  const accountKindLabel = computed(() =>
    detail.value?.account_kind === 'employee' ? t('profile.administrator') : '—',
  );
  function applyDetail(m: AdminMe) {
    detail.value = m;
    form.value = {
      display_name: m.name?.trim() ?? '',
      password: '',
      current_password: '',
      avatar: typeof m.avatar === 'string' ? m.avatar : '',
      phone: typeof m.phone === 'string' ? m.phone : '',
      email: typeof m.email === 'string' ? m.email : '',
    };
  }
  async function reload() {
    loading.value = true;
    try {
      applyDetail(await fetchAdminMe());
    } catch (e: unknown) {
      notifyError(e, message.error);
    } finally {
      loading.value = false;
    }
  }
  async function submit() {
    const checked = profileUpdate(detail.value, form.value);
    if ('invalid' in checked) {
      message.warning(t(checked.invalid));
      return;
    }
    saving.value = true;
    try {
      const updated = await updateAdminMe(checked.body);
      applyDetail(updated);
      form.value.password = '';
      if (checked.passwordChanged) {
        auth.logout();
        message.success(t('profile.passwordChanged'));
        window.location.assign('/login');
        return;
      }
      await auth.ensureMe(true);
      message.success(t('common.saved'));
    } catch (e: unknown) {
      notifyError(e, message.error);
    } finally {
      saving.value = false;
    }
  }
  return { auth, loading, saving, detail, form, accountKindLabel, reload, submit };
}
