import assert from 'node:assert/strict';
import { readFile, readdir } from 'node:fs/promises';
import { createServer } from 'vite';
import { fileURLToPath } from 'node:url';
import { parse } from '@vue/compiler-sfc';
import { baseParse } from '@vue/compiler-dom';

const directory = new URL('../src/i18n/locales/', import.meta.url);
const catalogs = Object.fromEntries(await Promise.all(
  (await readdir(directory)).filter((name) => name.endsWith('.json')).map(async (name) => [
    name.slice(0, -5), JSON.parse(await readFile(new URL(name, directory))),
  ]),
));
const zh = catalogs['zh-CN'];
const parameters = (value) => [...value.matchAll(/\{([A-Za-z]\w*)\}/g)].map((m) => m[1]).sort();
for (const [language, catalog] of Object.entries(catalogs)) {
  assert.deepEqual(Object.keys(catalog).sort(), Object.keys(zh).sort(), `${language}: keys must match`);
  for (const key of Object.keys(zh)) {
    assert.ok(catalog[key].trim(), `${language}: empty translation: ${key}`);
    assert.deepEqual(parameters(catalog[key]), parameters(zh[key]), `${language}: parameter mismatch: ${key}`);
  }
}
async function checkTemplates(directory) {
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    const file = new URL(entry.name + (entry.isDirectory() ? '/' : ''), directory);
    if (entry.isDirectory()) { await checkTemplates(file); continue; }
    if (!entry.name.endsWith('.vue')) continue;
    const template = parse(await readFile(file, 'utf8')).descriptor.template;
    if (!template) continue;
    function visit(node) {
      if (node.type === 2) assert.ok(!/[\u4e00-\u9fff]/.test(node.content), `Untranslated text in ${file.pathname}: ${node.content}`);
      for (const prop of node.props ?? []) {
        if (prop.type === 6 && prop.value) assert.ok(!/[\u4e00-\u9fff]/.test(prop.value.content), `Untranslated attribute in ${file.pathname}`);
      }
      for (const child of node.children ?? []) visit(child);
    }
    visit(baseParse(template.content));
  }
}
await checkTemplates(new URL('../src/', import.meta.url));
const serverErrors = JSON.parse(await readFile(new URL('../../../resources/i18n/errors.json', import.meta.url)));
for (const entry of serverErrors) {
  assert.equal(zh[entry.key], entry['zh-CN'], `Server/client mismatch: ${entry.key}`);
  assert.equal(catalogs['en-US'][entry.key], entry['en-US'], `Server/client mismatch: ${entry.key}`);
}
const registeredErrors = new Set(serverErrors.map((entry) => entry.key));
async function checkFaultKeys(directory) {
  for (const entry of await readdir(directory, {withFileTypes:true})) {
    const file = new URL(entry.name + (entry.isDirectory() ? '/' : ''), directory);
    if (entry.isDirectory()) { await checkFaultKeys(file); continue; }
    if (!/\.(rs|tpl)$/.test(entry.name)) continue;
    const source = await readFile(file, 'utf8');
    for (const match of source.matchAll(/Fault::(?:validation\(\s*|new\(\s*FaultKind::\w+,\s*)"([^"]+)"/g)) {
      assert.ok(registeredErrors.has(match[1]), `Unregistered error key ${match[1]} in ${file.pathname}`);
    }
  }
}
await checkFaultKeys(new URL('../../../crates/', import.meta.url));
await checkFaultKeys(new URL('../../../src/', import.meta.url));
const vite = await createServer({ cacheDir: 'node_modules/.cache/i18n-test-vite', server: { middlewareMode: true }, appType: 'custom', ssr: { noExternal: ['naive-ui'] }, resolve: { alias: { 'naive-ui': fileURLToPath(new URL('../node_modules/naive-ui/es/locales/index.mjs', import.meta.url)) } } });
try {
  const { t, setLocale, locale, localizedDateTime, menuLabel, systemText, localizedText, permissionLabel } = await vite.ssrLoadModule('/src/i18n/index.ts');
  setLocale('en-US');
  assert.equal(t('保存'), 'Save');
  assert.equal(t('common.total', { count: 12 }), 'Total: 12');
  assert.equal(t('JSON 对象，如 {"dept":"ops"}'), 'JSON object, e.g. {"dept":"ops"}');
  assert.equal(menuLabel({ key: 'custom', route_name: 'assets', label: '资产管理' }), 'Assets');
  assert.equal(menuLabel({ key: 'custom', label: '自定义业务' }), '自定义业务');
  assert.equal(systemText('客户录入的数据'), '客户录入的数据');
  assert.equal(systemText('记录已变更，请重新加载后编辑'), 'This record has changed. Reload it before editing.');
  assert.equal(localizedText('启用', { 'en-US': 'Enabled' }), 'Enabled');
  assert.equal(localizedText('默认文本', { 'ja-JP': '日本語' }), '默认文本');
  assert.equal(permissionLabel('admin:assets', '资产管理'), 'Assets');
  setLocale('invalid');
  assert.equal(locale.value, 'en-US');
  const date = new Date('2026-09-09T00:00:00Z');
  assert.equal(localizedDateTime(date), new Intl.DateTimeFormat('en-US', {
    year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false,
  }).format(date));
  // Compile every message: catch reserved syntax and invalid interpolation early.
  for (const language of Object.keys(catalogs)) {
    setLocale(language);
    for (const key of Object.keys(zh)) {
      const params = Object.fromEntries(parameters(zh[key]).map((name) => [name, 'test']));
      const expected = catalogs[language][key].replace(/\{([A-Za-z]\w*)\}/g, (_, name) => params[name]);
      assert.equal(t(key, params), expected, `${language}: ${key}`);
    }
  }
  const { AppError, normalizeError, errorMessage, notifyError } = await vite.ssrLoadModule('/src/api/errors.ts');
  const structured = new AppError({code:400,error:{message_key:'error.validation.length', business_code:'NAME_LENGTH', params:{field:'name',min:'1',max:'8'},request_id:'trace-123'}});
  setLocale('en-US');
  assert.equal(structured.message, 'name must contain between 1 and 8 characters.');
  assert.equal(structured.businessCode, 'NAME_LENGTH');
  assert.equal(structured.requestId, 'trace-123');
  assert.equal(normalizeError(structured), structured);
  assert.equal(errorMessage({__CANCEL__:true}), '');
  const notifications = [];
  notifyError({__CANCEL__:true}, (text) => notifications.push(text));
  notifyError(structured, (text) => notifications.push(text));
  assert.deepEqual(notifications, [structured.message]);
  assert.match(normalizeError({isAxiosError:true,code:'ECONNABORTED'}).message, /timed out/);
  setLocale('zh-CN');
  assert.equal(structured.message, 'name长度须在 1 到 8 个字符之间');
  assert.equal(t('保存'), '保存');
  console.log(`PASS: ${Object.keys(zh).length} bilingual messages, parameters, locale switching, dates and data boundaries`);
} finally {
  await vite.close();
}
