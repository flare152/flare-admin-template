import assert from 'node:assert/strict';
import { test } from 'node:test';
import { PERMISSIONS } from '../support/load.mjs';
import { setup } from '../support/setup.mjs';

const iam = (answers = {}) => ({ '@/api/iam': answers });

test('useIamRoleBinding: read code opens, manage code saves only the difference', async () => {
  const { exports, calls, auth } = setup('@/viewmodels/rbac/useIamRoleBinding', {
    codes: [PERMISSIONS.ADMIN_RBAC_EMPLOYEES_ASSIGN_ROLES],
    apis: iam({
      listRoles: [{ id: 'r1', name: 'A', code: 'a' }],
      listEmployeeRoles: [{ role_id: 'r1' }],
    }),
  });
  const vm = exports.useIamRoleBinding(() => '7');
  assert.equal(vm.canOpenRolesModal.value, true);
  assert.equal(vm.canSaveRoleBinding.value, false);
  await vm.openRolesModal({ id: 'e1', username: 'u', label: 'U' });
  assert.deepEqual(vm.selectedRoleIds.value, ['r1']);
  vm.selectedRoleIds.value = ['r2'];
  await vm.submitRoleBinding();
  assert.ok(!calls['@/api/iam'].some((c) => c[0] === 'assignEmployeeRole'), 'read-only');
  auth.grant(PERMISSIONS.ADMIN_RBAC_EMPLOYEES_ASSIGN_ROLES_MANAGE);
  await vm.submitRoleBinding();
  const writes = calls['@/api/iam'].filter(
    (c) => /EmployeeRole$/.test(c[0]) && c[0] !== 'listEmployeeRoles',
  );
  assert.deepEqual(writes, [
    ['assignEmployeeRole', 'e1', 'r2', '7'],
    ['removeEmployeeRole', 'e1', 'r1', '7'],
  ]);
});

test('useEmployees: named permissions, tenant picker and password rule', async () => {
  const { exports, calls, messages } = setup('@/viewmodels/rbac/useEmployees', {
    codes: [PERMISSIONS.ADMIN_RBAC_EMPLOYEES_PASSWORD, PERMISSIONS.CATALOG_TENANTS_READ],
    apis: iam({ listEmployees: [], listTenants: [{ name: 'T', code: 't', tenant_id: '3' }] }),
  });
  assert.equal(exports.employeeItemCount(0, 12, 12), 13, 'a full page keeps one more reachable');
  assert.equal(exports.employeeItemCount(24, 5, 12), 29);
  assert.equal(exports.employeeLabel({ display_name: ' ', username: 'u' }), 'u');
  const vm = exports.useEmployees();
  assert.deepEqual(
    [vm.canCreate.value, vm.canUpdate.value, vm.canSetPassword.value, vm.canDelete.value],
    [false, false, true, false],
  );
  await vm.start();
  assert.equal(vm.showTenantPicker.value, true);
  vm.openPwdModal({ id: 'e1', username: 'u', display_name: 'U' });
  vm.pwdForm.value.password = 'short';
  await vm.submitPwdModal();
  assert.deepEqual(messages.at(-1), ['warning', 'user.passwordLength']);
  assert.ok(!calls['@/api/iam'].some((c) => c[0] === 'setEmployeePassword'));
  vm.selectedTenant.value = '3';
  vm.pwdForm.value.password = 'long-enough-password';
  await vm.submitPwdModal();
  assert.deepEqual(
    calls['@/api/iam'].find((c) => c[0] === 'setEmployeePassword'),
    ['setEmployeePassword', 'e1', 'long-enough-password', '3'],
  );
  const tenantStaff = setup('@/viewmodels/rbac/useEmployees', {
    codes: [PERMISSIONS.CATALOG_TENANTS_READ],
    auth: { tenantId: '3' },
    apis: iam({ listEmployees: [] }),
  });
  await tenantStaff.exports.useEmployees().start();
  assert.ok(!tenantStaff.calls['@/api/iam'].some((c) => c[0] === 'listTenants'));
});

test('useRoles: keyword filter and permission booleans', () => {
  const { exports } = setup('@/viewmodels/rbac/useRoles', {
    codes: [PERMISSIONS.ADMIN_RBAC_ROLES_ASSIGN],
    apis: iam(),
  });
  const roles = [
    { name: 'Admin', code: 'admin' },
    { name: 'Viewer', code: 'view' },
  ];
  assert.deepEqual(exports.filterRoles(roles, ' adm ', ''), [roles[0]]);
  assert.deepEqual(exports.filterRoles(roles, '', 'VIEW'), [roles[1]]);
  const vm = exports.useRoles();
  assert.deepEqual(
    [vm.canCreate.value, vm.canUpdate.value, vm.canAssign.value, vm.canDelete.value],
    [false, false, true, false],
  );
});

