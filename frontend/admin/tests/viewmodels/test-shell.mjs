import assert from 'node:assert/strict';
import { test } from 'node:test';
import { PERMISSIONS } from '../support/load.mjs';
import { setup } from '../support/setup.mjs';

test('useOverview: quick links follow can() and the tenant; notice level maps to alerts', () => {
  const { exports } = setup('@/viewmodels/home/useOverview', {
    codes: [PERMISSIONS.ADMIN_LOGS, PERMISSIONS.ADMIN_FILES],
    apis: { '@/api/admin': {} },
  });
  const names = exports.useOverview().links.value.map((n) => n.route_name);
  assert.deepEqual(names, ['operation-logs'], 'files is tenant-only');
  assert.equal(exports.noticeAlertType('critical'), 'error');
  assert.equal(exports.noticeAlertType('warning'), 'warning');
  assert.equal(exports.noticeAlertType('info'), 'info');
});

test('useSignOut: the local session ends even when the server call fails', async () => {
  const replaced = [];
  const { exports, auth, messages } = setup('@/viewmodels/layout/useSignOut', {
    apis: { '@/api/admin': { revokeSession: new Error('offline') } },
    fakes: { 'vue-router': { useRouter: () => ({ replace: async (to) => replaced.push(to) }) } },
  });
  await exports.useSignOut()();
  assert.deepEqual(messages, [['warning', 'auth.localSignOut']]);
  assert.deepEqual(auth.calls, ['logout']);
  assert.deepEqual(replaced, ['/login']);
});

test('useAssets: permission booleans and validation before saving', async () => {
  const { exports, calls, messages } = setup('@/viewmodels/examples/useAssets', {
    codes: [PERMISSIONS.ADMIN_ASSETS_UPDATE],
    apis: { '@/api/asset': { listAsset: { items: [], total: 0 } } },
  });
  const base = { code: 'A', name: 'N', quantity: 1 };
  assert.equal(exports.assetInvalid({ ...base, code: ' ' }, 'enabled'), 'asset.required');
  assert.equal(exports.assetInvalid({ ...base, quantity: -1 }, 'enabled'), 'asset.quantityInvalid');
  assert.equal(exports.assetInvalid(base, null), 'asset.statusInvalid');
  assert.equal(exports.assetInvalid(base, 'disabled'), null);
  const vm = exports.useAssets();
  assert.deepEqual(
    [vm.canCreate.value, vm.canUpdate.value, vm.canDelete.value],
    [false, true, false],
  );
  vm.edit();
  await vm.save();
  assert.deepEqual(messages.at(-1), ['warning', 'asset.required']);
  assert.ok(!calls['@/api/asset'].some((c) => c[0] === 'saveAsset'));
});

test('useLogin: MFA challenge, then session and navigation', async () => {
  const navigated = [];
  const options = {
    captcha: { required: false },
    settings: { site_name: 'Site', login_title: '', login_description: '' },
  };
  globalThis.document ??= { title: '' };
  const { exports, calls, auth } = setup('@/viewmodels/auth/useLogin', {
    apis: {
      '@/api/admin': {
        loginOptions: options,
        login: { status: 'mfa_required', challenge: 'c', csrf_token: 'n', expires_in: 60 },
        completeMfaLogin: { status: 'authenticated', me: {} },
      },
      '@/api/humanVerification': { solveCaptcha: undefined },
    },
    fakes: {
      '@/router': {
        replaceAfterLogin: async (to) => navigated.push(to),
        resolvePostLoginNavigation: () => '/next',
      },
    },
  });
  const vm = exports.useLogin();
  vm.start();
  vm.stop();
  await new Promise((r) => setTimeout(r));
  assert.equal(vm.siteName.value, 'Site');
  await vm.submit();
  assert.equal(vm.error.value, 'login.credentialsRequired');
  vm.username.value = ' u ';
  vm.password.value = 'p';
  await vm.submit();
  assert.deepEqual(
    calls['@/api/admin'].find((c) => c[0] === 'login'),
    ['login', 'u', 'p', undefined],
  );
  assert.equal(vm.mfaRemaining.value, 60);
  vm.factor.value = ' 123 ';
  await vm.submit();
  assert.equal(calls['@/api/admin'].at(-1)[2], '123');
  assert.equal(vm.mfa.value, undefined);
  assert.equal(vm.password.value, '');
  assert.equal(auth.calls[0][0], 'applySession');
  assert.deepEqual(navigated, ['/next']);
});
