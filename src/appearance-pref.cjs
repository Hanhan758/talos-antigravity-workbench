'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { randomUUID } = require('node:crypto');
const { spawnSync } = require('node:child_process');
const { localRoot, isPrivate } = require('./platform-paths.cjs');

const domain = 'local.antigravity.zh-launcher';
const directory = path.join(localRoot, 'preferences');

// Windows 每项偏好独立原子写入，同时更新不同设置也可保留两边的选择。
function windowsDirectory(create) {
  const root = fs.lstatSync(localRoot);
  if (!root.isDirectory() || !isPrivate(root)) return false;
  let stat = fs.lstatSync(directory, { throwIfNoEntry: false });
  if (!stat && create) {
    fs.mkdirSync(directory, { recursive: true });
    stat = fs.lstatSync(directory);
  }
  return !!stat && stat.isDirectory() && isPrivate(stat);
}

function read(key) {
  if (process.platform !== 'win32') {
    const result = spawnSync('/usr/bin/defaults', ['read', domain, key], {
      encoding: 'utf8', timeout: 1200, stdio: ['ignore', 'pipe', 'ignore']
    });
    return (result.stdout || '').trim();
  }
  try {
    if (!windowsDirectory(false)) return '';
    const file = path.join(directory, key + '.txt');
    const stat = fs.lstatSync(file);
    if (stat.isFile() && isPrivate(stat) && stat.size <= 64) return fs.readFileSync(file, 'utf8').trim();
  } catch {}
  return '';
}

function write(key, value) {
  if (process.platform !== 'win32') {
    return spawnSync('/usr/bin/defaults', ['write', domain, key, '-string', value], {
      timeout: 1500, stdio: 'ignore'
    }).status === 0;
  }
  let temporary;
  try {
    if (!windowsDirectory(true)) return false;
    const file = path.join(directory, key + '.txt');
    const stat = fs.lstatSync(file, { throwIfNoEntry: false });
    if (stat && (!stat.isFile() || !isPrivate(stat))) return false;
    temporary = path.join(directory, '.pref-' + randomUUID());
    fs.writeFileSync(temporary, value + '\n', { flag: 'wx', mode: 0o600 });
    fs.renameSync(temporary, file);
    return true;
  } catch {
    if (temporary) { try { fs.unlinkSync(temporary); } catch {} }
    return false;
  }
}

function setting(key, fallback, choices) {
  const valid = value => choices.includes(value);
  const saved = read(key);
  let current = valid(saved) ? saved : fallback;
  return {
    valid,
    get: () => current,
    save(value) {
      if (!valid(value)) return false;
      if (value === current) return true;
      if (!write(key, value)) return false;
      current = value;
      return true;
    }
  };
}

const theme = setting('WorkspaceAppearance', 'google', ['google', 'claude', 'codex']);
const language = setting('InterfaceLanguage', 'zh', ['zh', 'en']);
const quota = setting('QuotaEnabled', 'on', ['on', 'off']);
const font = setting('InterfaceFont', 'default', ['default', 'sans', 'serif', 'mono']);
const width = setting('ReadingWidth', 'default', ['default', 'focus', 'wide', 'full']);
const send = setting('SendShortcut', 'enter', ['enter', 'cmd-enter']);
const notify = setting('NotifyEnabled', 'on', ['on', 'off']);
const picker = setting('ModelPicker', 'codex', ['codex', 'native']);
const outline = setting('OutlineEnabled', 'on', ['on', 'off']);
const snippets = setting('SnippetsEnabled', 'on', ['on', 'off']);
const rings = setting('RingsEnabled', 'on', ['on', 'off']);
const naming = setting('AutoNamingEnabled', 'on', ['on', 'off']);
const snow = setting('SnowEffect', 'on', ['on', 'off']);

module.exports = {
  get: theme.get, save: theme.save,
  getLang: language.get, saveLang: language.save,
  getQuota: quota.get, saveQuota: quota.save,
  getFont: font.get, saveFont: font.save, validFont: font.valid,
  getWidth: width.get, saveWidth: width.save, validWidth: width.valid,
  getSend: send.get, saveSend: send.save, validSend: send.valid,
  getNotify: notify.get, saveNotify: notify.save, validNotify: notify.valid,
  getPicker: picker.get, savePicker: picker.save, validPicker: picker.valid,
  getOutline: outline.get, saveOutline: outline.save, validOutline: outline.valid,
  getSnippets: snippets.get, saveSnippets: snippets.save, validSnippets: snippets.valid,
  getRings: rings.get, saveRings: rings.save, validRings: rings.valid,
  getNaming: naming.get, saveNaming: naming.save, validNaming: naming.valid,
  getSnow: snow.get, saveSnow: snow.save, validSnow: snow.valid
};
