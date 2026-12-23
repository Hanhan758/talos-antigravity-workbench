import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import vm from 'node:vm';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const repoRoot = path.resolve(import.meta.dirname, '..');
const srcDir = path.join(repoRoot, 'src');

const { loadI18nDict, loadI18nOverrides, loadCustomCss } = require(path.join(srcDir, 'user-overrides.cjs'));
const { deriveSessionStatus, isCancelText, extractStepStartMs } = require(path.join(srcDir, 'metrics.cjs'));

function encodeVarint(n) {
  const out = [];
  let v = n;
  while (v >= 0x80) {
    out.push((v & 0x7f) | 0x80);
    v = Math.floor(v / 128);
  }
  out.push(v);
  return Buffer.from(out);
}

function encodeMetadataTimestamp(sec) {
  const inner = Buffer.concat([encodeVarint((1 << 3) | 0), encodeVarint(sec)]);
  return Buffer.concat([encodeVarint((1 << 3) | 2), encodeVarint(inner.length), inner]);
}

test('user-overrides loads valid i18n overrides and custom.css while rejecting symlinks & malformed JSON', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'agw-user-ov-'));
  try {
    const userDir = path.join(tmp, 'user');
    fs.mkdirSync(userDir, { recursive: true });
    fs.writeFileSync(path.join(userDir, 'i18n.override.json'), JSON.stringify({
      Settings: '我的设置',
      InvalidNum: 123,
      CustomTerm: '自定义词条'
    }));
    fs.writeFileSync(path.join(userDir, 'custom.css'), '.custom { color: red; }');

    const ov = loadI18nOverrides(userDir);
    assert.equal(ov.Settings, '我的设置');
    assert.equal(ov.CustomTerm, '自定义词条');
    assert.equal(ov.InvalidNum, undefined);

    const merged = loadI18nDict(path.join(srcDir, 'i18n.json'), userDir);
    assert.equal(merged.Settings, '我的设置');
    assert.equal(merged.CustomTerm, '自定义词条');
    assert.equal(merged['New Conversation'], '新建对话');
    assert.equal(loadCustomCss(userDir), '.custom { color: red; }');

    // Malformed JSON falls back cleanly
    fs.writeFileSync(path.join(userDir, 'i18n.override.json'), '{bad json');
    assert.deepEqual(loadI18nOverrides(userDir), {});

    // Symlink must be rejected
    const targetFile = path.join(tmp, 'real.css');
    fs.writeFileSync(targetFile, 'body {}');
    fs.unlinkSync(path.join(userDir, 'custom.css'));
    try {
      fs.symlinkSync(targetFile, path.join(userDir, 'custom.css'));
      assert.equal(loadCustomCss(userDir), '');
    } catch (error) {
      if (process.platform !== 'win32' || error.code !== 'EPERM') throw error;
      // 普通 Windows 账户可创建目录 junction，读取器同样必须拒绝沿链接读取外部 CSS。
      const targetDir = path.join(tmp, 'external');
      const junction = path.join(tmp, 'linked-user');
      fs.mkdirSync(targetDir);
      fs.writeFileSync(path.join(targetDir, 'custom.css'), 'body {}');
      fs.symlinkSync(targetDir, junction, 'junction');
      assert.equal(loadCustomCss(junction), '');
    }
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test('deriveSessionStatus accurately distinguishes ready, running, compacting, waiting, error, and user cancel', () => {
  const nowSec = 1_795_445_000;
  const nowMs = nowSec * 1000;

  assert.deepEqual(deriveSessionStatus({ activeSteps: [], latestNonUserStep: null, nowMs }), {
    state: 'ready', kind: 'idle', elapsedSec: 0
  });

  // Running < 60s
  const recentMeta = encodeMetadataTimestamp(nowSec - 12);
  assert.equal(extractStepStartMs(recentMeta), (nowSec - 12) * 1000);
  assert.deepEqual(
    deriveSessionStatus({ activeSteps: [{ idx: 5, step_type: 15, status: 2, metadata: recentMeta }], nowMs }),
    { state: 'running', kind: 'active', elapsedSec: 12 }
  );

  // Compacting step (step_type 23)
  assert.deepEqual(
    deriveSessionStatus({ activeSteps: [{ idx: 6, step_type: 23, status: 2, metadata: recentMeta }], nowMs }),
    { state: 'running', kind: 'compacting', elapsedSec: 12 }
  );

  // Waiting >= 60s
  const oldMeta = encodeMetadataTimestamp(nowSec - 75);
  assert.deepEqual(
    deriveSessionStatus({ activeSteps: [{ idx: 7, step_type: 15, status: 2, metadata: oldMeta }], nowMs }),
    { state: 'waiting', kind: 'slow', elapsedSec: 75 }
  );

  // Real terminal error
  assert.deepEqual(
    deriveSessionStatus({ activeSteps: [], latestNonUserStep: { idx: 8, step_type: 17, status: 4, error_details: 'Rate limit exceeded' }, nowMs }),
    { state: 'error', kind: 'step_error', elapsedSec: 0 }
  );

  // User cancel stays ready
  assert.equal(isCancelText('Request cancelled by user'), true);
  assert.deepEqual(
    deriveSessionStatus({ activeSteps: [], latestNonUserStep: { idx: 9, step_type: 17, status: 4, error_details: 'Stopped by user' }, nowMs }),
    { state: 'ready', kind: 'idle', elapsedSec: 0 }
  );
});

test('localization translates dynamic quota exhausted & AI Credits banners while preserving model names', () => {
  const dict = JSON.parse(fs.readFileSync(path.join(srcDir, 'i18n.json'), 'utf8'));
  const raw = fs.readFileSync(path.join(srcDir, 'localization.js'), 'utf8');
  const fnMatch = raw.match(/const RE_QUOTA_RESET_SWITCH =[\s\S]*?function translateQuotaBannerZh\(trimmed\) \{[\s\S]*?\n    \}/);
  assert.ok(fnMatch, 'translateQuotaBannerZh helper must exist in localization.js');

  const translateQuotaBannerZh = vm.runInNewContext(`(() => {\n${fnMatch[0]}\nreturn translateQuotaBannerZh;\n})()`);

  assert.equal(
    translateQuotaBannerZh('Your quota for Gemini 4 Neon (High) will reset on Nov 24, 3:00 PM. Switch to another available model to continue.'),
    'Gemini 4 Neon (High) 的配额将于 Nov 24, 3:00 PM 重置。请切换至其他可用模型继续。'
  );
  assert.equal(
    translateQuotaBannerZh('Your quota for this model has been reached. Switch to another available model to continue.'),
    '该模型的配额已用尽。请切换至其他可用模型继续。'
  );
  assert.equal(
    translateQuotaBannerZh("You need at least 20 AI Credits to send messages. To continue using Claude Opus 5.5 now, purchase more AI Credits. Your plan's baseline quota will refresh on Nov 25. You can upgrade to a higher Google AI Ultra plan to receive the highest rate limits."),
    '发送消息至少需要 20 AI 积分。如需立即继续使用 Claude Opus 5.5，请购买更多 AI 积分。您的套餐基础配额将于 Nov 25 刷新。您可升级至更高级别的 Google AI Ultra 套餐以获得最高速率限制。'
  );
  assert.equal(
    translateQuotaBannerZh('To continue using Gemini 3.8 Flash now, enable AI Credit overages.'),
    '如需立即继续使用 Gemini 3.8 Flash，请开启 AI 积分超额计费。'
  );
  assert.ok(Object.keys(dict).length >= 1910);
  assert.equal(dict['Swarm'], '蜂群协作');
  assert.equal(dict['Leaving Soon'], '即将下线');
  // 确认 localization.js 不再存在重复的 firstUpper === 'T' 死分支
  const tBranches = raw.match(/else if\s*\(firstUpper === 'T'\)/g) || [];
  assert.equal(tBranches.length, 1, 'firstUpper === "T" must only appear once so To continue banners are reachable');
});

test('appearance-pref validates font presets and exposes getFont/saveFont', () => {
  const pref = require(path.join(srcDir, 'appearance-pref.cjs'));
  assert.equal(pref.validFont('default'), true);
  assert.equal(pref.validFont('sans'), true);
  assert.equal(pref.validFont('serif'), true);
  assert.equal(pref.validFont('mono'), true);
  assert.equal(pref.validFont('comic-sans'), false);
  assert.ok(['default', 'sans', 'serif', 'mono'].includes(pref.getFont()));
});

test('turn-usage aggregates stream speed fields and panel includes sparkline & EN labels', () => {
  const { DatabaseSync } = require('node:sqlite');
  const { aggregate } = require(path.join(srcDir, 'turn-usage.cjs'));
  const db = new DatabaseSync(':memory:');
  db.exec('CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER); CREATE TABLE gen_metadata (idx INTEGER PRIMARY KEY, data BLOB);');
  db.prepare('INSERT INTO steps (idx, step_type) VALUES (?, ?)').run(1, 14);
  // 构造最小合法 gen_metadata protobuf：usage(input=1000, output=200, cacheRead=400), stream=2s, step=2
  const fieldVarint = (k, v) => Buffer.concat([encodeVarint((k << 3) | 0), encodeVarint(v)]);
  const fieldBytes = (k, b) => Buffer.concat([encodeVarint((k << 3) | 2), encodeVarint(b.length), b]);
  const usageBuf = Buffer.concat([fieldVarint(2, 1000), fieldVarint(3, 200), fieldVarint(5, 400)]);
  const durBuf = Buffer.concat([fieldVarint(1, 2), fieldVarint(2, 0)]);
  const chatBuf = Buffer.concat([fieldBytes(4, usageBuf), fieldBytes(11, durBuf), fieldBytes(12, durBuf)]);
  const topBuf = Buffer.concat([fieldBytes(1, chatBuf), fieldVarint(2, 2)]);
  db.prepare('INSERT INTO gen_metadata (idx, data) VALUES (?, ?)').run(1, topBuf);
  const res = aggregate(db);
  db.close();
  assert.equal(res.state, 'ready');
  assert.equal(res.session.streamOut, 200);
  assert.equal(res.session.streamSec, 2);

  const panelRaw = fs.readFileSync(path.join(srcDir, 'panel.js'), 'utf8');
  assert.match(panelRaw, /ag-spark/);
  assert.match(panelRaw, /平均生成速度/);
  assert.match(panelRaw, /'Overview'/);
  assert.match(panelRaw, /'Breakdown'/);
  assert.match(panelRaw, /'Quota'/);
  assert.match(panelRaw, /openTab/);
  assert.match(panelRaw, /ag-qsegs/);
  assert.match(panelRaw, /ag-qdots/);
  assert.match(panelRaw, /ag-qgauge-svg/);
  assert.match(panelRaw, /ag-pane-badge/);
  assert.match(panelRaw, /等效 API 费用/);
  assert.match(panelRaw, /子代理 \/ Swarm 派发/);
});

test('pricing estimates equivalent API cost and cache savings accurately', () => {
  const { matchPricing, estimateCost } = require(path.join(srcDir, 'pricing.cjs'));
  assert.equal(matchPricing('Gemini 4 Neon (Medium)')?.id, 'gemini-pro');
  assert.equal(matchPricing('Claude Sonnet 4.5')?.id, 'claude-sonnet');
  assert.equal(matchPricing('Unknown Local Model'), null);

  // 1M total input (800k cacheRead + 200k uncached), 100k output on Gemini Pro ($1.25 / $0.3125 / $10)
  const res = estimateCost('Gemini 4 Neon (High)', { input: 1_000_000, cacheRead: 800_000, output: 100_000 });
  assert.ok(res);
  assert.equal(res.rateId, 'gemini-pro');
  // 0.2*1.25 + 0.8*0.3125 + 0.1*10 = 0.25 + 0.25 + 1.0 = 1.5
  assert.equal(res.totalUsd, 1.5);
  // saved = 0.8 * (1.25 - 0.3125) = 0.75
  assert.equal(res.savedUsd, 0.75);
});

test('turn-usage counts has_subtrajectory steps when present and supports hot-reload hooks', () => {
  const { DatabaseSync } = require('node:sqlite');
  const { aggregate } = require(path.join(srcDir, 'turn-usage.cjs'));
  const db = new DatabaseSync(':memory:');
  db.exec('CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, has_subtrajectory INTEGER); CREATE TABLE gen_metadata (idx INTEGER PRIMARY KEY, data BLOB);');
  db.prepare('INSERT INTO steps (idx, step_type, has_subtrajectory) VALUES (?, ?, ?)').run(1, 14, 0);
  db.prepare('INSERT INTO steps (idx, step_type, has_subtrajectory) VALUES (?, ?, ?)').run(2, 132, 1);
  db.prepare('INSERT INTO steps (idx, step_type, has_subtrajectory) VALUES (?, ?, ?)').run(3, 132, 1);
  const res = aggregate(db);
  db.close();
  assert.equal(res.subagentSteps, 2);

  const locRaw = fs.readFileSync(path.join(srcDir, 'localization.js'), 'utf8');
  const appRaw = fs.readFileSync(path.join(srcDir, 'appearance.js'), 'utf8');
  const launchRaw = fs.readFileSync(path.join(srcDir, 'launch.cjs'), 'utf8');
  assert.match(locRaw, /updateDict/);
  assert.match(appRaw, /setCustomCss/);
  assert.match(launchRaw, /startUserWatcher/);
});

test('notify triggers background completion, waiting, and error notifications without firing on quick foreground runs', () => {
  const { createStatusNotifier } = require(path.join(srcDir, 'notify.cjs'));
  const sent = [];
  const notifier = createStatusNotifier({ send: e => sent.push(e), minRunMs: 8000 });

  // Quick foreground run (< 8s): no notification
  notifier.observe('s1', { state: 'ready' }, { pageVisible: true, nowMs: 1000 });
  notifier.observe('s1', { state: 'running' }, { pageVisible: true, nowMs: 2000 });
  notifier.observe('s1', { state: 'ready' }, { pageVisible: true, nowMs: 5000 });
  assert.equal(sent.length, 0);

  // Background long run (>= 8s): fires completed notification
  notifier.observe('s1', { state: 'running' }, { pageVisible: false, nowMs: 10000 });
  notifier.observe('s1', { state: 'ready' }, { pageVisible: false, nowMs: 25000 });
  assert.equal(sent.length, 1);
  assert.equal(sent[0].kind, 'completed');

  // Waiting in background fires waiting notification
  notifier.observe('s1', { state: 'running' }, { pageVisible: false, nowMs: 30000 });
  notifier.observe('s1', { state: 'waiting', kind: 'slow' }, { pageVisible: false, nowMs: 95000 });
  assert.equal(sent.length, 2);
  assert.equal(sent[1].kind, 'waiting');

  // Error fires even when visible
  notifier.observe('s1', { state: 'error' }, { pageVisible: true, nowMs: 96000 });
  assert.equal(sent.length, 3);
  assert.equal(sent[2].kind, 'error');
});

test('native notifications carry Unicode text separately from the platform command', () => {
  const { sendNotification } = require(path.join(srcDir, 'notify.cjs'));
  const event = { title: '已完成 "项目 A"', message: "工作台 (测试) — '第一步' $variable" };
  let call;
  const run = (file, args, options) => { call = { file, args, options }; };
  assert.ok(sendNotification(event, { platform: 'win32', run }));
  assert.equal(path.win32.basename(call.file), 'powershell.exe');
  assert.equal(call.options.env.TALOS_AGW_NOTIFY_TITLE, event.title);
  assert.equal(call.options.env.TALOS_AGW_NOTIFY_MESSAGE, event.message);
  assert.ok(call.args.includes('-NonInteractive'));
  assert.ok(call.args.every(arg => !arg.includes(event.title) && !arg.includes(event.message)));
  assert.ok(sendNotification(event, { platform: 'darwin', run }));
  assert.equal(call.file, '/usr/bin/osascript');
  assert.deepEqual(call.args.slice(-3), [event.title, event.message, 'Glass']);
  assert.equal(sendNotification({ message: '' }, { platform: 'win32', run }), false);
});

function workbenchFixture(platform, paneSpecs = ['chat']) {
  const handlers = {};
  const marks = {
    chat: '[id="antigravity.agentSidePanelInputBox"]',
    side: '[data-testid="side-question-tab-composer"]',
    editor: '[data-lexical-editor="true"]',
    send: 'button[data-testid="send-button"]'
  };
  const actions = [];
  let range = null;
  const selection = {
    get rangeCount() { return range ? 1 : 0; },
    getRangeAt: () => range,
    removeAllRanges() { range = null; },
    addRange(next) { range = next; }
  };
  function element(tag, ...attrs) {
    const events = {};
    const el = {
      tag, classes: new Set(attrs), children: [], dataset: {},
      visible: true, isConnected: true, value: '',
      append(...children) { for (const child of children) child.parentElement = el; el.children.push(...children); },
      setAttribute() {},
      addEventListener(type, fn) { events[type] = fn; },
      replaceChildren() { el.children.length = 0; },
      getClientRects() { return el.isConnected && el.visible ? [{}] : []; },
      contains(child) { return child === el || el.children.some(node => node.contains(child)); },
      matches(selector) {
        return selector.split(',').some(s => {
          if (s === marks.chat + ' ' + marks.editor) {
            return el.classes.has(marks.editor) && !!el.parentElement?.closest(marks.chat);
          }
          if (s === '[contenteditable="true"]:not([data-aw-owned])') return el.classes.has(marks.editor);
          if (s.endsWith(':not(:disabled)')) return !el.classes.has(':disabled') && el.classes.has(s.slice(0, -15));
          return el.classes.has(s) || s === '.' + el.className;
        });
      },
      closest(selector) { return el.matches(selector) ? el : el.parentElement?.closest(selector) || null; },
      querySelectorAll(selector) {
        return el.children.flatMap(child => [...(child.matches(selector) ? [child] : []), ...child.querySelectorAll(selector)]);
      },
      querySelector(selector) { return el.querySelectorAll(selector)[0] || null; },
      focus() {
        document.activeElement = el;
        if (tag === 'input') range = null;
        handlers.focusin?.({target: el});
      },
      click() { events.click?.({target: el, stopPropagation() {}}); },
      dispatch(type, e) { events[type]?.(e); }
    };
    return el;
  }
  const document = {
    head: element('head'), body: element('body'), activeElement: null,
    createElement: element, getSelection: () => selection,
    querySelectorAll(selector) { return document.body.querySelectorAll(selector); },
    querySelector(selector) { return document.body.querySelector(selector); },
    execCommand(command, _ui, value) {
      actions.push([command, document.activeElement, value, range?.startOffset]);
      return true;
    },
    addEventListener(type, handler) { handlers[type] = handler; }
  };
  const panes = paneSpecs.map((type, i) => {
    const box = element('section', marks[type]);
    const editor = element('div', marks.editor);
    const text = element('span');
    editor.append(text);
    const send = element('button', marks.send);
    send.addEventListener('click', () => actions.push(['send', i]));
    box.append(editor, send);
    document.body.append(box);
    return {box, editor, text, send};
  });
  const window = { electronNative: { getZoomLevel() {}, setTitleBarOverlay() {} } };
  window.top = window;
  const script = fs.readFileSync(path.join(srcDir, 'workbench-extras.js'), 'utf8');
  vm.runInNewContext(script, {
    window, document, location: new URL('https://127.0.0.1:5050/'), navigator: { platform },
    getComputedStyle: () => ({visibility:'visible'}), MutationObserver: class { observe() {} },
    __AG_INITIAL_SNIPPETS__: [{title:'Note',text:'example'}], __AG_INITIAL_SEND_SHORTCUT__: 'cmd-enter',
    __AG_INITIAL_OUTLINE__: 'on', __AG_INITIAL_SNIPPETS_ENABLED__: 'on'
  });
  const get = id => document.body.children.find(el => el.id === id);
  const button = get('ag-snippet-btn'), drawer = get('ag-snippet-drawer');
  const press = event => {
    let consumed = false;
    handlers.keydown({
      key: 'Enter', target: document.activeElement, preventDefault() { consumed = true; },
      stopImmediatePropagation() {}, stopPropagation() {}, ...event
    });
    return consumed;
  };
  const focus = (i, offset = 3) => {
    const {editor, text} = panes[i];
    editor.focus();
    range = {startContainer:text, endContainer:text, startOffset:offset, endOffset:offset, cloneRange() { return {...this}; }};
  };
  return { document, element, marks, panes, window, button, drawer, press, focus, actions };
}

test('workbench shortcuts match the host platform and leave IME composition alone', () => {
  for (const [platform, primary, alternate, shortcut] of [
    ['Win32', 'ctrlKey', 'metaKey', 'Ctrl+Shift+/'],
    ['MacIntel', 'metaKey', 'ctrlKey', 'Cmd+Shift+/']
  ]) {
    const f = workbenchFixture(platform);
    f.focus(0);
    assert.equal(f.press({ [alternate]: true }), false);
    assert.equal(f.press({ [primary]: true, isComposing: true }), false);
    assert.equal(f.press({ [primary]: true }), true);
    assert.deepEqual(f.actions, [['send', 0]]);
    assert.equal(f.press({}), true);
    assert.equal(f.actions[1][0], 'insertLineBreak');
    assert.ok(f.button.title.includes(shortcut));
    const snippetKeys = { key: '?', code: 'Slash', shiftKey: true };
    assert.equal(f.press({ ...snippetKeys, [alternate]: true }), false);
    assert.equal(f.drawer.hidden, true);
    assert.equal(f.press({ ...snippetKeys, [primary]: true }), true);
    assert.equal(f.drawer.hidden, false);
    f.window.__agWorkbenchExtras.setSendShortcut('enter');
    f.focus(0);
    assert.equal(f.press({}), false);
  }
});

test('send targets only the focused composer, including split and side-question layouts', () => {
  for (const [platform, key] of [['Win32', 'ctrlKey'], ['MacIntel', 'metaKey']]) {
    for (const other of ['chat', 'side']) {
      const f = workbenchFixture(platform, ['chat', other]);
      f.focus(1);
      assert.equal(f.press({[key]:true, target:f.panes[1].text}), true);
      f.focus(0);
      assert.equal(f.press({[key]:true}), true);
      assert.deepEqual(f.actions, [['send', 1], ['send', 0]]);
    }
  }
});

test('send does nothing when focus changed or the active composer has ambiguous or disabled controls', () => {
  const f = workbenchFixture('MacIntel', ['chat', 'chat']);
  const {box, editor, send} = f.panes[1];
  f.focus(0);
  assert.equal(f.press({metaKey:true, target:editor}), true);
  f.focus(1);
  send.classes.add(':disabled');
  f.press({metaKey:true});
  send.classes.delete(':disabled');
  f.press({metaKey:true, repeat:true});
  const extraSend = f.element('button', f.marks.send);
  box.append(extraSend);
  f.press({metaKey:true});
  extraSend.visible = false;
  box.append(f.element('div', f.marks.editor));
  f.press({metaKey:true});
  assert.deepEqual(f.actions, []);
});

test('prompt snippets restore the intended composer and caret for both keyboard and mouse', () => {
  for (const [platform, key] of [['Win32', 'ctrlKey'], ['MacIntel', 'metaKey']]) {
    const f = workbenchFixture(platform, ['chat', 'side']);
    const editor = f.panes[1].editor;
    f.focus(1, 3);
    f.press({[key]:true, key:'?', code:'Slash', shiftKey:true});
    assert.notEqual(f.document.activeElement, editor);
    f.drawer.querySelector('.ag-sn-item').click();
    assert.equal(f.actions[0]?.[1] === editor, true, 'the right editor should receive the snippet');
    assert.deepEqual(f.actions.map(([cmd,, message, offset]) => [cmd, message, offset]), [['insertText', 'example', 3]]);
    assert.equal(f.drawer.hidden, true);
    f.focus(1, 5);
    let prevented = false;
    f.button.dispatch('mousedown', {button:0, preventDefault() { prevented = true; }});
    assert.equal(prevented, true);
    f.button.click();
    f.drawer.querySelector('.ag-sn-item').click();
    assert.deepEqual(f.actions[1], ['insertText', editor, 'example', 5]);
  }
});

test('prompt snippets do not fall back when the target is missing, detached or no longer in focus scope', () => {
  for (const mode of ['unfocused', 'detached', 'changed-focus', 'ambiguous']) {
    const f = workbenchFixture('MacIntel', ['chat', 'chat']);
    if (mode !== 'unfocused') f.focus(1);
    if (mode === 'ambiguous') f.panes[1].box.append(f.element('div', f.marks.editor));
    f.press({metaKey:true, shiftKey:true, code:'Slash', key:'?'});
    const item = f.drawer.querySelector('.ag-sn-item');
    if (mode === 'detached') f.panes[1].editor.isConnected = false;
    if (mode === 'changed-focus') {
      f.focus(0);
      assert.equal(f.drawer.hidden, true);
    }
    item.click();
    assert.deepEqual(f.actions, []);
  }
});

test('loadSnippets returns defaults or valid user snippets and new preferences validate correctly', () => {
  const { loadSnippets, DEFAULT_SNIPPETS } = require(path.join(srcDir, 'user-overrides.cjs'));
  const pref = require(path.join(srcDir, 'appearance-pref.cjs'));
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'agw-snip-'));
  try {
    assert.deepEqual(loadSnippets(tmp), DEFAULT_SNIPPETS);
    fs.writeFileSync(path.join(tmp, 'snippets.json'), JSON.stringify([
      { title: '代码审查', text: '请帮我做安全与性能审查' },
      { title: '', text: 'ignored' }
    ]));
    const loaded = loadSnippets(tmp);
    assert.equal(loaded.length, 1);
    assert.equal(loaded[0].title, '代码审查');
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
  assert.equal(pref.validWidth('focus'), true);
  assert.equal(pref.validWidth('huge'), false);
  assert.equal(pref.validSend('cmd-enter'), true);
  assert.equal(pref.validNotify('on'), true);

  const extrasRaw = fs.readFileSync(path.join(srcDir, 'workbench-extras.js'), 'utf8');
  const panelRaw = fs.readFileSync(path.join(srcDir, 'panel.js'), 'utf8');
  const cssRaw = fs.readFileSync(path.join(srcDir, 'appearance.css'), 'utf8');
  assert.match(extrasRaw, /ag-outline-rail/);
  assert.match(extrasRaw, /ag-snippet-drawer/);
  assert.match(extrasRaw, /data-ag-model-switched/);
  assert.match(cssRaw, /aw-model-pop/);
  assert.match(cssRaw, /aw-model-shimmer/);
  assert.match(panelRaw, /Copy Sanitized Report/);
});

