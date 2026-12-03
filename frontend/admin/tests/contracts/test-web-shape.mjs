// The web layout gate (standard layout.md §3 W1–W3), run by `npm test` and `make check`.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('../../', import.meta.url));
const SRC = path.join(ROOT, 'src');
const CATALOG = path.join(ROOT, '../../contracts/admin/permissions.catalog.json');

function walk(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const file = path.join(dir, entry.name);
    return entry.isDirectory() ? walk(file) : [path.relative(SRC, file).split(path.sep).join('/')];
  });
}
const files = walk(SRC);
const code = files.filter((f) => /\.(ts|vue)$/.test(f));
const read = (f) => readFileSync(path.join(SRC, f), 'utf8');

/** Layers that may import API clients; everything else reaches the server through them. */
const API_LAYERS = /^(api|viewmodels|stores)\//;
// A value import of an API module; `import type` carries no request and is allowed.
const API_IMPORT =
  /^\s*import\s+(?!type\b)[^;]*?from\s+['"](@\/api(?:\/[^'"]*)?|(?:\.\.?\/)+api(?:\/[^'"]*)?)['"]/gm;
/** Generated permission constants: viewmodels and stores decide, the router guards routes. */
const PERMISSION_LAYERS = /^(api|viewmodels|stores|router)\//;
const TRANSPORT = /\bXMLHttpRequest\b|\bfetch\s*\(|from\s+['"]axios['"]/;

export function apiImports(text) {
  return [...text.matchAll(API_IMPORT)].map((m) => m[1]);
}
export function permissionLiterals(text, codes) {
  return [...text.matchAll(/(['"`])([a-z][\w-]*(?::[\w-]+)+)\1/g)]
    .map((m) => m[2])
    .filter((c) => codes.has(c));
}

/** Codes assembled at runtime: a literal under a catalog root that a template or `+` continues. */
// shortcut: misses codes built only from variables or joined arrays; extend if such code appears.
export function permissionFragments(text, roots) {
  return [...text.matchAll(/(['"`])([a-z][\w-]*:[\w:-]*)(?:\$\{|\1\s*\+)/g)]
    .map((m) => m[2])
    .filter((c) => roots.has(c.split(':')[0]));
}

const codes = new Set(JSON.parse(readFileSync(CATALOG, 'utf8')).permissions.map((p) => p.code));
const roots = new Set([...codes].map((c) => c.split(':')[0]));

test('the gate recognises its own samples', () => {
  assert.deepEqual(apiImports("import { a } from '@/api/admin';"), ['@/api/admin']);
  assert.deepEqual(apiImports("import {\n  a,\n  b,\n} from '../api/system';"), ['../api/system']);
  assert.deepEqual(apiImports("import type { A } from '@/api/admin';"), []);
  assert.deepEqual(apiImports("import { t } from '@/i18n';"), []);
  const sample = new Set(['admin:jobs:run']);
  assert.deepEqual(permissionLiterals("auth.can('admin:jobs:run')", sample), ['admin:jobs:run']);
  assert.deepEqual(permissionLiterals("key: 'admin:system'", sample), []);
  const sampleRoots = new Set(['admin']);
  assert.deepEqual(permissionFragments('can(`admin:jobs:${action}`)', sampleRoots), [
    'admin:jobs:',
  ]);
  assert.deepEqual(permissionFragments("can('admin:' + area)", sampleRoots), ['admin:']);
  assert.deepEqual(permissionFragments("key: 'admin:system'", sampleRoots), []);
  assert.deepEqual(permissionFragments('`other:${x}`', sampleRoots), []);
  assert.ok(TRANSPORT.test('new XMLHttpRequest()') && TRANSPORT.test("import a from 'axios'"));
  assert.ok(!TRANSPORT.test('fetchAdminMe()'));
});

test('W1: only viewmodels and stores import API clients; clients live only in src/api', () => {
  assert.ok(
    !existsSync(path.join(SRC, 'modules')),
    'src/modules is retired; clients go to src/api',
  );
  const misplaced = files.filter((f) => !f.startsWith('api/') && /(^|\/)api\//.test(f));
  assert.deepEqual(misplaced, [], 'API clients outside src/api');
  const offenders = code.flatMap((f) => {
    if (API_LAYERS.test(f)) return [];
    return apiImports(read(f))
      .filter((m) => !(m === '@/api/generated/permissions' && PERMISSION_LAYERS.test(f)))
      .map((m) => `${f}: ${m}`);
  });
  assert.deepEqual(offenders, [], 'value imports of @/api outside viewmodels and stores');
  const transport = code.filter((f) => !f.startsWith('api/') && TRANSPORT.test(read(f)));
  assert.deepEqual(transport, [], 'HTTP transport outside the src/api http instance');
});

test('W2: src/views holds only *View.vue pages', () => {
  const stray = files.filter((f) => f.startsWith('views/') && !/View\.vue$/.test(f));
  assert.deepEqual(stray, [], 'page parts and styles go to components/<area>/');
});

test('W3: permission codes come from generated constants and are checked through can()', () => {
  const literals = code
    .filter((f) => !f.startsWith('api/generated/'))
    .flatMap((f) =>
      [...permissionLiterals(read(f), codes), ...permissionFragments(read(f), roots)].map(
        (c) => `${f}: ${c}`,
      ),
    );
  assert.deepEqual(literals, [], 'permission code literals; use PERMISSIONS from api/generated');
  const constants = code.filter(
    (f) =>
      !PERMISSION_LAYERS.test(f) && /\bPERMISSIONS\b|api\/generated\/permissions/.test(read(f)),
  );
  assert.deepEqual(constants, [], 'views/components expose named booleans from a viewmodel');
  const checks = code.filter(
    (f) => f !== 'stores/auth.ts' && /\bpermissionCodes\b|\bhasButton\b|\bv-perm/.test(read(f)),
  );
  assert.deepEqual(checks, [], 'permission checks go only through stores/auth can()');
  const calls = code.filter((f) => /^(views|components)\//.test(f) && /\bcan\(/.test(read(f)));
  assert.deepEqual(calls, [], 'views/components call no can(); their viewmodel does');
});

test('W3: the generated constants match the catalog', () => {
  const generated = read('api/generated/permissions.ts');
  for (const c of codes) assert.ok(generated.includes(`'${c}'`), `missing constant for ${c}`);
});
