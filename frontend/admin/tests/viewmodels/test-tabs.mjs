import assert from 'node:assert/strict';
import { test } from 'node:test';
import { load } from '../support/load.mjs';

const tabs = load('@/utils/tabs');
const all = () => true;

test('arrange: home, then pinned in pinned order, then open tabs; hidden routes drop out', () => {
  assert.deepEqual(
    tabs.arrange('overview', ['jobs', 'files'], ['roles', 'files', 'overview', 'users'], all),
    ['overview', 'jobs', 'files', 'roles', 'users'],
  );
  assert.deepEqual(
    tabs.arrange('overview', ['jobs'], ['roles'], (n) => n !== 'jobs'),
    ['overview', 'roles'],
    'a pinned page the viewer lost stays stored but is not shown',
  );
});

test('openTab adds a page once and never duplicates home or a pinned page', () => {
  assert.deepEqual(tabs.openTab(['a'], 'b', 'home', ['p']), ['a', 'b']);
  assert.deepEqual(tabs.openTab(['a'], 'a', 'home', ['p']), ['a']);
  assert.deepEqual(tabs.openTab(['a'], 'home', 'home', ['p']), ['a']);
  assert.deepEqual(tabs.openTab(['a'], 'p', 'home', ['p']), ['a']);
});

test('closeTargets never closes fixed tabs', () => {
  const names = ['home', 'pin', 'a', 'b', 'c'];
  const fixed = (n) => n === 'home' || n === 'pin';
  assert.deepEqual(tabs.closeTargets('self', names, 'b', fixed), ['b']);
  assert.deepEqual(tabs.closeTargets('self', names, 'pin', fixed), []);
  assert.deepEqual(tabs.closeTargets('others', names, 'b', fixed), ['a', 'c']);
  assert.deepEqual(tabs.closeTargets('left', names, 'b', fixed), ['a']);
  assert.deepEqual(tabs.closeTargets('right', names, 'b', fixed), ['c']);
  assert.deepEqual(tabs.closeTargets('all', names, 'b', fixed), ['a', 'b', 'c']);
  assert.deepEqual(tabs.closeTargets('right', names, 'gone', fixed), []);
});

test('nextActive prefers the right neighbour, then the left, then home', () => {
  const names = ['home', 'a', 'b', 'c'];
  assert.equal(tabs.nextActive(names, ['b'], 'b', 'home'), 'c');
  assert.equal(tabs.nextActive(names, ['c'], 'c', 'home'), 'b');
  assert.equal(tabs.nextActive(names, ['a', 'b', 'c'], 'b', 'home'), 'home');
});

test('move drops a tab before an earlier one and after a later one', () => {
  assert.deepEqual(tabs.move(['a', 'b', 'c', 'd'], 'a', 'c'), ['b', 'c', 'a', 'd']);
  assert.deepEqual(tabs.move(['a', 'b', 'c', 'd'], 'd', 'b'), ['a', 'd', 'b', 'c']);
  assert.deepEqual(tabs.move(['a', 'b'], 'x', 'a'), ['a', 'b']);
});
