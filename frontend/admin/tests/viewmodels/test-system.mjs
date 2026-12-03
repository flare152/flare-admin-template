import assert from 'node:assert/strict';
import { test } from 'node:test';
import { effectScope, nextTick } from 'vue';
import { PERMISSIONS } from '../support/load.mjs';
import { setup } from '../support/setup.mjs';

const page = (items) => ({ items, total: items.length, page: 1, page_size: 20 });

test('useNotices: write permission, validation and request body', async () => {
  const { exports, calls, messages } = setup('@/viewmodels/system/useNotices', {
    codes: [PERMISSIONS.ADMIN_NOTICES_WRITE],
    apis: { '@/api/notices': { listNotices: page([]), saveNotice: {} } },
  });
  assert.deepEqual(exports.noticeInput({ ...exports.blankNoticeForm(), title: ' ' }), {
    invalid: 'notice.titleRequired',
  });
  assert.deepEqual(
    exports.noticeInput({ ...exports.blankNoticeForm(), title: 'x', audience: '1, abc' }),
    { invalid: 'notice.audienceInvalid' },
  );
  const vm = exports.useNotices();
  assert.equal(vm.canWrite.value, true);
  vm.edit();
  vm.form.value.title = ' Hello ';
  vm.form.value.audience = '7 8';
  await vm.save();
  const [, input, id] = calls['@/api/notices'].find((c) => c[0] === 'saveNotice');
  assert.equal(id, undefined);
  assert.equal(input.title, 'Hello');
  assert.deepEqual(input.audience, ['7', '8']);
  assert.deepEqual(messages.at(-1), ['success', 'common.saved']);
  const reader = setup('@/viewmodels/system/useNotices', {
    apis: { '@/api/notices': {} },
  }).exports.useNotices();
  assert.equal(reader.canWrite.value, false);
});

test('useNotices: delete asks for a reason and sends it', async () => {
  const { exports, calls, dialogs } = setup('@/viewmodels/system/useNotices', {
    apis: { '@/api/notices': { listNotices: page([]), deleteNotice: null } },
  });
  const vm = exports.useNotices();
  vm.remove({ id: '5', title: 'T' });
  const dialog = dialogs[0];
  assert.equal(await dialog.onPositiveClick(), false, 'an empty reason keeps the dialog open');
  assert.ok(!calls['@/api/notices'].some((c) => c[0] === 'deleteNotice'));
  dialog.content().children[1].props['onUpdate:value'](' why ');
  await dialog.onPositiveClick();
  assert.deepEqual(
    calls['@/api/notices'].find((c) => c[0] === 'deleteNotice'),
    ['deleteNotice', '5', 'why'],
  );
});

test('useOperationLogs: maps a failure to the page error', async () => {
  const { exports } = setup('@/viewmodels/system/useOperationLogs', {
    apis: { '@/api/system': { systemGet: new Error('down') } },
  });
  const vm = exports.useOperationLogs();
  await vm.load();
  assert.equal(vm.error.value, 'failed: down');
  assert.equal(vm.busy.value, false);
});

test('useJobs: permission booleans and an invalid params JSON is not sent', async () => {
  const { exports, calls, messages } = setup('@/viewmodels/system/useJobs', {
    codes: [PERMISSIONS.ADMIN_JOBS_RUN],
    apis: { '@/api/system': { systemGet: page([]), systemSave: {} } },
  });
  const vm = exports.useJobs();
  assert.deepEqual(
    [vm.canCreate.value, vm.canUpdate.value, vm.canRun.value, vm.canDelete.value],
    [false, false, true, false],
  );
  vm.edit();
  vm.params.value = '{';
  await vm.save();
  assert.ok(!calls['@/api/system'].some((c) => c[0] === 'systemSave'));
  assert.equal(messages.at(-1)[0], 'error');
});

test('useFiles: rejects empty and oversized uploads before any request', async () => {
  const { exports, calls, messages } = setup('@/viewmodels/system/useFiles', {
    codes: [PERMISSIONS.ADMIN_FILES_UPLOAD],
    apis: { '@/api/files': {}, '@/api/system': { systemGet: page([]) } },
  });
  assert.equal(exports.uploadSizeValid(0), false);
  assert.equal(exports.uploadSizeValid(exports.MAX_UPLOAD_BYTES), true);
  assert.equal(exports.uploadSizeValid(exports.MAX_UPLOAD_BYTES + 1), false);
  const vm = exports.useFiles();
  assert.equal(vm.canUpload.value, true);
  assert.equal(vm.canDelete.value, false);
  const input = { files: [{ size: 0 }], value: 'picked' };
  await vm.upload(input);
  assert.equal(input.value, '');
  assert.deepEqual(messages.at(-1), ['warning', 'file.sizeInvalid']);
  assert.equal(calls['@/api/files'].length, 0);
});

