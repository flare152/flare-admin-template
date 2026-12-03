import { computed, ref } from 'vue';
import { useDialog, useMessage } from 'naive-ui';
import { t } from '@/i18n';
import { errorMessage, notifyError } from '@/api/errors';
import { PERMISSIONS } from '@/api/generated/permissions';
import { downloadFile, uploadFile, type StoredFile } from '@/api/files';
import { systemDelete, systemGet, systemSave, type Page } from '@/api/system';
import { useAuthStore } from '@/stores/auth';
import { saveBlob } from '@/utils/download';

export type { StoredFile };
export const MAX_UPLOAD_BYTES = 10 * 1024 * 1024;
export const uploadSizeValid = (size: number) => size > 0 && size <= MAX_UPLOAD_BYTES;

export function useFiles() {
  const auth = useAuthStore(),
    message = useMessage(),
    dialog = useDialog();
  const rows = ref<StoredFile[]>([]),
    page = ref(1),
    total = ref(0),
    keyword = ref(''),
    loading = ref(false),
    uploading = ref(false),
    progress = ref(0),
    error = ref(''),
    show = ref(false),
    name = ref(''),
    editing = ref(''),
    saving = ref(false),
    downloading = ref('');
  const canUpload = computed(() => auth.can(PERMISSIONS.ADMIN_FILES_UPLOAD)),
    canDownload = computed(() => auth.can(PERMISSIONS.ADMIN_FILES_DOWNLOAD)),
    canUpdate = computed(() => auth.can(PERMISSIONS.ADMIN_FILES_UPDATE)),
    canDelete = computed(() => auth.can(PERMISSIONS.ADMIN_FILES_DELETE));
  async function load() {
    loading.value = true;
    error.value = '';
    try {
      const data = await systemGet<Page<StoredFile>>('/files', {
        page: page.value,
        keyword: keyword.value,
      });
      rows.value = data.items;
      total.value = data.total;
    } catch (e) {
      error.value = errorMessage(e);
    } finally {
      loading.value = false;
    }
  }
  /** Uploads the picked file, then clears the picker so the same file can be picked again. */
  async function upload(input: HTMLInputElement) {
    const file = input.files?.[0];
    if (!file) return;
    if (!uploadSizeValid(file.size)) {
      message.warning(t('file.sizeInvalid'));
      input.value = '';
      return;
    }
    uploading.value = true;
    progress.value = 0;
    try {
      await uploadFile(file, (percent) => (progress.value = percent));
      message.success(t('file.uploaded'));
      page.value = 1;
      await load();
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      uploading.value = false;
      input.value = '';
    }
  }
  async function download(row: StoredFile) {
    downloading.value = row.id;
    try {
      saveBlob(await downloadFile(row.id), row.name);
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      downloading.value = '';
    }
  }
  function rename(row: StoredFile) {
    editing.value = row.id;
    name.value = row.name;
    show.value = true;
  }
  async function save() {
    saving.value = true;
    try {
      await systemSave('/files', { name: name.value }, editing.value);
      show.value = false;
      message.success(t('file.renamed'));
      await load();
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      saving.value = false;
    }
  }
  function remove(row: StoredFile) {
    dialog.warning({
      title: t('file.deleteTitle'),
      content: t('file.deleteConfirmation', { name: row.name }),
      positiveText: t('common.delete'),
      negativeText: t('common.cancel'),
      onPositiveClick: async () => {
        try {
          await systemDelete('/files', row.id);
          message.success(t('file.deleted'));
          await load();
        } catch (e) {
          notifyError(e, message.error);
          return false;
        }
      },
    });
  }
  return {
    rows,
    page,
    total,
    keyword,
    loading,
    uploading,
    progress,
    error,
    show,
    name,
    saving,
    downloading,
    canUpload,
    canDownload,
    canUpdate,
    canDelete,
    load,
    upload,
    download,
    rename,
    save,
    remove,
  };
}
