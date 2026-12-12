# TALOS Antigravity 桌面工作台（`talos-antigravity-workbench`）

> 由 **TALOS System** 维护的非官方、无侵入 **Google Antigravity 桌面端**增强启动器，适用于 macOS 和 Windows。
> macOS 和 Windows 使用同一个 Rust 运行时。按系统和处理器选择预编译 ZIP，解压后安装，即可沿用官方应用里的账号和对话。

## Rust 版安装包下载（最新版）

| 系统 | ARM64 | x64 |
| --- | --- | --- |
| macOS | [下载 Apple 芯片版（M 系列）](https://github.com/Hanhan758/talos-antigravity-workbench/releases/latest/download/TALOS-Antigravity-Workbench-macOS-Apple-Silicon.zip) | [下载 Intel Mac 版](https://github.com/Hanhan758/talos-antigravity-workbench/releases/latest/download/TALOS-Antigravity-Workbench-macOS-Intel.zip) |
| Windows | [下载 Windows ARM64 版](https://github.com/Hanhan758/talos-antigravity-workbench/releases/latest/download/TALOS-Antigravity-Workbench-Windows-ARM64.zip) | [下载 Windows x64 版（Intel / AMD）](https://github.com/Hanhan758/talos-antigravity-workbench/releases/latest/download/TALOS-Antigravity-Workbench-Windows-x64.zip) |

---

## 核心特性

1. **简体中文 / 英文免重启实时切换（含外置词典与热重载覆写层）**
   - 1,980+ 词条独立维护在 `src/i18n.json`，覆盖 Antigravity App 2.40.0 主菜单、新版左侧栏与内联插件折叠、内置浏览器标签静音、长对话回到顶部、自定义菜单、设置搜索、对话分支（Fork）、个人 Gemini API 密钥、权限预设、Swarm 协作面板及动态额度耗尽/AI 积分提示，智能避让代码块、终端、用户输入与文件路径。
   - 在 **系统设置 → 外观界面** 底部提供原生风格 **`EN` | `中文`** 切换胶囊，点击即时生效并自动记忆；可在工作台的 `user/` 目录放置 `i18n.override.json` 或 `custom.css` 进行个人覆写（升级不覆盖，保存即免重启热重载）。
2. **三套工作台主题、阅读字体预设与模型选择交互增强（支持浅色 / 深色）**
   - 内置 **Google 原生**、**Claude 风格**、**Codex 风格** 三套视觉主题及工作台侧栏布局，提供 **默认 / 无衬线 / 衬线 / 等宽** 4 档本机阅读字体预设，并优化模型选择器的悬停、展开光环与左侧强调条选中态反馈。
   - 可在 **系统设置 → 外观界面**、侧栏底部账号区或统计卡标题栏随时切换，偏好自动持久化；支持事件驱动 CDP 即时挂载新建窗口与 Swarm 页面。
3. **四态会话状态灯、分屏独立统计与三页签分析浮窗**
   - 输入框底部保留 **四态会话指示灯** 与 **上下文占用 / 5 小时剩余 / 每周剩余** 三枚小圆环（Windows 显示上下文环，账号额度从官方设置查看。点击上下文环直达「概览」，点击 5h/周环直达「额度」，避免与侧栏重复），分屏多对话与旁路提问自动挂载独立状态胶囊。
   - 统计浮窗拆分为 **概览（上下文大卡 + 单次 6 细分环 + 趋势迷你图）/ 明细（轮次 + 平均速度 + 纯本地等效 API 成本与缓存省钱 + 子代理派发次数）/ 额度（5h/周大环 + Runway 耗尽预测 + 模型组切换与同步）** 三个独立页签。
4. **高频效率套件与健康自检**
   - **后台任务完成/异常/等待通知**：利用四态状态灯跃迁触发系统通知（可在外观设置页一键开关）。
   - **长对话悬浮目录（Outline）**：对话区右侧悬浮圆点时间轴，悬停预览每轮提问摘要，点击平滑跳轮。
   - **阅读宽度 & 防误发快捷键**：外观设置页新增阅读宽度 4 档（默认 / 专注 / 宽屏 / 铺满）及 `Cmd+Enter`（Windows 为 `Ctrl+Enter`）发送（`Enter` 换行）开关。
   - **Prompt 片段抽屉（macOS 用 `Cmd+Shift+/`，Windows 用 `Ctrl+Shift+/`）**：支持 `user/snippets.json` 自定义高频指令并免重启热重载，一键插入光标处。
   - **工作台模块独立开关**：外观设置页新增「工作台模块」一键开关条，可按需独立开启或关闭 **对话目录 / Prompt 抽屉 / 底部三环 / 自动命名 / 季节雪花**，免重启即时生效并持久化（关闭底部三环时可只保留官方原生指示器）。
   - **工作台自检页签**：统计浮窗新增「自检」页签，实时检测 7 个核心挂载点状态并支持一键复制脱敏诊断报告。
5. **新对话自动中文规范命名**
   - 仅处理新发起且主题明确的对话，保留手动重命名的标题，不改动历史对话数据库。

---

## 界面预览

- **外观界面（原生 / Claude / Codex 主题 + `EN` / `中文` 实时切换）**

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

- **Codex 风格星尘模型选择器（紫罗兰星尘滑条 + N 档分组列表 + 3 枚快切胶囊）**

  ![Codex 风格星尘模型选择器](docs/screenshots/codex-model-picker.png)

---

## Windows 安装

适用于 Windows 10/11 64 位，已适配 **Antigravity App 2.38.0 – 2.40.0**（原生 Google LLC Authenticode 签名直通校验）并保留对 **2.37.0** x64 / ARM64 安装包的兼容。先安装桌面 **Antigravity App**。在「设置 → 系统 → 系统信息」查看系统类型，选择对应的 x64 或 ARM64 预编译包。包中包含 Rust 可执行文件和 SQLite。[Google 官方下载](https://antigravity.google/download)

1. 解压工作台 ZIP，双击根目录的 **`Install-Windows.cmd`**。安装程序会查找官方应用，在当前用户的开始菜单创建入口。
2. 保存工作并完全退出已打开的 Antigravity，再从开始菜单打开 **TALOS Antigravity Workbench**。
3. 进入 **设置 → 外观界面**，切换语言和主题。重新打开工作台后会恢复上次选择。

在解压后的目录打开 PowerShell 可以预检、指定应用或卸载。重复运行安装命令即可更新工作台。

```powershell
# 检查安装条件
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\windows.ps1 Install -DryRun

# 自定义安装位置时，传入原版桌面应用的完整路径
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\windows.ps1 Install -AppPath "D:\Apps\Antigravity\Antigravity.exe"

# 卸载开始菜单入口和托管运行时，保留偏好、缓存和自定义文件
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\windows.ps1 Uninstall
```

- **自定义文件**放在 `%LOCALAPPDATA%\talos-antigravity-workbench\user\`，支持 `i18n.override.json`、`custom.css` 和 `snippets.json`。启动状态保存在同级 `cache\status.json`。
- **模型与用量**沿用桌面应用的模型菜单和本地会话统计。Windows 的 5 小时及每周剩余额度请到 **Antigravity 设置 → 模型** 查看。后台 CLI 额度轮询和耗尽预测目前仅在 macOS 提供。[Google 设置说明](https://antigravity.google/docs/settings)
- **官方应用更新**后，启动器会重新检查应用身份。自 **Antigravity App 2.38.0** 起官方已对安装后的 Windows 程序文件进行 Google LLC Authenticode 签名，启动器可直接校验通过；对旧版无签名主程序（如 2.37.0）仍保留已核验安装包的 `Antigravity.exe` + `resources\app.asar` SHA-256 白名单兼容。

## macOS 安装

先安装 Google 官方桌面版 Antigravity。在「关于本机」查看芯片类型，Apple 芯片选 `aarch64-apple-darwin`，Intel 芯片选 `x86_64-apple-darwin`。解压对应的工作台 ZIP，在该目录运行：

```bash
bash scripts/install.sh
```

安装完成后：
1. 完全退出当前正在运行的 Antigravity；
2. 打开 `~/Applications/Antigravity 中文.app`（已自动复用原版图标，可直接拖入 Dock 替代原图标）；
3. 打开 **系统设置 → 外观界面**，即可使用「工作台主题」与「界面语言」切换。

### 常用参数

```bash
# 仅检查环境与将执行的操作（不写入文件）
./scripts/install.sh --dry-run

# 自定义原版应用路径或输出路径
./scripts/install.sh --app "/Applications/Antigravity.app" --dest "$HOME/Applications/Antigravity 中文.app"

# 卸载启动器（不影响原版 Antigravity）
./scripts/uninstall.sh

# 卸载并一并清理缓存与主题/语言偏好
./scripts/uninstall.sh --purge-cache --purge-prefs
```

---

## 源码构建与测试

`native/` 包含两端共用的 Rust 启动、进程通信、偏好、会话统计和通知逻辑。SQLite 随二进制编译。主题、翻译词典、面板等界面资源在构建时嵌入程序，个人覆写仍从 `user/` 读取。macOS 的应用外壳和 Windows 的开始菜单安装脚本负责接入系统。

从源码安装需要 Rust 稳定工具链和本机 C 编译工具，用于构建 SQLite。macOS 可用 Xcode Command Line Tools，Windows 可用 Visual Studio C++ Build Tools。用户安装预编译包无需安装 Rust 或 Node.js。

```sh
cargo build --release --locked --manifest-path native/Cargo.toml
cargo test --locked --manifest-path native/Cargo.toml
```

开发时可额外安装 Node.js 22.13+，运行 `npm test` 检查界面脚本和兼容用例。验证分支的 Actions 构建提供各架构的 ZIP；在对应运行的 Artifacts 中选择自己的系统。[GitHub Actions](https://github.com/Hanhan758/talos-antigravity-workbench/actions/workflows/windows.yml)

## 工作原理与安全边界

- **无侵入**：通过 Electron 匿名调试管道（`--remote-debugging-pipe`）仅向本机 `https://127.0.0.1:<port>` 的 Antigravity 主窗口注入前端样式与脚本，不开启对外端口，不修改原版 `app.asar`。
- **安全安装与回滚**：安装器与卸载器会校验归属清单（`.talos-agw-managed.json`），拒绝覆盖或删除原版应用、系统目录及非本项目托管目录；更新时先在同卷暂存并完成严格签名校验，失败自动回滚保留旧版。
- **防 macOS「文稿」反复授权弹窗**：
  - **动静分离（固定启动器 CDHash）**：包含内嵌 JS/CSS 的 Rust 可执行文件部署在 `~/Library/Application Support/talos-antigravity-workbench/runtime/`，启动器 `.app` 仅保留轻量外壳与原版图标；后续运行 `install.sh` 仅更新运行时且启动器配置不变时不会重签 `.app`，避免 macOS TCC 因签名哈希变化而反复弹窗。如需进一步绑定证书身份，也支持 `--sign "<本机证书名>"`。
  - **受限额度查询与开关**：后台额度查询调用本机官方 `agy /usage`（并在面板中明确标注为「CLI 账号额度」，若桌面与 CLI 登录不同账号可随时在「系统设置 → 外观界面 → 额度查询」关闭后台查询）。查询进程运行在 `sandbox-exec` 黑名单沙盒（`quota-only.sb`）中，显式拒绝读取 `Documents`、`Desktop`、`Downloads` 及拉起外部进程，并在退出时按进程组回收。
- **macOS 原版官方签名校验**：原生启动器与 Shell 降级入口统一使用 `codesign --verify --strict` 校验 Google LLC (`EQHXZ8M8AV`) 与 `com.google.antigravity` 签名身份，未通过直接中止启动。
- **网络与隐私边界**：本项目不向任何第三方服务器上传对话内容、账号或令牌；但在开启额度查询时会调用官方 `agy` CLI 联网获取配额，账号底栏在已登录时会按官方原样加载 `googleusercontent.com` 远程头像，并同步响应官方「设置 → 用户账号 → 隐藏姓名和邮箱（Hide name and email）」隐私开关，开启时自动脱敏隐藏姓名、邮箱与头像。
- **退出工作台**：请用 Antigravity 窗口正常退出。Electron 会在工作台管道中断时退出本次启动的应用，强制结束后台运行时可能一并关闭窗口。
- **随时回退**：若官方大改版导致某项样式失效，从 Google 原版入口启动即可继续使用。

---

## 许可与声明

- 本项目源码采用 [MIT License](LICENSE) 开源；主题选择器中的品牌识别图标遵循 [BRAND-ICONS-LICENSE](BRAND-ICONS-LICENSE)。
- 本项目与 Google、Anthropic、OpenAI 无官方关联；原版图标仅在用户本机安装时从用户已安装的 Antigravity 中动态复用，不随仓库分发。
