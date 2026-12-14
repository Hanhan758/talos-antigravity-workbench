---
name: talos-antigravity-workbench
description: 在 macOS 或 Windows 上无侵入安装、更新或卸载 TALOS Antigravity 桌面工作台轻量启动器（简体中文/英文实时切换、Google/Claude/Codex 三套主题与布局、三环额度统计、新对话自动命名）。仅用于本机 Antigravity 桌面工作台启动器的安装、更新、验证与卸载；不用于其他操作系统、修改原版 Antigravity.app 或通用插件开发。 Use when installing, updating, verifying, or uninstalling the local TALOS Antigravity desktop launcher. Do NOT use for modifying the original Antigravity.app or general plugin development.
license: MIT
compatibility: Requires macOS (Darwin) or Windows 10/11 x64 with Antigravity installed; Node.js >= 22.13.0 for test suite and Python 3.10+ (standard library only) for infrastructure/qa/workbench_skill_gate.py and evals/run_all_tests.py; optional Rust toolchain for source builds.
disable-model-invocation: true
metadata:
  version: "1.1.0"
  spec: "agentskills.io/v1"
  architecture: "ddd-pstack"
  layer: "recipe"
  cell_cluster: "Cell-6"
  recipe_role: "workbench-launcher-lifecycle"
  synapse:
    consumes: ["ArchitectureSpec", "BuildPatch"]
    produces: ["GateReceipt"]
    collaborates_with: ["pstack-immunity", "ohmyrust"]
---

# TALOS Antigravity 桌面工作台生命周期配方 v1.1（Agent Skill）

本配方管理 **TALOS Antigravity Workbench** 桌面轻量启动器在 macOS 与 Windows 上的**无侵入安装、运行态核验与安全卸载回滚**全生命周期。

> **显式授权红线（`disable-model-invocation: true`）**：本技能仅在用户显式要求安装、更新、验证或卸载本机工作台启动器时执行；**严禁篡改原版 `/Applications/Antigravity.app` 或 Windows 原版安装目录内任何文件与官方签名**。完整产品说明与支持版本列表见 [README](README.md)，状态机与核验门禁细则见 [无侵入安装、核验与回滚生命周期域](domain/01-install-verify-lifecycle/README.md)。

---

## 生命周期状态流（`WorkbenchLauncherLifecycle`）

```text
[01 Dry-Run 预检] ──签名与架构校验──▶ [02 旁路启动器部署] ──独立Runtime与快捷入口──▶ [03 进程/三套主题/汉化核验] ──或按需──▶ [04 安全卸载回滚]
  preflight_ok                         launcher_installed                              runtime_verified                    cleanly_uninstalled
```

---

## Windows（Windows 10/11 x64）

1. **前提与 Dry-Run 预检**：确认已安装原版 Antigravity App 并具备对应处理器的 Rust 预编译工作台包（或本机 Rust 工具链）。先在仓库根目录执行预检：
   ```powershell
   powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\windows.ps1 Install -DryRun
   ```
2. **正式安装或更新**：预检通过后去掉 `-DryRun` 执行安装；自定义原版路径可追加 `-AppPath` 与完整 `Antigravity.exe` 路径：
   ```powershell
   powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\windows.ps1 Install
   ```
3. **生效与核验**：提醒用户**完全退出**正在运行的原版进程，从开始菜单打开 **TALOS Antigravity Workbench**，在设置中核验三套主题（Google / Claude / Codex）与中英文实时切换（Windows 额度通过官方「设置 → 模型」查看）。
4. **安全卸载**：将子命令换为 `Uninstall` 即可无损移除旁路启动器与开始菜单入口。

---

## macOS（Darwin）

### 1. 环境预检

- 系统为 macOS（`uname -s` 为 `Darwin`）；
- 已安装原版 `/Applications/Antigravity.app`（脚本将通过 `/usr/bin/codesign --verify --strict` 校验 Google LLC `EQHXZ8M8AV` 官方签名，绝不修改原包）；
- 已准备当前处理器的 Rust 预编译包，或从源码编译所需的 Rust 工具链与本机 C 编译器。

### 2. 先 Dry-Run 后安装或更新

在仓库根目录依次执行：

```bash
bash ./scripts/install.sh --dry-run
bash ./scripts/install.sh
```

- **原包零侵入**：不触碰 `/Applications/Antigravity.app`；自动复用原版图标在 `~/Applications/Antigravity 中文.app` 生成本地启动器外壳（`local.antigravity.zh-launcher`），并将 Rust 运行时独立部署至 `~/Library/Application Support/talos-antigravity-workbench/runtime`（更新主题或汉化无需重签 `.app`，避免 macOS TCC 重复弹窗）。
- **偏好持久化**：既有主题与语言设置保存在 macOS `defaults` 域 `local.antigravity.zh-launcher`，重装升级自动保留。

### 3. 生效与核验

- 提醒用户**先完全退出**正在运行的 Antigravity（确认旧进程与本地桥接端口释放后），再打开 `~/Applications/Antigravity 中文.app`（智能体不擅自强杀用户未保存的工作区窗口）；
- 在应用内打开 **系统设置 → 外观界面**，核验「工作台主题（Google / Claude / Codex）」与「界面语言（EN / 中文）」控件、侧栏三环额度统计及新对话自动命名回执（详见 [生命周期核验清单](domain/01-install-verify-lifecycle/README.md)）。

### 4. 安全卸载与回滚

```bash
bash ./scripts/uninstall.sh
```

如需一并清理运行缓存与 `defaults` 偏好，经用户确认后追加 `--purge-cache --purge-prefs`。

---

## pstack 只读门禁与自检速查（相对仓库根目录）

```bash
# 1. 只读核验启动脚本、双端入口文件、原包签名保护契约与零家目录绝对路径
python3 infrastructure/qa/workbench_skill_gate.py

# 2. 运行技能层契约测试 + 原有产品全量回归测试（npm test）
python3 evals/run_all_tests.py
```

**last_updated:** 2026-12-14
