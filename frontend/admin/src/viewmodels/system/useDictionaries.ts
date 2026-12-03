import { computed, ref, type UnwrapNestedRefs } from 'vue';
import { useDialog, useMessage } from 'naive-ui';
import { localizedText, t } from '@/i18n';
import { errorMessage, notifyError } from '@/api/errors';
import { PERMISSIONS } from '@/api/generated/permissions';
import {
  systemDelete,
  systemGet,
  systemSave,
  type Dictionary,
  type DictionaryCategory,
  type Page,
} from '@/api/system';
import { useAuthStore } from '@/stores/auth';

export type { Dictionary, DictionaryCategory };
export const DICTIONARY_ITEM_LIMIT = 200;

const blank = () => ({
  code: '',
  name: '',
  name_i18n: {} as Record<string, string> | undefined,
  category_id: null as string | null,
  description: '',
  description_i18n: {} as Record<string, string> | undefined,
  is_active: true,
  items: [] as Dictionary['items'],
});

/** List filter for a category choice: `all`, `uncategorized` or a category id. */
export function dictionaryFilter(category: string) {
  return {
    category_id: !['all', 'uncategorized'].includes(category) ? category : undefined,
    uncategorized: category === 'uncategorized',
  };
}

export function useDictionaries() {
  const auth = useAuthStore(),
    message = useMessage(),
    dialog = useDialog();
  const data = ref<Dictionary[]>([]),
    categories = ref<DictionaryCategory[]>([]),
    total = ref(0),
    page = ref(1),
    keyword = ref(''),
    category = ref('all');
  const loading = ref(false),
    saving = ref(false),
    error = ref(''),
    show = ref(false),
    editing = ref('');
  const preview = ref<Dictionary | null>(null),
    previewValue = ref<string | string[] | null>(null),
    previewVersion = ref(0),
    previewShow = ref(false);
  const form = ref(blank());
  const canCreate = computed(() => auth.can(PERMISSIONS.ADMIN_DICTIONARIES_CREATE)),
    canUpdate = computed(() => auth.can(PERMISSIONS.ADMIN_DICTIONARIES_UPDATE)),
    canDelete = computed(() => auth.can(PERMISSIONS.ADMIN_DICTIONARIES_DELETE));
  /** The open editor is writable: update for an existing dictionary, create for a new one. */
  const canEdit = computed(() => (editing.value ? canUpdate.value : canCreate.value));
  const categoryOptions = computed(() =>
    categories.value.map((c) => ({ label: localizedText(c.name, c.name_i18n), value: c.id })),
  );
  const filterOptions = computed(() => [
    { label: t('dictionary.all'), value: 'all' },
    { label: t('dictionary.uncategorized'), value: 'uncategorized' },
    ...categoryOptions.value,
  ]);
  const currentCategory = computed(
    () => filterOptions.value.find((c) => c.value === category.value)?.label || t('dictionary.all'),
  );
  const selectedGroup = computed(() => categories.value.find((c) => c.id === category.value));
  let request = 0;
  async function load() {
    const current = ++request;
    loading.value = true;
    error.value = '';
    try {
      const [result, groups] = await Promise.all([
        systemGet<Page<Dictionary>>('/dictionaries', {
          page: page.value,
          keyword: keyword.value,
          ...dictionaryFilter(category.value),
        }),
        systemGet<DictionaryCategory[]>('/dictionary-categories'),
      ]);
      if (current !== request) return;
      data.value = result.items;
      total.value = result.total;
      categories.value = groups;
      if (page.value > 1 && !result.items.length) {
        page.value--;
        await load();
      }
    } catch (e) {
      if (current === request) error.value = errorMessage(e);
    } finally {
      if (current === request) loading.value = false;
    }
  }
  function filter(value: string) {
    category.value = value;
    page.value = 1;
    preview.value = null;
    void load();
  }
  function search() {
    page.value = 1;
    void load();
  }
  function selectPreview(row: Dictionary) {
    previewShow.value = true;
    preview.value = row;
    previewValue.value = null;
    previewVersion.value++;
  }
  async function edit(row?: Dictionary) {
    editing.value = row?.id || '';
    try {
      form.value = row
        ? { ...blank(), ...(await systemGet<Dictionary>('/dictionaries/' + row.id)) }
        : {
            ...blank(),
            category_id: categoryOptions.value.some((c) => c.value === category.value)
              ? category.value
              : null,
          };
      show.value = true;
    } catch (e) {
      notifyError(e, message.error);
    }
  }
  function addItem() {
    form.value.items.push({
      label: '',
      label_i18n: {},
      value: '',
      sort_order: form.value.items.length,
      is_active: true,
    });
  }
  async function save() {
    saving.value = true;
    try {
      const saved = await systemSave<Dictionary>('/dictionaries', form.value, editing.value);
      show.value = false;
      message.success(t('dictionary.saved'));
      if (preview.value?.id === saved.id) selectPreview(saved);
      await load();
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      saving.value = false;
    }
  }
  function remove(row: Dictionary) {
    dialog.warning({
      title: t('dictionary.deleteTitle'),
      content: t('dictionary.deleteConfirmation', { name: localizedText(row.name, row.name_i18n) }),
      positiveText: t('common.delete'),
      negativeText: t('common.cancel'),
      onPositiveClick: async () => {
        try {
          await systemDelete('/dictionaries', row.id);
          if (preview.value?.id === row.id) preview.value = null;
          await load();
        } catch (e) {
          notifyError(e, message.error);
          return false;
        }
      },
    });
  }
  const categoryShow = ref(false),
    categoryEditing = ref(''),
    categorySaving = ref(false);
  const categoryForm = ref({
    code: '',
    name: '',
    name_i18n: {} as Record<string, string>,
    sort_order: 0,
  });
  function editCategory(row?: DictionaryCategory) {
    categoryEditing.value = row?.id || '';
    categoryForm.value = {
      code: row?.code || '',
      name: row?.name || '',
      name_i18n: row?.name_i18n ?? {},
      sort_order: row?.sort_order || 0,
    };
    categoryShow.value = true;
  }
  async function saveCategory() {
    categorySaving.value = true;
    try {
      await systemSave('/dictionary-categories', categoryForm.value, categoryEditing.value);
      categoryShow.value = false;
      message.success(t('dictionary.categorySaved'));
      await load();
    } catch (e) {
      notifyError(e, message.error);
    } finally {
      categorySaving.value = false;
    }
  }
  function deleteCategory(row: DictionaryCategory) {
    dialog.warning({
      title: t('dictionary.deleteCategoryTitle'),
      content: t('dictionary.deleteCategoryConfirmation', {
        name: localizedText(row.name, row.name_i18n),
      }),
      positiveText: t('common.delete'),
      negativeText: t('common.cancel'),
      onPositiveClick: async () => {
        try {
          await systemDelete('/dictionary-categories', row.id);
          if (category.value === row.id) category.value = 'all';
          await load();
        } catch (e) {
          notifyError(e, message.error);
          return false;
        }
      },
    });
  }
  return {
    data,
    categories,
    total,
    page,
    keyword,
    category,
    loading,
    saving,
    error,
    show,
    editing,
    preview,
    previewValue,
    previewVersion,
    previewShow,
    form,
    canCreate,
    canUpdate,
    canDelete,
    canEdit,
    categoryOptions,
    filterOptions,
    currentCategory,
    selectedGroup,
    categoryShow,
    categoryEditing,
    categorySaving,
    categoryForm,
    load,
    filter,
    search,
    selectPreview,
    edit,
    addItem,
    save,
    remove,
    editCategory,
    saveCategory,
    deleteCategory,
  };
}

/** The page's view model as one reactive object, for the page's own sub-components. */
export type DictionariesModel = UnwrapNestedRefs<ReturnType<typeof useDictionaries>>;