test('useTenants: page count and owner validation on create', async () => {
  const { exports, calls, messages } = setup('@/viewmodels/rbac/useTenants', {
    codes: [PERMISSIONS.CATALOG_TENANTS_CREATE],
    apis: iam({ listTenants: [] }),
  });
  assert.equal(exports.tenantItemCount(1, exports.TENANT_PAGE_SIZE), exports.TENANT_PAGE_SIZE + 1);
  assert.equal(exports.tenantItemCount(2, 3), exports.TENANT_PAGE_SIZE + 3);
  const vm = exports.useTenants();
  assert.equal(vm.canCreate.value, true);
  assert.equal(vm.canUpdate.value, false);
  vm.edit();
  vm.form.value.username = 'owner';
  vm.form.value.password = 'short';
  await vm.save();
  assert.deepEqual(messages.at(-1), ['warning', 'tenant.adminRequired']);
  assert.ok(!calls['@/api/iam'].some((c) => c[0] === 'createTenant'));
});

test('useMyProfile: sensitive changes need the current password; only changes are sent', () => {
  const { exports } = setup('@/viewmodels/rbac/useMyProfile', { apis: { '@/api/admin': {} } });
  const detail = { email: 'a@x', avatar: null, phone: '1' };
  const form = {
    display_name: ' Me ',
    password: '',
    current_password: '',
    avatar: '',
    phone: '1',
    email: 'a@x',
  };
  assert.deepEqual(exports.profileUpdate(detail, form), {
    body: { display_name: 'Me' },
    passwordChanged: false,
  });
  assert.deepEqual(exports.profileUpdate(detail, { ...form, email: 'b@x' }), {
    invalid: 'profile.currentPasswordRequired',
  });
  assert.deepEqual(
    exports.profileUpdate(detail, { ...form, password: 'new', current_password: 'old' }),
    {
      body: { display_name: 'Me', password: 'new', current_password: 'old' },
      passwordChanged: true,
    },
  );
  assert.deepEqual(exports.profileUpdate(detail, { ...form, display_name: ' ' }), {
    invalid: 'profile.displayNameHelp',
  });
});

test('useProfileTokens: a name is required and the secret is kept once issued', async () => {
  const { exports, calls, messages } = setup('@/viewmodels/rbac/useProfileTokens', {
    apis: { '@/api/admin': { listMyTokens: [], createMyToken: { token: 'secret' } } },
  });
  const vm = exports.useProfileTokens();
  vm.name.value = ' ';
  await vm.create();
  assert.deepEqual(messages.at(-1), ['warning', 'token.nameRequired']);
  vm.name.value = ' ci ';
  await vm.create();
  assert.deepEqual(
    calls['@/api/admin'].find((c) => c[0] === 'createMyToken'),
    ['createMyToken', 'ci', 90],
  );
  assert.equal(vm.issued.value, 'secret');
  assert.equal(vm.name.value, '');
});

test('useProfileMfa: an action clears the inputs and reloads the status', async () => {
  const { exports, calls } = setup('@/viewmodels/rbac/useProfileMfa', {
    apis: {
      '@/api/admin': {
        fetchMfaStatus: { enabled: true },
        verifyMfa: {},
        disableMfa: new Error('bad code'),
      },
    },
  });
  const vm = exports.useProfileMfa();
  vm.code.value = ' 123456 ';
  await vm.verify();
  assert.deepEqual(calls['@/api/admin'][0], ['verifyMfa', '123456']);
  assert.equal(vm.code.value, '');
  assert.deepEqual(vm.status.value, { enabled: true });
  vm.code.value = '1';
  await vm.disable();
  assert.equal(vm.code.value, '1', 'a failed action keeps the inputs');
  assert.equal(vm.busy.value, false);
});

test('useProfileMfa: enrollment sends the chosen app; phone apps get the key in groups of four', async () => {
  const { exports, calls } = setup('@/viewmodels/rbac/useProfileMfa', {
    apis: {
      '@/api/admin': {
        fetchMfaStatus: { enabled: false },
        startMfaEnrollment: {
          provisioning_uri: 'otpauth://totp/a?secret=ABCDEFGHJKLMNPQRSTU&algorithm=SHA1',
          expires_at: 1,
        },
      },
    },
  });
  const vm = exports.useProfileMfa();
  assert.equal(vm.authenticator.value, 'google', 'Google Authenticator is the default app');
  vm.authenticator.value = 'microsoft';
  vm.currentPassword.value = 'pw';
  await vm.enroll();
  assert.deepEqual(calls['@/api/admin'][0], ['startMfaEnrollment', 'pw', 'microsoft']);
  assert.equal(vm.secretKey.value, 'ABCD EFGH JKLM NPQR STU');
});
