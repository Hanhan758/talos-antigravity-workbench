---
name: talos-antigravity-workbench
description: 在 macOS 或 Windows 上无侵入安装、更新或卸载 TALOS Antigravity 桌面工作台轻量启动器（简体中文/英文实时切换、Google/Claude/Codex 三套主题与布局、三环额度统计、新对话自动命名）。仅用于本机 Antigravity 桌面工作台启动器的安装、更新、验证与卸载；不用于其他操作系统、修改原版 Antigravity.app 或通用插件开发。
---

# TALOS Antigravity 桌面工作台安装指南（Agent Skill）

## Windows

Windows 10/11 64 位需要已安装的 Antigravity App 与 Node.js 22.13+。先在仓库根目录执行 `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\windows.ps1 Install -DryRun`，预检成功后去掉 `-DryRun` 安装或更新。自定义安装位置可追加 `-AppPath` 与完整的 Antigravity.exe 路径。

提醒用户完全退出原版，然后从开始菜单打开 **TALOS Antigravity Workbench**，在设置中验证主题与语言。Windows 的额度通过官方「设置 → 模型」查看。需要卸载时将子命令换为 `Uninstall`。支持的官方版本和验证方式见 [README](README.md)。

## macOS


## 1. 环境预检

确认以下前提：
- 系统为 macOS（`uname -s` 为 `Darwin`）
- 已安装原版 `/Applications/Antigravity.app`（或用户指定的路径）
- 已安装 Node.js v22.13 及以上（免实验参数支持内置 `node:sqlite`，可通过 `node -e "require('node:sqlite')"` 验证）

## 2. 执行安装或更新

在仓库根目录执行：

```bash
bash ./scripts/install.sh --dry-run
bash ./scripts/install.sh
```

- 脚本不会修改 `/Applications/Antigravity.app`。
- 会自动从本机原版应用复用图标，并在 `~/Applications/Antigravity 中文.app` 生成本地签名启动器。
- 已有主题与语言偏好保存在 macOS `defaults` 域 `local.antigravity.zh-launcher`，更新重装时会自动保留。

## 3. 生效与验证

- 提醒用户**先完全退出**正在运行的 Antigravity，再打开 `~/Applications/Antigravity 中文.app`。
- 在应用内打开 **系统设置 → 外观界面**，确认出现「工作台主题」与「界面语言（EN / 中文）」两行控件。

## 4. 卸载

```bash
bash ./scripts/uninstall.sh
```

如需一并清理缓存与偏好，追加 `--purge-cache --purge-prefs`。
