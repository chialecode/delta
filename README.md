# DELTA

[![License](https://img.shields.io/badge/license-MIT-111111)](LICENSE)

**以本地自动化金融数据底座与个人资产账本为基础、以投资决策复盘为核心的桌面工作台。**

DELTA = **Delta + Evaluation + Ledger + Training + Analyzer**。

面向美股、ETF 和加密现货，目标是将多源行情与汇率同步、资产账本、交易笔记、历史训练与策略评估连接到同一套可追溯的数据快照上。按 [D-22](docs/decisions/confirmed-decisions.md)，产品代码采用 100% 纯 Rust，运行期不需要 Python、QuickJS 或 WebView2。

## 当前进度（D-43 纯 Rust NSH 干净桌面外壳重建基线，2026-12-08）

按 [D-43](docs/decisions/confirmed-decisions.md#d-43)（Issue [#64](https://github.com/chialecode/delta/issues/64)）与 [ADR-0004](docs/decisions/0004-nsh-clean-shell.md)，项目放弃此前基于 `gpui-kit` 的前端以及 M1/M2/M4/M5 业务代码，切换至纯 Rust **`longbridge/nsh`** + **`longbridge/nsh-longbridge`**，从一个干净的空白桌面页开始逐步重建产品能力。前期 M1～M5 验证记录保留在 [证据索引](docs/evidence/README.md) 中作为历史参考（`reference`），不再代表当前代码库已实现相应业务模块；进行中的工作见 [Issues](https://github.com/chialecode/delta/issues)。

- **当前已建立（3-crate 干净外壳 + 保留的 M3 工程基线）**：
  - `crates/delta-app`：安装身份与版本推算（`identity`、`version`）、通道数据目录隔离与独占锁（`paths`）、D-25 静音进程与窗口哨兵（`process`）、单实例互斥量与本通道控制管道（`instance`）、DPAPI 加密凭据文件（`credentials`，D-32）、Ed25519 签名在线更新客户端（`update`，内置公钥）、文件级更新前数据备份与恢复（`backup`）。
  - `crates/delta-desktop`（二进制 `delta`）：基于纯 Rust `nsh`（`0.8`，通过根 `[patch.crates-io]` 暂锁至 `0b172b6e`，待 `0.8.2` 发布）+ `nsh-longbridge`（`6a78f98b`）的干净空白桌面页，完整保留 Win32 系统托盘常驻、关闭最小化到托盘与更新重启窗口状态恢复（D-36 / D-37）、应用图标与 `VERSIONINFO` 资源、`settings/layout.json` 持久化、隐藏窗口 `--ui-smoke` 与 `--verification-resident` 门禁模式。
  - `crates/delta-cli`（二进制 `delta-cli`）：NSIS 3.13 按用户安装包构建与开发版更新（`package-build`、`install-dev`，D-39 / D-40）、签名发布工具（`release-keygen`、`release-build`、`release-verify`、`release-rehearse`）、控制管道与凭据命令（`control`、`credential`），以及 M3 阶段自动化门禁 `verify-stage --stage M3 --plan-version 1.0 --installer --ui-smoke`。
- **待逐步重建（目标定义与设计草案已保留）**：金融数据来源底座与账本核心（M1）、复盘工作台与只读 AI（M2）、K 线训练与训练工作台（M4/M5）、策略研究（M6）与扩展能力（M7），逐需求状态见 [traceability.json](docs/delivery/traceability.json)。早期 `v0.1.1` GitHub Release 与标签已按 [D-41](docs/decisions/confirmed-decisions.md#d-41) 移除，当前无公开正式版发布（每周 `Release Build Check` 工作流只做构建、签名校验与 7 天产物留存）。

## 本地运行

Windows 首发，工具链锁定 Rust `1.99.1`，需要 MSVC Build Tools。源码运行默认使用 `delta-dev` 通道隔离目录；下面示例把数据与文档输出全部放在忽略目录 `.local/`，不触碰本机已安装的 `delta` / `delta-dev`：

```powershell
$env:CARGO_BUILD_JOBS='4'
$env:CARGO_INCREMENTAL='0'
$env:DELTA_DATA_DIR=Join-Path (Get-Location) '.local/demo-data'
$env:DELTA_DOCUMENTS_DIR=Join-Path (Get-Location) '.local/demo-documents'
cargo run -p delta-desktop --bin delta
```

查看版本与构建元数据或 CLI 全部命令：

```powershell
cargo run -p delta-desktop --bin delta -- --build-info
cargo run -p delta-cli -- --help
```

保留的离线夹具说明见 [夹具来源](tests/fixtures/PROVENANCE.md)（当前仅保留 `tests/fixtures/release/v0.1.1/` 签名回归夹具）。

## 安装（Windows 10/11 x64）

正式版下载 `delta-setup-<版本>-x64.exe`，开发版用 `delta-dev-setup-<版本>-x64.exe`；双击即可为当前用户安装，不需要管理员权限。正式版装到 `%LOCALAPPDATA%\Programs\delta`，开发版装到 `%LOCALAPPDATA%\Programs\delta-dev`，两者可同时安装，应用数据分别位于 `%LOCALAPPDATA%\delta` 与 `%LOCALAPPDATA%\delta-dev`。安装向导默认简体中文，快捷方式：静默安装（无人参与）首次安装时创建开始菜单与桌面快捷方式；覆盖安装或自动更新时不重建也不改写开始菜单快捷方式（已删除则保持不存在，已存在则原样不动，[D-40](docs/decisions/confirmed-decisions.md#d-40)），桌面快捷方式保留已有、不新建（开发版例外：每次静默覆盖安装仍创建桌面快捷方式，提示有新版本，但不动开始菜单）；交互式安装时两者都在向导里可选（首次安装默认都勾选，覆盖安装时按现有快捷方式勾选）。升级时若应用正在运行，安装程序先经控制管道请求保存并退出；应用忙碌时安装中止且不做任何改动，从不强行结束进程。在“设置 → 应用 → 已安装的应用”卸载，只删除程序文件，应用数据、设置与备份都保留。

**SmartScreen 提示**：安装包没有 Authenticode 代码签名（[#17](https://github.com/chialecode/delta/issues/17)），Windows 可能显示“Windows 已保护你的电脑 / 未知发布者”。只在文件来自 DELTA 官方 GitHub Release 页面时，点“更多信息 → 仍要运行”。正式版的在线更新另用内置公钥校验 Ed25519 签名，签名、版本或通道不符的更新包一律不安装；这一点与 SmartScreen 提示无关。

正式版启动时最多每 24 小时检查一次 GitHub Releases，下载验签完成后由用户确认安装；安装前自动做数据根备份，备份失败则不安装。开发版不联网检查，开发者用 `cargo run -p delta-cli -- package-build` 生成 `delta-dev` 安装包（固定输出到仓库根的 `dist/delta-dev-setup-<版本>-x64.exe`，每个身份只保留最新一个；构建日志在 `.local/reports/m3/packages/`），再用 `cargo run -p delta-cli -- install-dev` 本机更新（运行中的开发版会被请求保存退出；安装后不论原来是否在运行，都以 `--background` 在托盘静默常驻、不抢焦点，D-36）。`package-portable-build` 仅供迁移诊断与测试。

## 文档导航

从 [文档导航](docs/README.md) 开始阅读。开发者和 AI 先读 [AGENTS](AGENTS.md)、[项目关键事实](docs/project-baseline.md) 与 [开发流程](docs/dev-rules/development-workflow.md)；进行中的工作与需要用户处理的事项在 [Issues](https://github.com/chialecode/delta/issues)。

- [ADR-0004：基于纯 Rust NSH 重建干净桌面外壳](docs/decisions/0004-nsh-clean-shell.md) 与 [2026-12-08 NSH PoC 证据](docs/evidence/2026-12-08-nsh-poc.md)：纯 Rust 依赖图、`+crt-static` PE 导入审查、`nsh-testing::Headless` 静音测试、1,000 根 K 线 `Canvas` 微基准与 Windows 上游缺口。
- [开源优先的技术选型](docs/engineering/technology-selection.md)：当前纯 Rust NSH 桌面外壳与 NSIS/Ed25519/DPAPI 平台栈，以及后续待重建业务栈。
- [系统架构](docs/design/system-architecture.md)：当前 3-crate NSH 干净外壳、Win32 托盘、单实例控制管道与自动更新架构，以及未来业务扩展边界。
- [产品需求](docs/requirements/product-requirements.md) 与 [实施路线与验收](docs/engineering/delivery-plan.md)：65 项 FR/NFR 与 33 项 AC 验收标准（当前实现状态见 [traceability.json](docs/delivery/traceability.json)）。
- 后续重建参考草案（`draft`）：[数据模型](docs/design/data-model.md)、[金融计算规则](docs/design/financial-engine.md)、[AI 设计](docs/design/ai-design.md)、[统一能力接口](docs/design/integration-contracts.md)。

## 协作与门禁

需求、缺陷与需要用户处理的事项在 [Issues](https://github.com/chialecode/delta/issues)；一个 issue 一个小 PR，CI 与独立审查通过后合并（[开发流程](docs/dev-rules/development-workflow.md#change-loop)、[审核口径](REVIEW.md)），开发中踩过的坑记在 [LESSONS](LESSONS.md)。上游与开源适配缺口在 [上游事项台账](docs/decisions/open-questions.md)。

```powershell
# 日常快速门禁
python scripts/quick_gate.py

# 完整 M3 安装、更新与 NSH 外壳门禁（需先用 python -B scripts/fetch_nsis.py 获取固定版本 NSIS 3.13）
$env:DELTA_GATE_JOBS='4'
cargo run -p delta-cli --locked -- verify-stage --stage M3 --plan-version 1.0 --installer --ui-smoke
```

门禁实际执行文档、diff、格式、Clippy、工作区测试、依赖许可、静态 CRT PE 导入审查、打包与隔离检查；日志和源码指纹保存在 `.local/reports/m3/`。M3 的 `--installer` 需要固定版本的 NSIS 3.13（`python -B scripts/fetch_nsis.py` 下载并核对 SHA-256，放到 Git 忽略的 `.local/tools/`），构建测试身份安装包并真实静默安装/升级/卸载 `delta-test` 与 `delta-dev-test`，从不触碰本机的 `delta` / `delta-dev`。静音与观测范围见 [质量门禁](docs/dev-rules/quality-gates.md)。

## 许可

项目自有源码和文档采用 [MIT](LICENSE)；第三方依赖保留各自的许可和通知（见 [第三方开源通知](THIRD-PARTY-NOTICES.txt) 与 [2026-12-08 NSH PoC 证据](docs/evidence/2026-12-08-nsh-poc.md)）。代码许可不授予任何行情数据的使用权，数据来源条款见 [技术选型](docs/engineering/technology-selection.md)。