test('useSettings: domains need a platform account and their own code', async () => {
  const granted = [PERMISSIONS.ADMIN_RBAC_TENANTS_DOMAINS, PERMISSIONS.ADMIN_SETTINGS_UPDATE];
  const platform = setup('@/viewmodels/system/useSettings', {
    codes: granted,
    apis: { '@/api/settings': {}, '@/api/iam': {} },
  }).exports.useSettings();
  assert.equal(platform.canDomains.value, true);
  assert.equal(platform.canUpdate.value, true);
  const tenant = setup('@/viewmodels/system/useSettings', {
    codes: granted,
    auth: { tenantId: '9' },
    apis: { '@/api/settings': {}, '@/api/iam': {} },
  }).exports.useSettings();
  assert.equal(tenant.canDomains.value, false);
});

test('useSettings: saves against the loaded revision in the selected scope', async () => {
  const snapshot = { overrides: { site_name: 'A' }, inherited: {}, effective: {}, revision: 4 };
  const { exports, calls } = setup('@/viewmodels/system/useSettings', {
    apis: {
      '@/api/settings': { fetchSettings: { snapshot }, saveSettings: { snapshot } },
      '@/api/iam': {},
    },
  });
  const vm = exports.useSettings();
  vm.selected.value = '12';
  await vm.load();
  await vm.save();
  assert.deepEqual(calls['@/api/settings'].at(-1), ['saveSettings', '12', { site_name: 'A' }, 4]);
});

test('useDictionaries: filter mapping and editor permission follows the mode', async () => {
  const { exports } = setup('@/viewmodels/system/useDictionaries', {
    codes: [PERMISSIONS.ADMIN_DICTIONARIES_CREATE],
    apis: { '@/api/system': { systemGet: page([]) } },
  });
  assert.deepEqual(exports.dictionaryFilter('all'), {
    category_id: undefined,
    uncategorized: false,
  });
  assert.deepEqual(exports.dictionaryFilter('uncategorized'), {
    category_id: undefined,
    uncategorized: true,
  });
  assert.deepEqual(exports.dictionaryFilter('42'), { category_id: '42', uncategorized: false });
  const vm = exports.useDictionaries();
  assert.equal(vm.canEdit.value, true, 'creating needs the create code');
  vm.editing.value = '3';
  assert.equal(vm.canEdit.value, false, 'editing needs the update code');
  vm.addItem();
  vm.addItem();
  assert.deepEqual(
    vm.form.value.items.map((i) => i.sort_order),
    [0, 1],
  );
});

test('useDictionary: drops a stale answer when the code changes', async () => {
  let resolveFirst;
  const answers = {
    systemGet: (path) =>
      path.endsWith('/a') ? new Promise((r) => (resolveFirst = r)) : [{ label: 'B', value: 'b' }],
  };
  const { exports } = setup('@/viewmodels/system/useDictionary', {
    apis: { '@/api/system': answers },
  });
  const scope = effectScope();
  const { ref } = await import('vue');
  const code = ref('a');
  const vm = scope.run(() => exports.useDictionary(code));
  code.value = 'b';
  await nextTick();
  await new Promise((r) => setTimeout(r));
  resolveFirst([{ label: 'A', value: 'a' }]);
  await new Promise((r) => setTimeout(r));
  assert.deepEqual(vm.options.value, [{ label: 'B', value: 'b' }]);
  assert.equal(vm.labelOf('b'), 'B');
  assert.equal(vm.labelOf('zz'), 'zz');
  scope.stop();
});

test('useAuditReason: trims the reason and keeps the dialog open on failure', async () => {
  const { exports, dialogs, messages } = setup('@/viewmodels/useAuditReason');
  const confirm = exports.useAuditReason();
  const reasons = [];
  confirm('T', 'C', async (reason) => {
    reasons.push(reason);
    throw new Error('nope');
  });
  const content = dialogs[0].content();
  const input = content.children[1];
  input.props['onUpdate:value']('  because  ');
  assert.equal(await dialogs[0].onPositiveClick(), false);
  assert.deepEqual(reasons, ['because']);
  assert.deepEqual(messages.at(-1), ['error', 'failed: nope']);
});
