// Loads a production TypeScript module from src/ with controlled dependencies: `fakes` maps an
// import specifier (`@/api/admin`, `naive-ui`, ...) to a stand-in; other `@/` and relative
// imports load the real source the same way, and packages come from node_modules.
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
import { reactive, ref } from 'vue';

const SRC = fileURLToPath(new URL('../../src/', import.meta.url));
const nodeRequire = createRequire(import.meta.url);

function compile(file) {
  const out = ts.transpileModule(readFileSync(file, 'utf8'), {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS },
    fileName: file,
  });
  return out.outputText;
}

/** `spec` from src-relative `file` as an `@/` id (`./x` in viewmodels/rbac → `@/viewmodels/rbac/x`). */
function canonical(spec, file) {
  if (spec.startsWith('.')) {
    const target = path.resolve(path.dirname(file), spec);
    return '@/' + path.relative(SRC, target).split(path.sep).join('/');
  }
  return spec;
}

export function load(id, fakes = {}, cache = new Map()) {
  if (id in fakes) return fakes[id];
  if (!id.startsWith('@/')) return nodeRequire(id);
  if (cache.has(id)) return cache.get(id);
  const file = path.join(SRC, id.slice(2) + (id.endsWith('.ts') ? '' : '.ts'));
  const module = { exports: {} };
  cache.set(id, module.exports);
  const require = (spec) => load(canonical(spec, file), fakes, cache);
  new Function('exports', 'require', 'module', compile(file))(module.exports, require, module);
  cache.set(id, module.exports);
  return module.exports;
}

export const PERMISSIONS = load('@/api/generated/permissions').PERMISSIONS;

/** i18n stand-in: `t` returns the key, with parameters as JSON when given. */
export const i18n = {
  t: (key, params) => (params ? `${key} ${JSON.stringify(params)}` : key),
  localizedText: (text, translations) => translations?.['en-US'] ?? text,
  permissionLabel: (code, fallback) => fallback,
  locale: ref('en-US'),
};

/** Records naive-ui feedback; `dialogs` keeps each dialog's options so tests can confirm it. */
export function naive() {
  const messages = [],
    dialogs = [];
  const note = (type) => (text) => messages.push([type, text]);
  return {
    messages,
    dialogs,
    module: {
      useMessage: () => ({
        success: note('success'),
        error: note('error'),
        warning: note('warning'),
        info: note('info'),
      }),
      useDialog: () => ({ warning: (options) => dialogs.push(options) }),
      NInput: {},
    },
  };
}

/** A reactive auth store granting `codes`. */
export function authStore(codes = [], fields = {}) {
  const granted = reactive(new Set(codes));
  return reactive({
    tenantId: '',
    appMode: 'multi',
    meId: '1',
    meName: 'Me',
    isAuthenticated: true,
    calls: [],
    can: (code) => granted.has(code),
    grant: (code) => granted.add(code),
    ensureMe() {
      this.calls.push('ensureMe');
    },
    ensureSession(force) {
      this.calls.push(['ensureSession', force]);
    },
    logout() {
      this.calls.push('logout');
    },
    applySession(session) {
      this.calls.push(['applySession', session]);
    },
    ...fields,
  });
}

/** A fake API module: each listed function records its arguments and answers `answers[name]`. */
export function api(answers = {}) {
  const calls = [];
  const module = new Proxy(
    {},
    {
      get: (_, name) => {
        if (name === '__esModule') return false;
        return (...args) => {
          calls.push([name, ...args]);
          const answer = answers[name];
          if (answer instanceof Error) return Promise.reject(answer);
          return Promise.resolve(typeof answer === 'function' ? answer(...args) : answer);
        };
      },
    },
  );
  return { calls, module };
}

/** The errors module with a predictable message per error. */
export const errors = {
  normalizeError: (e) => e,
  errorMessage: (e) => `failed: ${e.message}`,
  notifyError: (e, notify) => notify(`failed: ${e.message}`),
};
