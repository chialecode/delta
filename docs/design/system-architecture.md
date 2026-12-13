# DELTA 系统架构设计

版本 2.1 · 2026-12-13 · 按 [D-43](../decisions/confirmed-decisions.md#d-43)（旧记录 64）与 [ADR-0004](../decisions/0004-nsh-clean-shell.md) 确立“100% 纯 Rust（D-22）、NSH 桌面工作台 + 保留的 M3 平台/安装/更新/托盘基线”，并已在其上交付首期 3 区沉浸式工作台、OKX K 线数据底座、交互 K 线图表进阶与双栏数据工作台（`旧记录 69`、`旧记录 71`）。公共能力草案见 [统一接口](integration-contracts.md)，AI 上下文草案见 [上下文状态](context-state-management.md)。

## 1. 架构原则与当前基线

1. **全项目 100% 纯 Rust 实现（D-22）**：不引入任何运行期 Python 子进程、QuickJS、WebView2 或外部 C/C++ 运行期动态库。
2. **干净的 3-crate 当前工作区（D-43）**：前期基于 GPUI 的业务 crate（`delta-core`、`delta-data`、`delta-model`）已剥离；当前工作区收敛为有实际消费者的 3 个 crate：`delta-app`、`delta-desktop`、`delta-cli`。
3. **单一真相与分层解耦**：桌面视图层（`delta-desktop`）与命令行工具（`delta-cli`）共享 `delta-app` 的平台与行情数据服务（`market_data`），不把通道隔离、持久化规则或供应商报文格式写死在 UI 层。

## 2. 当前逻辑架构（3 区纯 Rust NSH 工作台与行情数据平面）

```mermaid
flowchart TB
    CLI["delta-cli: kline / 打包 / install-dev / release-* / control / credential / verify-stage M3"] --> APP["delta-app: 共享平台、OKX 行情数据与生命周期服务"]
    UI["delta-desktop (delta.exe): 3 区 NSH 工作台 · K 线图表进阶 · 双栏数据工作台 · 独立设置窗"] --> APP
    UI --> TRAY["Win32 系统托盘线程 (Shell_NotifyIconW / TaskbarCreated / WM_ENDSESSION / 深浅色标题栏)"]
    UI --> SETTINGS["settings/layout.json + settings/shell-state.json + settings/update.json"]
    APP --> MKT["market_data: OKX Public v5 现货/永续 K 线分页拉取、增量更新、candles.csv 与画线存储"]
    APP --> ID["身份、版本与通道路径隔离 (identity / version / paths / delta.lock)"]
    APP --> IPC["单实例互斥量与同 SID 命名管道 (instance: focus / quit-for-update)"]
    APP --> QUIET["D-25 静音进程与窗口哨兵 (process / QuietJobObject)"]
    APP --> CRED["D-32 DPAPI 加密凭据文件 (credentials)"]
    APP --> UPD["D-41 Ed25519 签名更新客户端与文件级备份 (update / backup)"]
    CLI --> NSIS["NSIS 3.13 按用户安装器 (delta.nsi / +crt-static PE 审查)"]
```

## 3. 当前 3-Crate 职责与依赖边界

> 3-crate 文件级目录树、模块清单与依赖版本锁定的唯一事实源统一维护于 [仓库地图](../dev-rules/repo-map.md)，本节仅定义架构职责与禁止越界边界。

| Crate | 核心架构职责 | 禁止越界边界 |
| --- | --- | --- |
| `crates/delta-app` | 共享纯 Rust 平台与行情数据底座：身份/通道隔离、静音进程与窗口哨兵、单实例 IPC、DPAPI 凭据、Ed25519 签名更新、文件级备份，以及 `market_data`（OKX Public v5 分页下载/增量更新、限流退避、取消、本地去重 CSV 与单周期/跨周期画线存储） | 零 UI 依赖；不承载 GUI 渲染、安装器模板或未重建金融账本模型 |
| `crates/delta-desktop` | 原生桌面工作台（`delta`）：纯 Rust NSH 沉浸式标题栏 3 区工作台（`workspace.rs`、`titlebar.rs`、`state.rs`）、独立非模态设置窗口（`settings_window.rs`）、交互 K 线图表进阶（`chart_page/`：标的列表、纯 Rust 指标与悬浮画线条）、双栏数据工作台（`data_page/`）、Win32 系统托盘线程、窗口关闭与更新退出编排、设置持久化及无头/离屏验证 | 仅依赖 `delta-app` 与 NSH 视图层；不直接调用未封装子进程或实现独立验签/备份/行情抓取逻辑 |
| `crates/delta-cli` | 行情与运维交付工具（`delta-cli`）：复用 `delta_app::market_data` 的 `kline` 子命令、NSIS `3.13` 按用户安装/升级、`install-dev`、签名演练、管道/凭据控制及 M3 阶段门禁 | 仅依赖 `delta-app`；不包含图形界面或脱离 `delta-app` 的第二套身份/签名/存储规则 |

## 4. 安装身份、单实例 IPC、托盘与更新架构（保留的 M3 基线）

- **身份与通道隔离（D-26）**：构建期 `DELTA_IDENTITY`（`delta`、`delta-dev`、`delta-test`、`delta-dev-test`）与 `DELTA_CHANNEL`（`release`/`dev`，源码默认 `source`）决定 AppId、可执行文件名、数据根（`%LOCALAPPDATA%\delta[-dev]`）、互斥量 `<身份>-instance`、控制管道 `\\.\pipe\<身份>-control` 与 `AppUserModelID`（启动时调用 `SetCurrentProcessExplicitAppUserModelID` 与快捷方式对齐）。`build-info`、PE `VERSIONINFO` 与应用内版本展示读取同一编译期版本。
- **单实例与控制管道（`delta_app::instance`）**：保持 NSH `AppOptions::single_instance = false`，由 DELTA 既有 `SingleInstance` 作为唯一所有者。命名管道限定单实例、`PIPE_REJECT_REMOTE_CLIENTS`，并经 `GetNamedPipeClientProcessId` + `ProcessIdToSessionId` + `GetTokenInformation(TokenUser)` 严格核对同会话与同用户 SID；第二个普通实例发送 `ControlCommand::Focus` 后退出，`--background` 模式下若已有实例运行则直接退出而不发送 `focus`（避免抢焦点）。
- **系统托盘、沉浸式标题栏与关闭策略（D-36 / D-37）**：
  - 交互桌面模式下由 `tray.rs` 专用线程维护 Win32 `Shell_NotifyIconW` 通知区域图标（直接加载内嵌资源 ID `1`，区分正式版 `icon.ico` 与带 `DEV` 徽标的 `icon-dev.ico`），同步深浅色原生标题栏外观，监听 `TaskbarCreated` 重注册并在退出或 `WM_ENDSESSION` 时立即 `NIM_DELETE`；自动化验证模式永不创建托盘图标。
  - NSH 主窗口与独立非模态设置窗口统一采用 `TitleBarStyle::Hidden` 40pt 沉浸式可拖拽标题栏（保留原生 Win11 窗口控制按钮与 Aero Snap）；主窗口配置 `set_quit_mode(QuitMode::Explicit)`、`WindowAttributes::close_on_press = Some(false)` 与 `.on_close_press`：点击关闭按钮默认在托盘活跃时隐藏到托盘（同步关闭设置窗），或按 `settings/layout.json` 中的 `close_action`（`minimize_to_tray` / `quit`）走保存退出；若托盘创建失败则回退最小化/正常退出，避免窗口不可达。
  - `--background` 启动时初始 `visible = signal(false)`，仅常驻托盘、0 可见窗口、不抢焦点。
- **保存后退出序列（`lifecycle.rs`）**：`quit-for-update`、应用内更新与显式退出统一经过 `CheckBusy -> SaveSettings -> Finish` 序列；忙碌时控制管道立即回执 `busy`（退出码 `3`），从不强杀运行中的应用。
- **签名更新与文件级备份（`update.rs`、`backup.rs`）**：仅 `delta` 使用 GitHub Releases 源与内置 Ed25519 公钥（`delta-test` 仅在门禁使用回环源与一次性测试公钥；开发版不联网检查）。下载支持 Range 续传（上限 512 MiB），应用前二次验签、经 `delta_app::backup::create_data_backup` 创建含 SHA-256 清单的数据根备份（不含 `credentials/`），记录窗口打开/托盘状态后以 `CREATE_BREAKAWAY_FROM_JOB` 启动静默安装器并退出；安装器完成后通过 `/RELAUNCH` + `--restore-args` 恢复启动状态。
- **开发版本机更新（D-36 / D-40）**：`delta-cli install-dev` 经控制管道请求保存退出、静默覆盖安装（不重建也不改写开始菜单快捷方式）并总以 `--background` 启动；当调用方位于作业对象中时对真实 `delta-dev` 先经 `explorer.exe`（`spawn_via_desktop_shell`）脱离作业启动，并用 `process_in_active_job` 核实常驻存活。

## 5. 并发、静音与恢复边界

- **进程与数据目录锁**：应用数据根由 `delta.lock`（`LockFileEx` 独占锁）保护，拿锁失败立即报错退出；设置文件（`settings/layout.json`、`settings/update.json`）与行情文件（`candles.csv`、`meta.json`、`drawings.json`、`synced_drawings.json`）均采用原子写入，配置损坏时安全回退默认值，数据目录读写全程拒绝符号链接与路径逃逸。
- **前台无干扰约束（D-25）**：所有子进程经 `delta_app::process` 统一创建（`CREATE_NO_WINDOW`、`BELOW_NORMAL_PRIORITY_CLASS`、`SetErrorMode` 屏蔽崩溃框、`QuietJobObject` 随关闭收口进程树）；`clippy.toml` 禁止在助手模块外裸调 `std::process::Command::new`。
- **静态运行库与独立分发**：打包显式指定 `x86_64-pc-windows-msvc` + `+crt-static`，每次打包与门禁均执行有界 PE 普通/延迟导入审查，禁止外部 MSVC CRT DLL 依赖。

## 6. 未来业务重建扩展边界（待按需逐步引入）

后续在当前 NSH 工作台与行情数据平面上逐步重建多源美股/汇率底座、FIFO 资产账本、复盘训练与只读 AI 时，遵循既有分层原则（具体逻辑模型与接口草案保留为 `draft`，参见 [数据模型](data-model.md)、[金融规则](financial-engine.md)、[统一接口](integration-contracts.md)、[AI 设计](ai-design.md)、[上下文状态](context-state-management.md)、[Rust 模型客户端](rust-model-client.md)）：

- 仅在出现真实消费者时按需新增领域 crate（如纯同步无 IO 的核心计算层、SQLite 账本数据平面层与窄模型客户端层）；
- 异步运行时（`tokio`/`reqwest`）继续收口在服务层内部，对 NSH 桌面视图暴露同步命令/查询与后台作业句柄（带超时、取消令牌与错误隔离），不将底层存储或供应商报文格式泄漏进 UI；
- 引入 SQLite 存储后，将更新前备份从当前文件级快照升级为 SQLite Backup API 事务一致性快照，并保持 `credentials/` 不入备份、所有路径遵循 D-26 通道隔离。
