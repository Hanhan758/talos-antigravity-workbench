import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { test } from 'node:test';

const require = createRequire(import.meta.url);

test('Windows 用户设置可重启恢复，显示资料与命名缓存使用当前用户的数据目录', t => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'agw-win-data-'));
  const local = path.join(tmp, 'Local');
  const roaming = path.join(tmp, 'Roaming');
  const root = path.join(local, 'talos-antigravity-workbench');
  const cache = path.join(root, 'cache');
  fs.mkdirSync(cache, { recursive: true });

  // 测试进程内选择 Windows 分支，保留宿主文件系统原有的路径与权限语义。
  const platform = Object.getOwnPropertyDescriptor(process, 'platform');
  const oldEnv = { LOCALAPPDATA: process.env.LOCALAPPDATA, APPDATA: process.env.APPDATA };
  Object.defineProperty(process, 'platform', { ...platform, value: 'win32' });
  Object.assign(process.env, { LOCALAPPDATA: local, APPDATA: roaming });
  t.after(() => {
    Object.defineProperty(process, 'platform', platform);
    for (const [key, value] of Object.entries(oldEnv)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
  });

  const paths = require('../src/platform-paths.cjs');
  assert.equal(paths.cacheDir, cache);
  assert.equal(paths.displayDir, cache);
  assert.equal(paths.nativeStorage, path.join(roaming, 'Antigravity', 'app_storage.json'));
  const prefsFile = require.resolve('../src/appearance-pref.cjs');
  const prefs = require(prefsFile);
  assert.equal(prefs.saveLang('en'), true);
  assert.equal(prefs.save('codex'), true);
  assert.equal(prefs.save('invalid'), false);
  delete require.cache[prefsFile];
  const reloaded = require(prefsFile);
  assert.equal(reloaded.getLang(), 'en');
  assert.equal(reloaded.get(), 'codex');

  const { createReceipts } = require('../src/title-receipts.cjs');
  const id = 'deadbeef-1111-4000-8000-0123456789ab';
  const receipts = createReceipts(cache);
  receipts.remember(id, 101, 'hello');
  receipts.observe(id, 'new title');
  assert.equal(createReceipts(cache).get(id).titleHash, receipts.digest('new title'));

  fs.mkdirSync(path.dirname(paths.nativeStorage), { recursive: true });
  fs.writeFileSync(paths.nativeStorage, JSON.stringify({ 'agy.onboarding.lastLoginUsername': 'example@example.test' }));
  const displayFile = require.resolve('../src/profile-display.cjs');
  const display = require(displayFile);
  const profile = { name: 'Example', email: 'example@example.test', photo: '' };
  display.record({ profile });
  delete require.cache[displayFile];
  assert.deepEqual(require(displayFile).context().profile, profile);

  const prefDir = path.join(root, 'preferences');
  const moved = path.join(tmp, 'other-preferences');
  fs.renameSync(prefDir, moved);
  fs.symlinkSync(moved, prefDir, 'junction');
  assert.equal(reloaded.save('claude'), false);
  assert.equal(fs.readFileSync(path.join(moved, 'WorkspaceAppearance.txt'), 'utf8').trim(), 'codex');
});
