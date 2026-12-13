<div align="center">

<img src="crates/delta-desktop/assets/icon.svg" width="88" alt="DELTA">

# DELTA

### 100% 纯 Rust 原生桌面行情图表、数据工作台与投资复盘终端

**面向美股、ETF 与加密现货的本地优先数据底座、专业交互 K 线图表、个人资产账本与决策复盘工作台。**<br>
全项目采用 100% 纯 Rust 与静态 CRT（`+crt-static`），运行时零 Python、零 QuickJS、零 WebView2。<br>
当前 `main` 已落地基于 `longbridge/nsh` 的 **3 区沉浸式桌面工作台、OKX K 线图表进阶（标的列表 / 自定义指标 / 悬浮画线条）、双栏数据工作台、独立设置窗口与 `delta-cli kline`**，并保留完整的 M3 安全/签名更新/NSIS 安装基线。

[![License](https://img.shields.io/badge/license-MIT-111111)](LICENSE) [![CI](https://img.shields.io/github/actions/workflow/status/delta/ci.yml?label=CI&color=111111)](本地工程记录) [![Rust](https://img.shields.io/badge/Rust-1.100.0-111111)](#整体架构) [![UI](https://img.shields.io/badge/UI-longbridge%2Fnsh-111111)](#整体架构) [![Stage](https://img.shields.io/badge/stage-NSH_K--Line_Chart_Pro_%2B_M3-111111)](#当前进度与能力边界)<br>
![Windows](https://img.shields.io/badge/Windows_10%2F11_x64-0078D4?logo=windows&logoColor=white)

**[快速开始](#快速开始)** &nbsp;·&nbsp; **[上手指南](docs/guides/quick-start.md)** &nbsp;·&nbsp; **[CLI 与运维参考](docs/reference/cli-and-packaging.md)** &nbsp;·&nbsp; **[能力边界](#当前进度与能力边界)** &nbsp;·&nbsp; **[整体架构](#整体架构)** &nbsp;·&nbsp; **[文档索引](docs/README.md)** &nbsp;·&nbsp; **[更新日志](CHANGELOG.md)** &nbsp;·&nbsp; **讨论区** &nbsp;·&nbsp; **简体中文** · [English](README.en.md)

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/hero-shell-dark.png">
  <img src="docs/assets/hero-shell-light.png" width="880" alt="DELTA 3 区纯 Rust NSH K 线图表进阶预览：沉浸式 40pt 标题栏、左侧窄图标栏、可折叠本地标的列表、纯 Rust Canvas/Painter 交互蜡烛图与 MA/BOLL/MACD 自定义指标、可拖拽悬浮画线条与右侧图表设置抽屉">
</picture>

</div>

<br>

## 是否适合你？

DELTA（**Delta + Evaluation + Ledger + Training + Analyzer**）旨在把多源行情与汇率快照、专业本地 K 线分析、FIFO 资产账本、交易复盘笔记、历史 K 线训练与可审计只读 AI 收敛到一个本地优先的纯 Rust 桌面应用中，避免分散在网页、表格与不可追溯脚本之间。

- **100% 纯 Rust 原生与零运行库依赖（[D-22](docs/decisions/confirmed-decisions.md)）**：桌面端基于 `longbridge/nsh` + `longbridge/nsh-longbridge` 直接以纯 Rust `Canvas`/`Painter` 绘制交互式蜡烛图、技术指标与画线；发布产物经 `-C target-feature=+crt-static` 静态链接并通过纯 Rust PE 导入表审查，杜绝干净 Windows 缺 VC++ 运行库崩溃。
- **开箱可用的 OKX K 线图表进阶与双栏数据工作台（已落地）**：支持 OKX Public v5 现货/永续历史 K 线分页下载与一键增量更新、本地去重 CSV 存储、可折叠本地标的列表、自定义 MA/EMA/BOLL/Volume/MACD/RSI 指标配置、可拖拽悬浮画线条（水平线/趋势线/区间测距、80 色矩阵与透明度、5 种线型、锁定与跨周期同步）、双栏 Master-Detail 数据预览与同源 `delta-cli kline` 命令行工具。
- **生产级桌面运维与安全底座（已落地）**：双通道物理隔离、Win32 系统托盘与独立非模态设置窗口、Win32 DPAPI 通道熵加密凭据、Ed25519 签名更新客户端、防符号链接逃逸的更新前 SHA-256 快照备份、NSIS `3.13` 按用户免 UAC 安装器与零强杀优雅升级。

如果你想在 Windows 上直接使用纯 Rust 本地 K 线下载与专业图表分析工作台，或评估纯 Rust 原生桌面架构、签名更新与自动化门禁，当前 `main` 可直接编译运行；如果你需要完整的 FIFO 跨市场记账账本或只读 AI 复盘终端，相关 M1/M2/M4–M7 业务模块正按 [D-43](docs/decisions/confirmed-decisions.md#d-43) 路线逐步重建合入。

## 当前进度与能力边界

> 本仓库处于 D-43 纯 Rust NSH 架构上的业务重建期（已放弃旧 `gpui-kit` 前端；当前无公开 GitHub Release，前期历史记录归档于 [证据索引](docs/evidence/README.md)）。下表严格区分当前 `main` 已落地运行的 3-crate 能力与规划重建中的业务模块（逐需求追踪见 [traceability.json](docs/delivery/traceability.json)：62 项 `planned` / 3 项 `implemented`）：

| 能力域 | 状态 | 当前说明 |
| --- | :---: | --- |
| **3 区纯 Rust NSH 桌面工作台与 K 线图表进阶（`delta-desktop`）** | 已建立 | 沉浸式 `TitleBarStyle::Hidden` 40pt 标题栏、3 区工作台（左窄图标栏 / 中央主视图 / 可展开右侧抽屉与右图标栏）、独立非模态设置窗口；交互 K 线图表页（可折叠本地标的列表、8 周期切换、拖拽平移/滚轮缩放/十字线 OHLCV 读数、可自定义最多 12 条 MA/EMA 与 BOLL/Volume/MACD/RSI、可拖拽悬浮画线条含 80 色/透明度/5 线型/锁定/跨周期同步与精确坐标编辑）；双栏 Master-Detail 数据工作台（左侧下载面板、KPI 筛选栏、主表一键增量更新与 `candles.csv` OHLCV 预览表）；保留 Win32 托盘、`settings/layout.json` 原子持久化与无头几何/离屏 PNG 门禁 |
| **OKX 行情数据底座与平台安全核心（`delta-app`）** | 已建立 | `market_data` 模块（OKX Public v5 现货/永续历史 K 线分页拉取、限流退避、跨页保活取消、一键增量更新、本地去重原子存储与单周期 `drawings.json` / 跨周期 `synced_drawings.json` 持久化）；编译期身份与版本推算、双通道路径隔离与 `delta.lock`、D-25 静音进程与窗口哨兵、单实例互斥量与同 SID 命名管道、D-32 Win32 DPAPI 通道熵凭据、D-41 Ed25519 签名更新与文件级备份 |
| **行情 CLI、打包签发与 M3 自动化门禁（`delta-cli`）** | 已建立 | `kline` 子命令（`download` / `update` / `list` / `read` / `delete` / `symbols`）直接复用 `delta_app::market_data`；NSIS `3.13` 按用户安装构建与本机开发版更新（`package-build` / `install-dev`）、Ed25519 签发与验签演练（`release-keygen\|build\|verify\|rehearse`）、控制管道与凭据命令、`+crt-static` PE 导入表审查与 `verify-stage --stage M3` |
| **美股/ETF 多源行情与 SQLite FIFO 账本（M1）** | 规划重建 | 美股/ETF 日线与汇率快照、公司行动、FIFO 成本账本与多源对账，按 [ADR-0004](docs/decisions/0004-nsh-clean-shell.md) 逐步重建 |
| **复盘工作台与只读 AI 证据问答（M2）** | 规划重建 | 期间损益分解、交易笔记、Rust 双协议模型客户端与作用域冻结的只读工具网关 |
| **K 线复盘训练、策略研究与扩展（M4–M7）** | 规划重建 | 历史可见性截断 K 线训练、练习账户分析、策略回测与扩展能力（[实施路线](docs/engineering/delivery-plan.md)） |

## 快速开始

**1 · 环境准备与隔离源码运行**

```powershell
git clone 本地工程记录
cd delta
$env:CARGO_BUILD_JOBS='4'; $env:CARGO_INCREMENTAL='0'
$env:DELTA_DATA_DIR=Join-Path (Get-Location) '.local/demo-data'
$env:DELTA_DOCUMENTS_DIR=Join-Path (Get-Location) '.local/demo-documents'
cargo run -p delta-desktop --bin delta                             # 启动隔离的 3 区纯 Rust NSH 桌面工作台
```

<sub>前置条件：Windows 10/11 x64、Rust `1.100.0`（由 `rust-toolchain.toml` 自动锁定）、MSVC Build Tools 与 Python `3.12+`（仅用于仓内门禁脚本，运行时零 Python 依赖）。本地打包、SmartScreen 与备份恢复细则见 [快速上手指南](docs/guides/quick-start.md)；卸载通过系统“已安装的应用”完成，用户数据默认保留。</sub>

**2 · 行情 CLI 与常用门禁速览**

```powershell
cargo run -p delta-cli -- kline download --symbol BTC-USDT --market spot --timeframe 15m --range 7d  # 拉取 OKX 历史 K 线
cargo run -p delta-cli -- kline update --symbol BTC-USDT --market spot --timeframe 15m               # 增量补齐最新 K 线
cargo run -p delta-cli -- kline list                                                                 # 查看本地数据集摘要
cargo run -p delta-desktop --bin delta -- --build-info             # 查看版本、安装身份与源码指纹
python -B scripts/quick_gate.py                                    # 运行日常快速质量门禁（文档/格式/单测/按需 Cargo）
cargo test -p delta-desktop --test uishots --locked                # 运行 NSH 无头几何断言与离屏 PNG 渲染校验
```

## 整体架构

当前工作区收敛为清晰的 **3-crate 单向依赖拓扑**（文件级目录清单的唯一事实源见 [仓库地图](docs/dev-rules/repo-map.md)，桌面外壳机械守卫禁止回引废弃或后端 crate）：

```mermaid
flowchart LR
  Desktop["crates/delta-desktop (delta.exe)<br/>3 区 NSH 工作台 · K 线图表进阶 · 双栏数据工作台 · 独立设置窗 · Win32 托盘"] --> App["crates/delta-app<br/>market_data (OKX/CSV/画线) · identity · paths · instance · dpapi · ed25519 · backup"]
  Cli["crates/delta-cli (delta-cli.exe)<br/>kline · package-build · install-dev · release-* · control · verify-stage"] --> App
  App --> Data["本地通道隔离目录<br/>%LOCALAPPDATA%\\delta[-dev]/{market_data,settings,credentials} + delta.lock"]
  Cli --> Installer["NSIS 3.13 按用户安装器<br/>+crt-static 零外部 CRT PE 导入审查"]
```

## 核心功能

### 3 区纯 Rust NSH 工作台、K 线图表进阶与双栏数据工作台

`delta-desktop` 采用纯 Rust `nsh` + `nsh-longbridge` 驱动沉浸式标题栏主窗口与独立非模态设置窗口，UI 与 `delta-cli kline` 共享 `delta_app::market_data` 同一本地数据平面与通道隔离契约。

<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/data-workbench-dark.png">
  <img src="docs/assets/data-workbench-light.png" width="840" alt="DELTA 双栏 Master-Detail OKX K 线数据工作台预览：左侧可折叠现货/永续下载配置面板（2x4 周期与 2x2 日期网格），右侧 KPI 筛选栏、本地数据集主表一键增量更新与真实 candles.csv OHLCV 明细预览表">
</picture>
</div>

| 模块 | 已落地能力 |
| :-- | :-- |
| **3 区工作台与独立设置窗** | 沉浸式 40pt 可拖拽标题栏（`TitleBarStyle::Hidden`，原生 Win11 控制按钮与深浅色同步）、左窄图标栏（图表/数据/快捷切主题/设置）、可展开右侧抽屉（页面专属工具 + 全局本地数据）、独立非模态设置窗口（`外观与主题` / `窗口与托盘` / `图表显示` / `数据与关于`）与 `WorkspaceState` 实时同步 |
| **交互 K 线图表进阶（`ChartPage`）** | 可折叠本地标的列表（搜索、现货/永续筛选、涨跌色同步与一键切图）；纯 Rust `Canvas`/`Painter` 渲染蜡烛图，支持 8 周期切换、拖拽平移、光标锚定滚轮缩放、悬停十字线与实时 OHLCV 读数；自定义主图 MA/EMA（最多 12 条，周期 `1..=2000`、自定义颜色与线宽）与 BOLL，副图 Volume / MACD / RSI 样式与参数面板；可拖拽悬浮画线条支持水平线、趋势线、区间测距、10×8 80 色矩阵 + 透明度、1–4px 线宽、5 种线型、锁定、跨周期同步（`synced_drawings.json`）与精确坐标编辑弹窗 |
| **双栏数据工作台（`DataPage`）** | 左侧可折叠 OKX Public v5 现货/永续下载面板（支持跨页保活后台下载与中途取消、在线标的拉取、2×4 周期与 2×2 日期网格）；右侧 KPI 筛选条、本地数据集主表（一键增量更新 / 打开图表 / 删除）与 Detail 真实 `candles.csv` OHLCV 预览表（最新 50 条 / 最早 50 条） |
| **托盘、容错与无头验证** | 关闭默认最小化到 Win32 系统托盘、`settings/layout.json` 原子写入与坏档自愈、`nsh-testing::Headless` 多视口亮暗主题几何断言、Direct2D 离屏 PNG 渲染校验与 `--ui-smoke` 0 可见窗口冒烟 |

### Windows 安装、升级与 Ed25519 验签契约

`delta-cli` 内置纯 Rust PE 导入表静态解析器与完整更新演练流水线，配合零依赖 Python 门禁脚本构成变更范围裁剪与每周只读发布检查闭环（全量参数与退出码见 [CLI 与运维参考](docs/reference/cli-and-packaging.md)）。

| 维度 | 契约行为 |
| --- | --- |
| **按用户免 UAC 安装** | NSIS `3.13` 固定版本编译（`!if "${NSIS_VERSION}" != "v3.13"` 强拦），安装至 `%LOCALAPPDATA%\Programs\<identity>`，目标目录含其他程序 `Uninstall.exe` 时拒绝覆盖（退出码 `7`） |
| **快捷方式策略（[D-40](docs/decisions/confirmed-decisions.md#d-40)）** | 静默首次安装创建开始菜单与桌面快捷方式；静默覆盖升级永不重建或改写开始菜单快捷方式；开发版静默覆盖安装保留桌面快捷方式更新提示 |
| **零强杀优雅升级** | 安装器检测运行中实例时经同 SID 控制管道发送 `quit-for-update` 并最多等待 35 秒；忙碌、超时或写占时安全中止（退出码 `3`/`4`/`5`/`8`），绝不强杀进程 |
| **SmartScreen 与 Ed25519 分离** | 安装包无 Authenticode 代码签名（旧记录 17）；正式版在线更新独立通过编译内置公钥校验 Ed25519 签名、版本与通道，篡改或跨通道包一律拒装（离线夹具见 [PROVENANCE.md](tests/fixtures/PROVENANCE.md)） |

<details>
<summary><b>展开查看：现行 CLI 子命令与关键环境变量速览</b></summary>
<br>

| 子命令 / 环境变量 | 说明 |
| --- | --- |
| `delta-cli kline download\|update\|list\|read\|delete\|symbols` | 与桌面端共享 `delta_app::market_data`，拉取/增量更新/查询/读取/删除 OKX 现货与永续历史 K 线及标的列表 |
| `delta-cli package-build` / `install-dev` | 构建固定 NSIS `3.13` 按用户安装包（含 `+crt-static` PE 审查）并静默更新本机 `delta-dev` 至托盘 |
| `delta-cli release-keygen\|build\|verify\|rehearse` | 生成 Ed25519 密钥、构建签名更新包、核验签名及在隔离 `delta-test` 身份演练升级与篡改拒装 |
| `delta-cli control focus\|quit-for-update` | 经同 SID 命名管道请求运行中实例聚焦或保存后优雅退出（超时/忙碌绝不强杀） |
| `delta-cli credential set\|get\|delete` | 经 Win32 DPAPI 读写按通道熵隔离的加密凭据（写入强制 `--stdin`，读取不回显明文） |
| `delta-cli verify-stage --stage M3 --plan-version 1.0` | 执行完整 M3 阶段门禁并记录源码指纹与报告至 `.local/reports/m3/` |
| `DELTA_DATA_DIR` / `DELTA_DOCUMENTS_DIR` | 将运行数据与文档目录重定向至隔离路径（避免触碰已安装通道） |
| `DELTA_EXPORT_DOCS_SHOTS=1` / `DELTA_GATE_JOBS` | 导出双主题 Direct2D 离屏工作台 PNG / 控制完整门禁并发构建数 |

完整子命令、全部环境变量与 NSIS 退出码请查阅 [CLI 与打包运维参考](docs/reference/cli-and-packaging.md)。

</details>

### 两级质量门禁与本地验证

仓库采用“日常快速门禁 + 完整阶段门禁”两级机制（[质量门禁规范](docs/dev-rules/quality-gates.md)），所有自动化检查默认强制遵守 D-25 静音低优先级约束（零弹窗、零抢焦点、不触碰已安装的 `delta` / `delta-dev`）：

| 门禁命令 | 适用时机与覆盖范围 |
| --- | --- |
| `python -B scripts/quick_gate.py` | 日常开发与提交前（目标 ≤ 5 分钟）：执行 `check_docs.py`、`git diff --check`、`cargo fmt --check`、按变更范围触发 Python 脚本与工作流契约单测、反向依赖裁剪的 `cargo clippy` 与 `cargo test` |
| `python -B scripts/capture_docs_shots.py` | 桌面工作台、图表或主题令牌变更时：运行 `delta-desktop` 无头几何断言并重新导出与校验 `docs/assets/{hero-shell,data-workbench}-{light,dark}.png` |
| `cargo run -p delta-cli --locked -- verify-stage --stage M3 --plan-version 1.0 --installer --ui-smoke` | 发布前及改动打包/安装/更新/签名链路时：先经 `python -B scripts/fetch_nsis.py` 校验拉取 NSIS `3.13`，运行静态 CRT PE 导入表审查、隔离测试身份静默安装升级卸载演练与隐藏窗口 `--ui-smoke` |
| `python -B scripts/deps.py --audit` | 依赖升级与每周只读 `Release Build Check`：基于 `Cargo.lock` 查询 OSV（RustSec）漏洞，结合 `scripts/deps-exceptions.json` 校验到期日（[D-44](docs/decisions/confirmed-decisions.md#d-44) 每日跟进最新稳定版，无发布等待期） |
| `python -B scripts/generate_icon.py --check` | 品牌图标资产变更时：校验 `icon.svg`、`icon-dev.svg`、`icon.ico`、`icon-dev.ico` 与确定性生成器逐字节一致 |

### 现行已验证核心技术栈

全部生产与构建依赖锁定于根目录 `Cargo.toml` / `Cargo.lock`（15 项宽松许可白名单，由 `scripts/collect_third_party_licenses.py` 与 `scripts/deps.py --audit` 守护）：

| 维度 | 当前锁定组件 |
| --- | --- |
| **工具链与语言** | Rust `1.100.0`（`rust-toolchain.toml`、`edition = "2021"`），`+crt-static` 静态链接 |
| **原生 UI 与系统集成** | `longbridge/nsh`、`longbridge/nsh-longbridge`、`windows-sys 0.61.2`、`winresource 0.1` |
| **网络、加密与归档** | `tokio 1.54.1`、`reqwest 0.13.5`、`ed25519-dalek 3.0`、`sha2 0.11`、`zip =9.9.0` |
| **安装器与治理脚本** | NSIS `3.13`（SHA-256 校验拉取）、Python `3.12+` 标准库门禁与工作流契约单测 |

## 文档导航

| | |
| :-- | :-- |
| **[快速上手指南](docs/guides/quick-start.md)** | Windows 环境准备、隔离源码运行、OKX K 线下载与图表体验、NSIS `3.13` 本地打包与备份恢复 |
| **[CLI 与打包运维参考](docs/reference/cli-and-packaging.md)** | `delta` 标志、`delta-cli kline` 与打包全量子命令、`DELTA_*` 环境变量、DPAPI 与命名管道契约 |
| **[文档总导航](docs/README.md)** | 按“用户与运维文档”及“架构与开发正本”双区组织的全仓总索引 |
| **[ADR-0004 与系统架构](docs/decisions/0004-nsh-clean-shell.md)** | 纯 Rust NSH 架构决议、[系统架构](docs/design/system-architecture.md) 与唯一目录清单 [仓库地图](docs/dev-rules/repo-map.md) |
| **[需求、路线与逐需求追踪](docs/requirements/product-requirements.md)** | 65 项 FR/NFR、[实施路线与 AC-01–AC-33](docs/engineering/delivery-plan.md) 与 [traceability.json](docs/delivery/traceability.json) |
| **[开发者与 Agent 入口](AGENTS.md)** | [项目关键事实](docs/project-baseline.md)、[质量门禁](docs/dev-rules/quality-gates.md)、[审核口径](REVIEW.md) 与 [教训记录](LESSONS.md) |

<details>
<summary><b>展开查看：后续业务重建目标设计草案（<code>draft</code>，尚未合入当前 <code>main</code>）</b></summary>
<br>

- [数据模型设计](docs/design/data-model.md) — 资产账本、行情快照与不可变事件存储目标模型
- [金融计算与模拟规则](docs/design/financial-engine.md) — FIFO 成本法、十进制精度、多币种与历史可见性截断规则
- [统一能力与适配接口](docs/design/integration-contracts.md) — NSH 桌面、CLI 与只读 AI 共享的统一能力信封契约
- [AI 分析设计](docs/design/ai-design.md) 与 [Rust 模型客户端](docs/design/rust-model-client.md) — 双协议 SSE 客户端、作用域冻结与只读工具白名单

</details>

## 数据、安全与隐私

| 身份 / 通道 | 程序安装目录 | 应用数据根目录 | 隔离与边界说明 |
| --- | --- | --- | --- |
| **正式版（`delta`）** | `%LOCALAPPDATA%\Programs\delta` | `%LOCALAPPDATA%\delta` | 独立互斥量、命名管道、DPAPI 通道熵、`market_data/` 与 `delta.lock` 独占锁 |
| **开发版（`delta-dev`）** | `%LOCALAPPDATA%\Programs\delta-dev` | `%LOCALAPPDATA%\delta-dev` | 与正式版同机并存互不读写，不联网检查更新 |
| **源码运行 / 测试身份** | 未安装或临时演练目录 | `.local/` 或隔离临时目录 | 源码构建与 `delta-test` / `delta-dev-test` 绝不触碰真实通道数据 |

- **零明文凭据（D-32 Win32 DPAPI）**：凭据文件经 `CryptProtectData`（`CRYPTPROTECT_UI_FORBIDDEN`）绑定通道与槽位专属熵加密，敏感缓冲区使用内存零化（`compiler_fence(SeqCst)`），日志与终端输出统一执行脱敏与 C0/C1 控制字符转义。
- **签名更新与防逃逸备份（[D-41](docs/decisions/confirmed-decisions.md#d-41)）**：安装更新前强制执行数据目录 SHA-256 文件级快照备份，**显式排除 `credentials/`** 并逐段校验路径链无符号链接/Junction 逃逸，备份失败则强阻更新；卸载仅删除程序文件，完整保留用户数据与备份。
- **安全漏洞上报**：如发现凭据、更新签名或路径隔离隐患，请按 [`SECURITY.md`](SECURITY.md) 私密报告。

<a id="许可"></a>
## 参与贡献与许可证

- 外部问题交流与功能建议请前往 **GitHub Discussions**；协作者提交流程、Conventional Commits、DCO `Signed-off-by` 签名与独立审查规则见 [`CONTRIBUTING.md`](CONTRIBUTING.md) 与 [`REVIEW.md`](REVIEW.md)。
- 仓库每周一在 `main` 上执行只读 `Release Build Check`（无新提交的空闲周仅跑轻量文档、单测与 OSV 漏洞审计，不自动创建 GitHub Release 或 Tag）。
- 项目自有源码与文档采用 **[MIT](LICENSE)** 许可证；第三方依赖许可与归属声明见 [`THIRD-PARTY-NOTICES.txt`](THIRD-PARTY-NOTICES.txt)。代码许可不授予任何行情数据的使用或再分发权，数据来源条款见 [技术选型](docs/engineering/technology-selection.md)。
