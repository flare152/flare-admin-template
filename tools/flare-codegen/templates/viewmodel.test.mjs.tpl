import assert from 'node:assert/strict';
import { test } from 'node:test';
import { PERMISSIONS } from '../support/load.mjs';
import { setup } from '../support/setup.mjs';

test('use@@Resources@@: permission booleans, validation before saving, then save and reload', async () => {
  const { exports, calls, messages } = setup('@/viewmodels/@@name@@/use@@Resources@@', {
    codes: [PERMISSIONS.@@CONST@@_UPDATE],
    apis: { '@/api/@@name@@': { list@@Entity@@: { items: [], total: 0 } } },
  });
  assert.equal(exports.@@camel@@Invalid({ code: ' ', name: 'N' }), 'record.required');
  assert.equal(exports.@@camel@@Invalid({ code: 'A', name: 'N' }), null);
  const vm = exports.use@@Resources@@();
  assert.deepEqual([vm.canCreate.value, vm.canUpdate.value, vm.canDelete.value], [false, true, false]);
  vm.edit();
  await vm.save();
  assert.deepEqual(messages.at(-1), ['warning', 'record.required']);
  const api = calls['@/api/@@name@@'];
  assert.ok(!api.some((c) => c[0] === 'save@@Entity@@'));
  vm.form.value.code = 'A';
  vm.form.value.name = 'N';
  await vm.save();
  assert.ok(api.some((c) => c[0] === 'save@@Entity@@'));
  assert.deepEqual(api.at(-1), ['list@@Entity@@', 1, '']);
  assert.deepEqual(messages.at(-1), ['success', 'common.savedSuccess']);
  assert.equal(vm.show.value, false);
});
