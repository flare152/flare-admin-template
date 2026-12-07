import assert from 'node:assert/strict';
import { test } from 'node:test';
import { ref } from 'vue';
import { setup } from '../support/setup.mjs';

function rowRefresh(mode, fetchOne) {
  const { exports } = setup('@/viewmodels/useRowRefresh', { preferences: { row_refresh: mode } });
  const rows = ref([
    { id: '1', name: 'a' },
    { id: '2', name: 'b' },
  ]);
  const reloads = [];
  const { refreshRow } = exports.useRowRefresh({
    rows,
    reload: async () => reloads.push('reload'),
    fetchOne,
  });
  return { rows, reloads, refreshRow };
}

test('table mode reloads the page', async () => {
  const { rows, reloads, refreshRow } = rowRefresh('table', async (id) => ({ id, name: 'x' }));
  await refreshRow('1');
  assert.deepEqual(reloads, ['reload']);
  assert.equal(rows.value[0].name, 'a');
});

test('row mode replaces the row in place, from a read or from the action result', async () => {
  const { rows, reloads, refreshRow } = rowRefresh('row', async (id) => ({ id, name: 'fresh' }));
  await refreshRow('2');
  await refreshRow('1', { id: '1', name: 'returned' });
  assert.deepEqual(reloads, []);
  assert.deepEqual(
    rows.value.map((r) => r.name),
    ['returned', 'fresh'],
  );
});

test('row mode: a row gone (404) leaves the list; other failures reload', async () => {
  const gone = Object.assign(new Error('gone'), { status: 404 });
  const a = rowRefresh('row', async () => Promise.reject(gone));
  await a.refreshRow('1');
  assert.deepEqual(
    a.rows.value.map((r) => r.id),
    ['2'],
  );
  assert.deepEqual(a.reloads, []);
  const b = rowRefresh('row', async () => Promise.reject(new Error('offline')));
  await b.refreshRow('1');
  assert.deepEqual(b.reloads, ['reload']);
});

test('row mode without a single-row read reloads', async () => {
  const { reloads, refreshRow } = rowRefresh('row', undefined);
  await refreshRow('1');
  assert.deepEqual(reloads, ['reload']);
});
