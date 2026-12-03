import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import vm from 'node:vm';

const src = path.resolve(import.meta.dirname, '../src');

test('Windows 启动入口只为选定桌面应用创建匿名管道，退出后写回状态', () => {
  const local = fs.mkdtempSync(path.join(os.tmpdir(), 'agw-launch-'));
  const root = path.join(local, 'talos-antigravity-workbench');
  fs.mkdirSync(root);
  const app = path.join(local, 'Google App', 'Antigravity.exe');
  // 保留实际启动逻辑、目录和状态写入，仅用一个确定性的进程替身代替 GUI。
  const probe = `
    const assert = require('node:assert/strict');
    const childProcess = require('node:child_process');
    const { EventEmitter } = require('node:events');
    const { PassThrough } = require('node:stream');
    Object.defineProperty(process, 'platform', { value: 'win32' });
    childProcess.spawnSync = childProcess.execFileSync = childProcess.execFile = () => {
      throw new Error('Windows 启动时不应调用外部 CLI');
    };
    let calls = 0;
    childProcess.spawn = (file, args, options) => {
      calls++;
      assert.equal(file, process.env.ANTIGRAVITY_APP_PATH);
      assert.deepEqual(args, ['--remote-debugging-pipe']);
      assert.deepEqual(options.stdio, ['ignore','ignore','ignore','pipe','pipe']);
      assert.ok(!options.shell && !options.windowsHide);
      const child = new EventEmitter();
      const input = new PassThrough(), output = new PassThrough();
      child.stdio = [null,null,null,input,output];
      child.pid = 12345;
      input.on('data', packet => {
        const req = JSON.parse(packet.toString().slice(0,-1));
        const result = req.method === 'Target.getTargets' ? { targetInfos: [] } : {};
        output.write(JSON.stringify({id:req.id, result}) + String.fromCharCode(0));
        if (req.method === 'Target.getTargets') queueMicrotask(() => child.emit('exit',Number(process.argv[2])));
      });
      return child;
    };
    require(process.argv[1]);
    assert.equal(calls, 1);
  `;
  for (const code of [0, 3]) {
    const result = spawnSync(process.execPath, ['--no-warnings', '-e', probe, path.join(src, 'launch.cjs'), String(code)], {
      env: { ...process.env, LOCALAPPDATA: local, APPDATA: local, ANTIGRAVITY_APP_PATH: app },
      timeout: 10000, encoding: 'utf8'
    });
    assert.equal(result.status, code, result.stderr);
    const status = JSON.parse(fs.readFileSync(path.join(root, 'cache', 'status.json'), 'utf8'));
    assert.equal(status.phase, code === 0 ? 'closed' : 'app-failed');
    assert.equal(status.appPid, 12345);
  }
});

test('Windows 额度页使用官方设置提示，不请求 CLI 额度', () => {
  const source = fs.readFileSync(path.join(src, 'quota.js'), 'utf8')
    .replace('__AG_CLI_QUOTA_AVAILABLE__', 'false');
  const window = { electronNative: { getZoomLevel() {}, setTitleBarOverlay() {} } };
  window.top = window;
  assert.ok(vm.runInNewContext(source, { window, location: new URL('https://127.0.0.1:8000/') }));
  assert.equal(window.__agQuotaSummary.get().status, 'native-settings');
  assert.equal(window.__agQuotaSummary.takeRequest(true), null);
});
