import assert from 'node:assert/strict';
import { readFile, readdir } from 'node:fs/promises';
import { createServer } from 'vite';
import { fileURLToPath } from 'node:url';
import { parse } from '@vue/compiler-sfc';
import { baseParse } from '@vue/compiler-dom';

const directory = new URL('../src/i18n/locales/', import.meta.url);
const config = JSON.parse(await readFile(new URL('../src/i18n/config.json', import.meta.url)));
const catalogs = {};
const moduleDirectory = new URL('../src/i18n/modules/', import.meta.url);
let moduleEntries = [];
try { moduleEntries = await readdir(moduleDirectory, {withFileTypes:true}); }
catch (error) { if (error.code !== 'ENOENT') throw error; }
for (const tag of Object.keys(config.languages)) {
  catalogs[tag] = JSON.parse(await readFile(new URL(`${tag}.json`, directory)));
  for (const entry of moduleEntries.filter((entry) => entry.isDirectory())) {
    Object.assign(catalogs[tag], JSON.parse(await readFile(new URL(`${entry.name}/${tag}.json`, moduleDirectory))));
  }
}
const zh = catalogs['zh-CN'];
const parameters = (value) => [...value.matchAll(/\{([A-Za-z]\w*)\}/g)].map((m) => m[1]).sort();
for (const [language, catalog] of Object.entries(catalogs)) {
  assert.deepEqual(Object.keys(catalog).sort(), Object.keys(zh).sort(), `${language}: keys must match`);
  for (const key of Object.keys(zh)) {
    assert.match(key, /^[a-z][A-Za-z0-9_-]*(?:\.[A-Za-z][A-Za-z0-9_-]*)+$/);
    assert.ok(!key.startsWith('error.'), 'Backend messages must not be copied into the frontend');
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
const vite = await createServer({ cacheDir: 'node_modules/.cache/i18n-test-vite', server: { middlewareMode: true }, appType: 'custom', ssr: { noExternal: ['naive-ui'] }, resolve: { alias: { 'naive-ui/es/locales/index': fileURLToPath(new URL('../node_modules/naive-ui/es/locales/index.mjs', import.meta.url)) } } });
try {
  const { t, setLocale, locale, localizedDateTime, menuLabel, translateKey, localizedText, permissionLabel } = await vite.ssrLoadModule('/src/i18n/index.ts');
  setLocale('en-US');
  assert.equal(t('common.save'), 'Save');
  assert.equal(t('common.total', { count: 12 }), 'Total: 12');
  assert.equal(t('user.attrsPlaceholder'), 'JSON object, e.g. {"dept":"ops"}');
  assert.equal(menuLabel({ key: 'custom', route_name: 'assets', label: '资产管理' }), 'Assets');
  assert.equal(menuLabel({ key: 'custom', label: '自定义业务' }), '自定义业务');
  assert.equal(translateKey('unknown.key', '客户录入的数据'), '客户录入的数据');
  assert.equal(translateKey('job.handler.system.heartbeat'), 'System heartbeat');
  assert.equal(translateKey('保存'), '保存'); // Never use source text as a lookup key.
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
  const structured = new AppError({code:400,message:'name must contain between 1 and 8 characters.',error:{message_key:'error.validation.length', business_code:'NAME_LENGTH', params:{field:'name',min:'1',max:'8'},request_id:'trace-123'}});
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
  assert.equal(structured.message, 'name must contain between 1 and 8 characters.');
  assert.equal(new AppError({message: 'common.save', error:{message_key:'common.save'}}).message, 'common.save');
  assert.equal(normalizeError({isAxiosError:true,code:'ECONNABORTED'}).message, t('network.timeout'));
  assert.equal(new AppError({code:503}).message, t('common.requestFailedStatus', {p0:503}));
  assert.equal(t('common.save'), '保存');
  console.log(`PASS: ${Object.keys(zh).length} bilingual messages, parameters, locale switching, independent server errors and data boundaries`);
} finally {
  await vite.close();
}
