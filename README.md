# TALOS Antigravity 桌面工作台（`talos-antigravity-workbench`）

TALOS Antigravity 桌面工作台是由 TALOS System 维护的非官方、无侵入 Google Antigravity 桌面端增强启动器，支持 macOS 与 Windows。

两端共用同一套 Rust 运行时。按操作系统和处理器架构下载预编译 ZIP 并完成安装后，即可沿用官方桌面应用中的账号与对话记录，无需修改原版应用。

## 预编译包下载（最新版）

| 操作系统 | ARM64 | x64 |
| :--- | :--- | :--- |
| macOS | [下载 Apple 芯片版（M 系列）](https://github.com/Hanhan758/talos-antigravity-workbench/releases/latest/download/TALOS-Antigravity-Workbench-macOS-Apple-Silicon.zip) | [下载 Intel Mac 版](https://github.com/Hanhan758/talos-antigravity-workbench/releases/latest/download/TALOS-Antigravity-Workbench-macOS-Intel.zip) |
| Windows | [下载 Windows ARM64 版](https://github.com/Hanhan758/talos-antigravity-workbench/releases/latest/download/TALOS-Antigravity-Workbench-Windows-ARM64.zip) | [下载 Windows x64 版（Intel / AMD）](https://github.com/Hanhan758/talos-antigravity-workbench/releases/latest/download/TALOS-Antigravity-Workbench-Windows-x64.zip) |

## 核心特性

### 1. 简体中文 / 英文免重启切换

- **外置词典**：`src/i18n.json` 维护 2,120+ 条翻译词条，覆盖 Antigravity App 2.43.0 主菜单、左侧栏与内联插件折叠、插件市场与 MCP 侧边栏应用、电脑操控（Computer Use）、语音模式与原生听写、内置浏览器与 Chrome Cookie 导入、长对话回到顶部、自定义菜单、设置搜索、对话分支（Fork）与分组/延后（Snooze）、个人 Gemini API 密钥、权限预设、Swarm 协作面板，以及储备重置与 AI 积分提示。翻译时跳过代码块、终端、用户输入与文件路径。
- **实时切换与个人覆写**：在「系统设置 → 外观界面」底部提供 `EN` | `中文` 切换控件，点击后即时生效并持久化。在 `user/` 目录放置 `i18n.override.json` 或 `custom.css` 可覆写默认词条与样式，升级时不覆盖，保存后免重启热重载。

### 2. 工作台主题、字体预设与模型选择器增强

- **主题与字体**：内置 Google 原生、Claude 风格、Codex 风格三套主题与侧栏布局（均支持浅色与深色模式），提供默认、无衬线、衬线、等宽 4 档本机阅读字体预设，并增强模型选择器的悬停、展开与选中态视觉反馈。
- **切换入口与多窗挂载**：可在「系统设置 → 外观界面」、侧栏底部账号区或统计卡标题栏切换主题；通过事件驱动 CDP 自动挂载新建窗口与 Swarm 页面。

### 3. 会话状态指示与分析浮窗

- **底部状态栏**：输入框底部显示四态会话指示灯与状态圆环（macOS 显示上下文占用、5 小时剩余、每周剩余三环；Windows 显示上下文环，账号额度可在官方设置中查看）。点击上下文环打开「概览」，点击 5 小时或每周环打开「额度」。分屏多对话与旁路提问各自挂载独立状态栏。
- **四页签分析浮窗**：
  - **概览**：上下文占用卡、单次 6 项细分环与趋势迷你图。
  - **明细**：对话轮次、平均速度、纯本地等效 API 成本、缓存节省估算与子代理派发次数。
  - **额度**：5 小时与每周额度大环、Runway 耗尽预测、模型组切换与同步（后台 CLI 轮询与预测目前仅支持 macOS）。
  - **自检**：实时检测 7 个核心挂载点状态，支持复制脱敏诊断报告。

### 4. 效率功能与模块独立开关

- **后台任务通知**：基于四态状态灯跃迁触发完成、异常或等待系统通知，可在外观设置页开关。
- **长对话悬浮目录（Outline）**：在对话区右侧显示圆点时间轴，悬停预览每轮提问摘要，点击跳转对应轮次。
- **阅读宽度与发送快捷键**：外观设置页提供默认、专注、宽屏、铺满 4 档阅读宽度，并支持开启 `Cmd+Enter`（Windows 为 `Ctrl+Enter`）发送、`Enter` 换行。
- **Prompt 片段抽屉**：通过 `Cmd+Shift+/`（Windows 为 `Ctrl+Shift+/`）呼出，支持在 `user/snippets.json` 中自定义常用指令并免重启热重载，点击即可插入光标位置。
- **工作台模块独立开关**：在外观设置页可独立开启或关闭对话目录、Prompt 抽屉、底部三环、自动命名与季节雪花，免重启生效并持久化；关闭底部三环时仅保留官方原生指示器。
- **新对话自动中文命名**：仅处理新发起且主题明确的对话，保留手动重命名的标题，不修改历史对话数据库。

## 界面预览

- **外观界面（原生 / Claude / Codex 主题与 `EN` / `中文` 实时切换）**

  ![外观界面与主题语言切换](docs/screenshots/settings-appearance.png)

- **常规设置（中文化设置面板）**

  ![常规设置面板](docs/screenshots/settings-general.png)

- **专注模式工作台（底部上下文与额度三环统计）**

  ![专注模式工作台](docs/screenshots/workbench-focus.png)

- **展开侧栏的工作台主界面**

  ![工作台主界面](docs/screenshots/workbench-sidebar.png)

- **Claude 风格工作台主题**

  ![Claude 风格工作台主题](docs/screenshots/workbench-claude-theme.png)

- **Codex 风格工作台主题与用量/额度统计浮窗**

  ![Codex 风格工作台主题与用量额度统计浮窗](docs/screenshots/workbench-codex-quota.png)

- **Codex 风格星尘模型选择器（紫罗兰星尘滑条、分组列表与 3 枚快切胶囊）**

  ![Codex 风格星尘模型选择器](docs/screenshots/codex-model-picker.png)

## 安装与卸载

### Windows

**前置条件**：适用于 Windows 10/11 64 位系统，已适配 Antigravity App 2.38.0 – 2.43.0（通过 Google LLC Authenticode 签名校验），并保留对 2.37.0 x64 / ARM64 安装包的兼容。请先安装官方桌面版 [Antigravity App](https://antigravity.google/download)。

1. 打开系统「设置 → 系统 → 系统信息」确认处理器架构，从上方表格下载对应的 Windows x64 或 ARM64 预编译包（内含 Rust 可执行文件与 SQLite）。
2. 解压 ZIP 后，双击根目录的 `Install-Windows.cmd`。安装程序会自动查找官方应用并在当前用户的开始菜单创建入口。
3. 保存当前工作并完全退出已打开的 Antigravity，再从开始菜单启动「TALOS Antigravity Workbench」。
4. 进入「设置 → 外观界面」切换语言与主题，重新打开后自动恢复上次选择。

在解压目录打开 PowerShell 可执行预检、指定自定义安装路径或卸载；重复执行安装命令即可更新工作台：

```powershell
# 预检安装条件，不写入文件
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\windows.ps1 Install -DryRun

# 指定自定义路径下的原版桌面应用
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\windows.ps1 Install -AppPath "D:\Apps\Antigravity\Antigravity.exe"

# 卸载开始菜单入口与托管运行时（保留偏好、缓存与自定义文件）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\windows.ps1 Uninstall
```

**Windows 平台说明**：

- **自定义文件与状态缓存**：个人覆写文件存放在 `%LOCALAPPDATA%\talos-antigravity-workbench\user\`（支持 `i18n.override.json`、`custom.css`、`snippets.json`）；启动状态保存在同级 `cache\status.json`。
- **额度查看边界**：Windows 端 5 小时与每周剩余额度请前往「Antigravity 设置 → 模型」查看（见 [Google 设置说明](https://antigravity.google/docs/settings)）；后台 CLI 额度轮询与耗尽预测目前仅在 macOS 提供。
- **官方应用更新校验**：官方应用更新后启动器会重新核验应用身份。自 Antigravity App 2.38.0 起程序文件带有 Google LLC Authenticode 签名，启动器可直接校验通过；对 2.37.0 等旧版无签名主程序，保留已核验安装包的 `Antigravity.exe` 与 `resources\app.asar` SHA-256 白名单兼容。

### macOS

**前置条件**：请先安装 Google 官方桌面版 Antigravity。

1. 打开「关于本机」确认芯片类型：Apple 芯片下载 Apple 芯片版 ZIP（对应 `aarch64-apple-darwin`），Intel 芯片下载 Intel Mac 版 ZIP（对应 `x86_64-apple-darwin`）。
2. 解压 ZIP 并在解压目录运行安装脚本：

```bash
bash scripts/install.sh
```

3. 完全退出当前运行的 Antigravity。
4. 打开 `~/Applications/Antigravity 中文.app`（已自动复用原版图标，可拖入 Dock 使用）。
5. 进入「系统设置 → 外观界面」切换工作台主题与界面语言。

常用安装与卸载参数：

```bash
# 仅检查环境与拟执行操作，不写入文件
./scripts/install.sh --dry-run

# 自定义原版应用路径或输出路径
./scripts/install.sh --app "/Applications/Antigravity.app" --dest "$HOME/Applications/Antigravity 中文.app"

# 卸载启动器（不影响原版 Antigravity）
./scripts/uninstall.sh

# 卸载并清理缓存与主题/语言偏好
./scripts/uninstall.sh --purge-cache --purge-prefs
```

## 源码构建与测试

`native/` 目录包含 macOS 与 Windows 共用的 Rust 启动、进程通信、偏好设置、会话统计与通知逻辑，SQLite 随二进制一并编译。主题、翻译词典与面板资源在构建时嵌入程序，个人覆写仍从 `user/` 目录读取。

**构建前置条件**：安装预编译包无需 Rust 或 Node.js。从源码构建需要 Rust 稳定版工具链与本机 C 编译工具（macOS 使用 Xcode Command Line Tools，Windows 使用 Visual Studio C++ Build Tools）。

```sh
cargo build --release --locked --manifest-path native/Cargo.toml
cargo test --locked --manifest-path native/Cargo.toml
```

如需运行界面脚本与兼容用例，可额外安装 Node.js 22.13 及以上版本并执行 `npm test`。各架构构建产物也可在 [GitHub Actions](https://github.com/Hanhan758/talos-antigravity-workbench/actions/workflows/windows.yml) 对应运行的 Artifacts 中获取。

## 工作原理与安全边界

- **无侵入注入**：通过 Electron 匿名调试管道（`--remote-debugging-pipe`）仅向本机 `https://127.0.0.1:<port>` 的 Antigravity 主窗口注入前端样式与脚本，不监听对外端口，不修改原版 `app.asar`。
- **归属校验与失败回滚**：安装器与卸载器会核对归属清单（`.talos-agw-managed.json`），拒绝覆盖或删除原版应用、系统目录及非本项目托管目录。更新时先在同卷暂存并完成签名校验，失败自动回滚保留旧版。
- **macOS 签名校验**：原生启动器与 Shell 降级入口均通过 `codesign --verify --strict` 校验 Google LLC（`EQHXZ8M8AV`）与 `com.google.antigravity` 签名身份，未通过则中止启动。
- **避免 macOS「文稿」反复授权弹窗**：
  - **动静分离（固定启动器 CDHash）**：内嵌 JavaScript 与 CSS 的 Rust 运行时部署在 `~/Library/Application Support/talos-antigravity-workbench/runtime/`，启动器 `.app` 仅保留轻量外壳与原版图标。后续运行 `install.sh` 仅更新运行时且配置未变时不会重签 `.app`，避免 macOS TCC 因签名哈希变化反复弹窗。如需绑定本机证书，可传入 `--sign "<本机证书名>"`。
  - **沙盒化额度查询**：后台额度查询调用本机官方 `agy /usage`（面板中标注为「CLI 账号额度」；若桌面端与 CLI 登录不同账号，可在「系统设置 → 外观界面 → 额度查询」中关闭）。查询进程运行在 `sandbox-exec` 沙盒（`quota-only.sb`）中，显式拒绝读取 `Documents`、`Desktop`、`Downloads` 及拉起外部进程，并在退出时按进程组回收。
- **网络与隐私边界**：本项目不向第三方服务器上传对话内容、账号或令牌。开启额度查询时会调用官方 `agy` CLI 联网获取配额；已登录时账号底栏按官方原样加载 `googleusercontent.com` 远程头像，并响应官方「设置 → 用户账号 → 隐藏姓名和邮箱（Hide name and email）」开关，开启后自动隐藏姓名、邮箱与头像。
- **退出与回退**：请通过 Antigravity 窗口正常退出；由于 Electron 在调试管道中断时会结束本次应用进程，强制终止后台运行时可能一并关闭窗口。若官方大版本更新导致样式异常，直接从 Google 原版入口启动即可恢复使用。

## 许可与声明

- 本项目源码采用 [MIT License](LICENSE) 开源；主题选择器中的品牌识别图标遵循 [BRAND-ICONS-LICENSE](BRAND-ICONS-LICENSE)。
- 本项目与 Google、Anthropic、OpenAI 无官方关联。原版应用图标仅在安装时从用户本机已安装的 Antigravity 动态复用，不随仓库分发。