test('model-picker parses efforts, clusters models by base name, and validates picker preference', () => {
  const pref = require(path.join(srcDir, 'appearance-pref.cjs'));
  assert.equal(pref.validPicker('codex'), true);
  assert.equal(pref.validPicker('native'), true);
  assert.equal(pref.validPicker('other'), false);

  const raw = fs.readFileSync(path.join(srcDir, 'model-picker.js'), 'utf8');
  const fnMatch = raw.match(/const STANDARD_TIERS =[\s\S]*?function buildCatalog\(items, source = 'cli'\) \{[\s\S]*?\n  \}/);
  assert.ok(fnMatch, 'model-picker catalog helpers must exist');
  const { parseModelOption, buildCatalog } = vm.runInNewContext(`(() => {\nconst clean = s => (s || '').replace(/\\s+/g, ' ').trim();\n${fnMatch[0]}\nreturn { parseModelOption, buildCatalog };\n})()`);

  // 兼容 Antigravity 2.35.2 span 拼接格式与徽标后缀
  const p1 = parseModelOption('Gemini 4 NeonMediumNew', true);
  assert.equal(p1.base, 'Gemini 4 Neon');
  assert.equal(p1.provider, 'Google');
  assert.equal(p1.tier.key, 'medium');

  const p2 = parseModelOption('Gemini 3.8 Flash Medium 即将下线', true);
  assert.equal(p2.base, 'Gemini 3.8 Flash');
  assert.equal(p2.tier.key, 'medium');

  const p3 = parseModelOption('Gemini 4 Neon (XHigh)', false);
  assert.equal(p3.base, 'Gemini 4 Neon');
  assert.equal(p3.tier.peak, true);

  // 真实 agy models 格式：过滤 "Fetching available models..." 杂讯行，精确区分 4 / 3 / 1 档
  const { parseAgyModelsOutput } = require(path.join(srcDir, 'model-catalog.cjs'));
  const parsedList = parseAgyModelsOutput([
    'Fetching available models...',
    'gemini-4-neon-low\tGemini 4 Neon (Low)',
    'gemini-4-neon-medium\tGemini 4 Neon (Medium)',
    'gemini-4-neon-high\tGemini 4 Neon (High)',
    'gemini-4-neon-xhigh\tGemini 4 Neon (XHigh)',
    'gemini-4-carbon-low\tGemini 4 Carbon (Low)',
    'gemini-4-carbon-medium\tGemini 4 Carbon (Medium)',
    'gemini-4-carbon-high\tGemini 4 Carbon (High)',
    'gpt-oss-120b-medium\tGPT-OSS 120B (Medium)'
  ].join('\n'));
  assert.equal(parsedList.length, 8);
  const catalog = buildCatalog(parsedList, 'cli');
  assert.equal(catalog.length, 3);
  assert.equal(catalog[0].base, 'Gemini 4 Neon');
  assert.equal(catalog[0].efforts.length, 4);
  assert.equal(catalog[0].efforts[3].peak, true);
  assert.equal(catalog[1].base, 'Gemini 4 Carbon');
  assert.equal(catalog[1].efforts.length, 3);
  assert.equal(catalog[2].base, 'GPT-OSS 120B');
  assert.equal(catalog[2].efforts.length, 1);

  // DOM 一级菜单兜底：单行模型不会退化成 1 档无滑条，固定括号单档模型保持 1 档
  const domCatalog = buildCatalog([
    { text: 'Gemini 4 Neon High New', hasSubmenu: false },
    { text: 'Gemini Helium Medium New', hasSubmenu: false },
    { text: 'Gemini 4 Carbon Medium New', hasSubmenu: true },
    { text: 'GPT-OSS 120B (Medium)', hasSubmenu: false },
    // Antigravity 2.37.0+ 升级提示与 2.39.0 API Key 非模型按钮应被过滤
    { text: 'Upgrade', hasSubmenu: false },
    { text: 'Upgrade plan', hasSubmenu: false },
    { text: 'Get more access', hasSubmenu: false },
    { text: 'API Keys', hasSubmenu: false },
    { text: 'Your Plan: Google AI Pro', hasSubmenu: false }
  ], 'dom');
  assert.equal(domCatalog.length, 4);
  assert.equal(domCatalog[0].efforts.length, 4);
  assert.equal(domCatalog[1].efforts.length, 4);
  assert.equal(domCatalog[2].efforts.length, 3);
  assert.equal(domCatalog[3].efforts.length, 1);

  // 统一弹窗结构（对齐 Antigravity 2.41.3 截图）
  assert.match(raw, /cmp-model-list/);
  assert.match(raw, /cmp-effort-box/);
  assert.match(raw, /推理等级/);
  assert.match(raw, /buildOrchestrators/);
  assert.match(raw, /cmp-foot-btn/);
  assert.match(raw, /View Usage/);

  // 用量与额度面板防截断双行底栏
  const panelRaw = fs.readFileSync(path.join(srcDir, 'panel.js'), 'utf8');
  assert.match(panelRaw, /width:min\(336px,calc\(100vw - 24px\)\)/);
  assert.match(panelRaw, /ag-quota-row-top/);
  assert.doesNotMatch(panelRaw, /\.ag-select \{[^}]*max-width:48%/);
});

