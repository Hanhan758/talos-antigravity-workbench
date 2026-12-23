import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { compileFunction } from 'node:vm';

function renderer(name, args) {
  const file = new URL('../native/src/ui/' + name + '.js', import.meta.url);
  return compileFunction(readFileSync(file, 'utf8'), args, { filename: file.pathname });
}

const probe = renderer('probe', ['window', 'document', 'inspectOnly']);
const apply = renderer('apply', ['window', 'document', 'update']);

test('挂载探测保留命名与额度事件，完整快照独立统计翻译数量和公开样例', () => {
  const events = [];
  const labels = ['设置', ...Array(103).fill('用户自定义文字')];
  const window = {
    __agLocalZhStatus: () => ({ applied: true, labels }),
    __agNewChatNames: { collect() { events.push('name'); return { retired: ['expired'] }; } },
    __agContextPanel: { get: () => ({ mounted: true, pageVisible: true }) },
    __agQuotaSummary: { takeRequest(visible) { events.push(visible); return { requested: 'force' }; } }
  };
  let style = { isConnected: true, sheet: { cssRules: [{}] } };
  const document = { getElementById: id => id === 'ag-local-appearance-style' ? style : null };
  assert.deepEqual(probe(window, document, true), { missing: ['appearance', 'extras', 'picker'] });
  assert.deepEqual(events, []);

  const snapshot = probe(window, document, false);
  assert.deepEqual(events, ['name', true]);
  assert.deepEqual(snapshot.naming.retired, ['expired']);
  assert.equal(snapshot.quotaIntent.requested, 'force');
  assert.equal(snapshot.applied, true);
  assert.equal(snapshot.labelCount, 100);
  assert.deepEqual(snapshot.labels, ['设置']);
  assert.equal(snapshot.styleMounted, true);

  for (style of [null, { isConnected: false, sheet: { cssRules: [{}] } }, { isConnected: true, sheet: { cssRules: [] } }]) {
    assert.equal(probe(window, document, false).styleMounted, false);
  }
});

test('已切换的会话忽略旧数据，用户词典完整到达页面，状态仅含面板诊断', () => {
  const calls = [];
  let dictionary;
  const window = {
    __agContextPanel: {
      get: () => ({ id: 'current-id', mounted: true, open: false }),
      update: (...args) => calls.push(args)
    },
    __agLocalZhControl: { updateDict: dict => { dictionary = dict; } },
    __agLocalAppearance: { acceptProfile() {}, setCustomCss() {} }
  };
  const document = { getElementById: () => null, querySelector: () => null };
  const update = {
    id: 'previous-id', data: { state: 'ready', message: '私密正文' }, secondary: {},
    profile: { hint: 'private@example.test' },
    overrides: { dict: JSON.parse('{"__proto__":"有效的翻译","Settings":"设置"}'), css: '', snippets: [] }
  };
  assert.deepEqual(apply(window, document, update), { mounted: false });
  assert.deepEqual(calls, []);
  assert.equal(Object.hasOwn(dictionary, '__proto__'), true);
  assert.equal(dictionary.__proto__, '有效的翻译');

  update.id = 'current-id';
  update.overrides = null;
  const result = apply(window, document, update);
  assert.deepEqual(calls, [['current-id', update.data, update.secondary]]);
  assert.equal(result.state, 'ready');
  assert.equal(result.mounted, true);
  assert.equal(result.chartCount, 0);
  const diagnostic = JSON.stringify(result);
  for (const privateValue of ['私密正文', 'current-id', 'private@example.test']) {
    assert.ok(!diagnostic.includes(privateValue));
  }
});


test('主题诊断分别核对根元素与实际生效的样式规则', () => {
  let attr = 'claude', theme = 'claude', accent = '#b45e40';
  const document = {documentElement: {getAttribute: () => attr}};
  const window = {getComputedStyle: () => ({
    getPropertyValue: key => key === '--aw-rendered-theme' ? theme : accent
  })};
  const detected = () => probe(window, document, false).renderedTheme;
  assert.equal(detected(), 'claude');
  theme = 'codex';
  assert.equal(detected(), null);
  attr = 'codex';
  assert.equal(detected(), 'codex');
  accent = '';
  assert.equal(detected(), null);
  attr = null;
  theme = '';
  assert.equal(detected(), 'google');
});
