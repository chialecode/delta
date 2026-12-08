# DELTA 系统架构设计

版本 2.0 · 2026-12-08 · 按 [D-43](../decisions/confirmed-decisions.md#d-43)（Issue [#64](https://github.com/chialecode/delta/issues/64)）与 [ADR-0004](../decisions/0004-nsh-clean-shell.md) 更新为“100% 纯 Rust（D-22）、干净 NSH 桌面外壳 + 保留的 M3 平台/安装/更新/托盘基线”当前架构，并保留未来业务重建的分层边界。公共能力草案见 [统一接口](integration-contracts.md)，AI 上下文草案见 [上下文状态](context-state-management.md)。

## 1. 架构原则与当前基线

1. **全项目 100% 纯 Rust 实现（D-22）**：不引入任何运行期 Python 子进程、QuickJS、WebView2 或外部 C/C++ 运行期动态库。
2. **干净的 3-crate 当前工作区（D-43）**：前期 M1/M2/M4/M5 业务 crate（`delta-core`、`delta-data`、`delta-model`）与业务模块已剥离；当前工作区只包含有实际消费者的 3 个 crate：`delta-app`、`delta-desktop`、`delta-cli`。
3. **单一真相与分层解耦**：桌面视图层（`delta-desktop`）只依赖 `delta-app` 及后续重建的领域服务公开契约，不把平台基础设施、持久化规则或未来金融公式写死在界面层。

## 2. 当前逻辑架构（D-43 干净 NSH 外壳）

```mermaid
flowchart TB
    CLI["delta-cli: 打包 / install-dev / release-* / control / credential / verify-stage M3"] --> APP["delta-app: 共享平台与生命周期服务"]
    UI["delta-desktop (delta.exe): 纯 Rust NSH + nsh-longbridge 干净外壳"] --> APP
    UI --> TRAY["Win32 系统托盘线程 (Shell_NotifyIconW / TaskbarCreated / WM_ENDSESSION)"]
    UI --> SETTINGS["settings/layout.json + settings/update.json"]
    APP --> ID["身份、版本与通道路径隔离 (identity / version / paths / delta.lock)"]
    APP --> IPC["单实例互斥量与同 SID 命名管道 (instance: focus / quit-for-update)"]
    APP --> QUIET["D-25 静音进程与窗口哨兵 (process / QuietJobObject)"]
    APP --> CRED["D-32 DPAPI 加密凭据文件 (credentials)"]
    APP --> UPD["D-41 Ed25519 签名更新客户端与文件级备份 (update / backup)"]
    CLI --> NSIS["NSIS 3.13 按用户安装器 (delta.nsi / +crt-static PE 审查)"]
```

## 3. 当前 3-Crate 职责与依赖边界

| Crate | 负责 | 不负责 |
| --- | --- | --- |
| `crates/delta-app` | 编译期身份与版本验证（`build.rs`、`identity.rs`、`version.rs`）、通道数据目录隔离与独占锁（`paths.rs`）、D-25 静音子进程/Job Object/窗口哨兵（`process.rs`）、单实例互斥量与命名管道服务端/客户端（`instance.rs`）、DPAPI 加密凭据文件（`credentials.rs`）、Ed25519 签名在线更新与内置公钥（`update.rs`、`release-signing-key.json`）、纯文件级更新前数据根快照与 SHA-256 清单恢复（`backup.rs`）、结构化错误信封（`error.rs`） | GUI 渲染、安装器脚本生成、未重建的金融业务模型 |
| `crates/delta-desktop` | 二进制 `delta`；纯 Rust `nsh`（`0.8`，`default-features = false`）+ `nsh-longbridge` 干净空白页外壳（`shell.rs`）；Win32 `Shell_NotifyIconW` 托盘线程与深浅色标题栏同步（`tray.rs`）；单实例管道命令桥接、保存后退出序列与更新状态编排（`lifecycle.rs`）；`settings/layout.json` 原子读写与损坏回退（`settings.rs`）；图标与 `VERSIONINFO` 嵌入（`build.rs`、`assets/`）；`--ui-smoke` 与测试身份 `--verification-resident` 门禁模式 | 直接调用未封装子进程、在 UI 层实现独立更新验签或文件备份逻辑 |
| `crates/delta-cli` | 二进制 `delta-cli`；NSIS 3.13 按用户安装包与便携诊断包构建（`packaging.rs`、`installer.rs`、`installer/delta.nsi`）；`install-dev` 本机开发版静默更新；`release-keygen`/`release-build`/`release-verify`/`release-rehearse` 签名发布链路；`control` 与 `credential` 命令；M3 阶段自动化门禁 `verify-stage --stage M3`（`verify_common.rs`、`verify_m3.rs`） | 图形界面或脱离 `delta-app` 的第二套身份/签名规则 |

## 4. 安装身份、单实例 IPC、托盘与更新架构（保留的 M3 基线）

- **身份与通道隔离（D-26）**：构建期 `DELTA_IDENTITY`（`delta`、`delta-dev`、`delta-test`、`delta-dev-test`）与 `DELTA_CHANNEL`（`release`/`dev`，源码默认 `source`）决定 AppId、可执行文件名、数据根（`%LOCALAPPDATA%\delta[-dev]`）、互斥量 `<身份>-instance`、控制管道 `\\.\pipe\<身份>-control` 与 `AppUserModelID`（启动时调用 `SetCurrentProcessExplicitAppUserModelID` 与快捷方式对齐）。`build-info`、PE `VERSIONINFO` 与应用内版本展示读取同一编译期版本。
- **单实例与控制管道（`delta_app::instance`）**：保持 NSH `AppOptions::single_instance = false`，由 DELTA 既有 `SingleInstance` 作为唯一所有者。命名管道限定单实例、`PIPE_REJECT_REMOTE_CLIENTS`，并经 `GetNamedPipeClientProcessId` + `ProcessIdToSessionId` + `GetTokenInformation(TokenUser)` 严格核对同会话与同用户 SID；第二个普通实例发送 `ControlCommand::Focus` 后退出，`--background` 模式下若已有实例运行则直接退出而不发送 `focus`（避免抢焦点）。
- **系统托盘与关闭策略（D-36 / D-37）**：
  - 交互桌面模式下由 `tray.rs` 专用线程维护 Win32 `Shell_NotifyIconW` 通知区域图标（直接加载内嵌资源 ID `1`，区分正式版 `icon.ico` 与带 `DEV` 徽标的 `icon-dev.ico`），监听 `TaskbarCreated` 重注册并在退出或 `WM_ENDSESSION` 时立即 `NIM_DELETE`；自动化验证模式永不创建托盘图标。
  - NSH 主窗口配置 `set_quit_mode(QuitMode::Explicit)`、`WindowAttributes::close_on_press = Some(false)` 与 `.on_close_press`：点击关闭按钮默认在托盘活跃时隐藏到托盘，或按 `settings/layout.json` 中的 `close_action`（`minimize_to_tray` / `quit`）走保存退出；若托盘创建失败则回退最小化/正常退出，避免窗口不可达。
  - `--background` 启动时初始 `visible = signal(false)`，仅常驻托盘、0 可见窗口、不抢焦点。
- **保存后退出序列（`lifecycle.rs`）**：`quit-for-update`、应用内更新与显式退出统一经过 `CheckBusy -> SaveSettings -> Finish` 序列；忙碌时控制管道立即回执 `busy`（退出码 `3`），从不强杀运行中的应用。
- **签名更新与文件级备份（`update.rs`、`backup.rs`）**：仅 `delta` 使用 GitHub Releases 源与内置 Ed25519 公钥（`delta-test` 仅在门禁使用回环源与一次性测试公钥；开发版不联网检查）。下载支持 Range 续传（上限 512 MiB），应用前二次验签、经 `delta_app::backup::create_data_backup` 创建含 SHA-256 清单的数据根备份（不含 `credentials/`），记录窗口打开/托盘状态后以 `CREATE_BREAKAWAY_FROM_JOB` 启动静默安装器并退出；安装器完成后通过 `/RELAUNCH` + `--restore-args` 恢复启动状态。
- **开发版本机更新（D-36 / D-40）**：`delta-cli install-dev` 经控制管道请求保存退出、静默覆盖安装（不重建也不改写开始菜单快捷方式）并总以 `--background` 启动；当调用方位于作业对象中时对真实 `delta-dev` 先经 `explorer.exe`（`spawn_via_desktop_shell`）脱离作业启动，并用 `process_in_active_job` 核实常驻存活。

## 5. 并发、静音与恢复边界

- **进程与数据目录锁**：应用数据根由 `delta.lock`（`LockFileEx` 独占锁）保护，拿锁失败立即报错退出；设置文件（`settings/layout.json`、`settings/update.json`）采用原子写入，损坏时安全回退默认值。
- **前台无干扰约束（D-25）**：所有子进程经 `delta_app::process` 统一创建（`CREATE_NO_WINDOW`、`BELOW_NORMAL_PRIORITY_CLASS`、`SetErrorMode` 屏蔽崩溃框、`QuietJobObject` 随关闭收口进程树）；`clippy.toml` 禁止在助手模块外裸调 `std::process::Command::new`。
- **静态运行库与独立分发**：打包显式指定 `x86_64-pc-windows-msvc` + `+crt-static`，每次打包与门禁均执行有界 PE 普通/延迟导入审查，禁止外部 MSVC CRT DLL 依赖。

## 6. 未来业务重建扩展边界（待按需逐步引入）

后续在干净 NSH 外壳上逐步重建数据底座、资产账本、图表、训练与 AI 复盘时，遵循既有分层原则（具体逻辑模型与接口草案保留为 `draft`，参见 [数据模型](data-model.md)、[金融规则](financial-engine.md)、[统一接口](integration-contracts.md)、[AI 设计](ai-design.md)、[上下文状态](context-state-management.md)、[Rust 模型客户端](rust-model-client.md)）：

- 仅在出现真实消费者时按需新增领域 crate（如纯同步无 IO 的核心计算层、SQLite/行情数据平面层与窄模型客户端层）；
- 异步运行时（`tokio`/`reqwest`）继续收口在服务层内部，对 NSH 桌面视图暴露同步命令/查询与后台作业句柄（带超时、取消令牌与错误隔离），不将底层存储或供应商报文格式泄漏进 UI；
- 引入 SQLite 存储后，将更新前备份从当前文件级快照升级为 SQLite Backup API 事务一致性快照，并保持 `credentials/` 不入备份、所有路径遵循 D-26 通道隔离。