test('Antigravity 2.37-2.40 i18n, dynamic banners, privacy sync, and layout compatibility', () => {
  const dict = JSON.parse(fs.readFileSync(path.join(srcDir, 'i18n.json'), 'utf8'));
  assert.ok(Object.keys(dict).length >= 1980);
  assert.equal(dict['Fork in Current Folder'], '在当前文件夹创建分支');
  assert.equal(dict['Fork in New Git Worktree'], '在新的 Git Worktree 创建分支');
  assert.equal(dict['Customize Sidebar'], '自定义侧边栏');
  assert.equal(dict['Pinned'], '置顶');
  assert.equal(dict['API Keys'], 'API 密钥');
  assert.equal(dict['Hide name and email'], '隐藏姓名和邮箱');
  assert.equal(dict['Hide snow'], '隐藏雪花');
  assert.equal(dict['Same conversation each run'], '每次在同一对话中继续');
  assert.equal(dict['Move to Project'], '移至项目');
  assert.equal(dict['Save Image'], '保存图片');
  // Antigravity 2.40.0 新增词条
  assert.equal(dict['Mute Tab'], '静音标签页');
  assert.equal(dict['Unmute Tab'], '取消标签页静音');
  assert.equal(dict['Scroll to top'], '回到顶部');
  assert.equal(dict['Collapse plugins'], '折叠插件');
  assert.equal(dict['Review permissions'], '审核权限');
  assert.equal(dict['Allowed models'], '允许的模型');
  assert.equal(dict['Banked Resets'], '储备重置');
  assert.equal(dict['Use reset'], '使用重置');

  const locRaw = fs.readFileSync(path.join(srcDir, 'localization.js'), 'utf8');
  assert.match(locRaw, /RE_FORKED_FROM/);
  assert.match(locRaw, /RE_SHOW_N_MORE/);
  assert.match(locRaw, /RE_SHOWING_N_OF_M/);

  const footerRaw = fs.readFileSync(path.join(srcDir, 'account-footer.js'), 'utf8');
  assert.match(footerRaw, /scanPrivacy/);
  assert.match(footerRaw, /Hide name and email/);
  assert.match(footerRaw, /Account Hidden/);

  const appRaw = fs.readFileSync(path.join(srcDir, 'appearance.js'), 'utf8');
  assert.match(appRaw, /nativeRows\.length>=2 && nativeRows\.length<=18/);
  assert.match(appRaw, /Context and quota/);

  // Antigravity 2.40.0 将本地 Hub 窗口来源从 https://127.0.0.1 切换为 http://127.0.0.1，所有页面脚本需同时兼容 http:/https:
  for (const file of ['appearance.js', 'localization.js', 'model-picker.js', 'native-rename.js', 'panel.js', 'quota.js', 'title-format.js', 'title-session.js', 'workbench-extras.js']) {
    const code = fs.readFileSync(path.join(srcDir, file), 'utf8');
    assert.match(code, /location\.protocol !== 'https:' && location\.protocol !== 'http:'/, `${file} must allow http://127.0.0.1 for Antigravity 2.40.0+`);
  }
  const launchRaw = fs.readFileSync(path.join(srcDir, 'launch.cjs'), 'utf8');
  assert.match(launchRaw, /url\.protocol === 'https:' \|\| url\.protocol === 'http:'/);

  const layoutRaw = fs.readFileSync(path.join(srcDir, 'workspace-layout.js'), 'utf8');
  assert.match(layoutRaw, /pinned-section/);
});

