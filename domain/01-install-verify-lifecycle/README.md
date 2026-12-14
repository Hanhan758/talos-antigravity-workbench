# 01 · 无侵入启动器安装、运行核验与回滚生命周期域

**classification:** PUBLIC  
**last_updated:** 2026-12-14

本限界上下文以 `WorkbenchLauncherLifecycle` 为聚合根，严格约束 **TALOS Antigravity Workbench** 在 macOS 与 Windows 双端的旁路部署、运行态核验与可逆卸载行为。详细产品背景与支持版本矩阵参见仓库根目录 [README](../../README.md)。

---

## 1. 四阶段安全状态机

```text
[State 1: PreflightDryRun]
   ├─ 校验操作系统、原版应用存在性、Google 官方代码签名与 Rust 运行时产物
   ▼
[State 2: SidecarLauncherInstall]
   ├─ 生成独立旁路启动器（macOS `~/Applications/Antigravity 中文.app` + 独立 `runtime/`；Windows 开始菜单快捷入口）
   ▼
[State 3: RuntimeAndThemeVerify]
   ├─ 用户主动退出旧进程 → 通过旁路启动器拉起 → 核验本地运行时端口/进程、三套主题与中英实时汉化
   ▼
[State 4: SafeUninstallRollback]
   └─ 按托管清单 `.talos-agw-managed.json` 精确摘除旁路启动器，原版 Antigravity 立即恢复直连运行
```

---

## 2. 原包签名零篡改铁律（Zero-Tampering Invariant）

1. **严禁修改原版应用包**：
   - 在 macOS 上，`/Applications/Antigravity.app` 受 Apple Gatekeeper 与 Google LLC（Team ID `EQHXZ8M8AV`，Bundle ID `com.google.antigravity`）严格签名保护。`scripts/install.sh` 仅以只读方式调用 `/usr/bin/codesign --verify --strict` 校验原版签名合法性并复制图标资源，**严禁向原版 `.app/Contents/` 写入、补丁或重签任何文件**。
   - 在 Windows 上，`scripts/windows.ps1` 同样采用独立工作台运行目录与开始菜单快捷入口，不覆盖原版 `Antigravity.exe` 或其数字签名文件。
2. **外壳与运行时分离（防 TCC 授权疲劳）**：
   - macOS 启动器外壳位于 `~/Applications/Antigravity 中文.app`（`local.antigravity.zh-launcher`），而实际 Rust 原生运行时与前端增强脚本部署在 `~/Library/Application Support/talos-antigravity-workbench/runtime`。日常更新主题样式或汉化词条时仅刷新 `runtime` 目录，默认不重签 `.app` 外壳（除非显式传入 `--rebuild-launcher`）。
3. **先 `--dry-run` 预演，再落盘写入**：
   - 任何安装或更新动作执行前，必须先运行 `bash ./scripts/install.sh --dry-run`（macOS）或 `.\scripts\windows.ps1 Install -DryRun`（Windows），向用户展示目标路径与动作摘要。

---

## 3. 进程、端口、三套主题与汉化核验规约

安装脚本落盘成功不等于端到端生效，交付前必须指引或配合完成以下运行态核验：

| 核验维度 | 核验方法与预期真表面现象 | 异常排障要点 |
| :--- | :--- | :--- |
| **旧进程退出与新入口拉起** | 提醒用户完全退出已打开的原版 Antigravity（macOS `Cmd+Q` / Windows 退出托盘与主窗口），再从旁路启动器打开。智能体**不得**未经确认强杀用户正有编辑任务的 IDE 进程。 | 若旧主进程未退出，点击新启动器只会激活既有未挂载工作台运行时的窗口。 |
| **本地原生运行时与端口** | 旁路启动器通过 `src/launch.cjs` 与原生 `native` 服务建立本机回环通信（仅监听 `127.0.0.1` 本地接口），主窗口正常打开且无控制台阻塞报错。 | 运行 `npm test`（含 `tests/smoke.mjs` 与 `tests/native-ui.test.mjs`）核验桥接协议与 UI 挂载逻辑。 |
| **三套主题与工作区布局** | 进入 **系统设置 → 外观界面**，切换 **Google / Claude / Codex** 三套工作台主题，确认侧栏配色、模型选择器与焦点布局即时响应。 | 偏好持久化于 `local.antigravity.zh-launcher`（macOS `defaults`）或本地配置目录，重启后不丢失。 |
| **简体中文 / 英文实时切换** | 在 **系统设置 → 外观界面** 切换「界面语言（EN / 中文）」，确认菜单、设置面板与工作台提示按 `src/i18n.json` 实时切换且无需重装。 | 若部分新增上游词条回退英文，属安全降级，不影响宿主核心功能。 |
| **额度统计与自动命名** | macOS 侧栏底部正常展示三环额度统计（Windows 通过官方「设置 → 模型」查看）；新建对话在主题明确后可自动按规范生成对话标题回执。 | 额度仅走本地受限沙箱查询（见 `src/quota-only.sb`），不外发任何凭据。 |

---

## 4. 安全卸载与无损回滚状态机

当用户需要排查上游原生问题或卸载工作台时：

1. **标准卸载（默认保留用户偏好）**：
   - macOS：`bash ./scripts/uninstall.sh`（校验托管标记 `.talos-agw-managed.json` 后移除旁路启动器与运行时，防止误删非本工具创建的目录）。
   - Windows：`powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\windows.ps1 Uninstall`。
2. **彻底清理（L2/L3 需确认）**：
   - 仅当用户明确要求连同历史偏好和缓存一并清除时，才在 macOS 追加 `--purge-cache --purge-prefs`。
3. **回滚后验证**：
   - 卸载完成后，直接打开原版 `/Applications/Antigravity.app`（或 Windows 原版快捷方式），确认官方签名完好、原生界面与工作区 100% 正常启动。
