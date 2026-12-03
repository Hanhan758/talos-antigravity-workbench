'use strict';

const os = require('node:os');
const path = require('node:path');

const isWindows = process.platform === 'win32';
const home = os.homedir();
const macSupport = path.join(home, 'Library', 'Application Support');
const localRoot = path.join(process.env.LOCALAPPDATA || path.join(home, 'AppData', 'Local'), 'talos-antigravity-workbench');
const roaming = process.env.APPDATA || path.join(home, 'AppData', 'Roaming');

const cacheDir = isWindows ? path.join(localRoot, 'cache') : path.join(home, 'Library', 'Caches', 'antigravity-local-zh');
const displayDir = isWindows ? cacheDir : path.join(macSupport, 'Antigravity 中文启动器');
const nativeStorage = path.join(isWindows ? roaming : macSupport, 'Antigravity', 'app_storage.json');

// Windows 工作台数据保存在安装器检查过的用户级 LocalAppData 目录，访问控制由 Windows ACL 负责。
// 调用方使用 lstat，使符号链接、NTFS junction 都不能充当目标文件或目录。
function isOwned(stat) {
  return !!stat && !stat.isSymbolicLink() && (isWindows || stat.uid === process.getuid());
}

function isPrivate(stat) {
  return isOwned(stat) && (isWindows || (stat.mode & 0o077) === 0);
}

module.exports = { cacheDir, displayDir, nativeStorage, localRoot, isOwned, isPrivate };