test('modular workbench toggles validate preferences and wire into appearance, extras, naming, and CSS', () => {
  const pref = require(path.join(srcDir, 'appearance-pref.cjs'));
  for (const fn of ['validOutline', 'validSnippets', 'validRings', 'validNaming', 'validSnow']) {
    assert.equal(pref[fn]('on'), true, `${fn} should accept on`);
    assert.equal(pref[fn]('off'), true, `${fn} should accept off`);
    assert.equal(pref[fn]('invalid'), false, `${fn} should reject invalid`);
  }

  const appRaw = fs.readFileSync(path.join(srcDir, 'appearance.js'), 'utf8');
  assert.match(appRaw, /aw-settings-modules-row/);
  assert.match(appRaw, /toggleModule/);
  assert.match(appRaw, /data-ag-hide-rings/);
  assert.match(appRaw, /data-ag-hide-snow/);
  assert.match(appRaw, /agAutoNaming/);

  const extrasRaw = fs.readFileSync(path.join(srcDir, 'workbench-extras.js'), 'utf8');
  assert.match(extrasRaw, /setOutlineEnabled/);
  assert.match(extrasRaw, /setSnippetsEnabled/);

  const namingRaw = fs.readFileSync(path.join(srcDir, 'title-session.js'), 'utf8');
  assert.match(namingRaw, /agAutoNaming/);

  const cssRaw = fs.readFileSync(path.join(srcDir, 'appearance.css'), 'utf8');
  assert.match(cssRaw, /html\[data-ag-hide-rings\]/);
  assert.match(cssRaw, /html\[data-ag-hide-snow\]/);
});
