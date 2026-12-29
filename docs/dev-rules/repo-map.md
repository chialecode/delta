# 仓库地图

当前实际目录以 `main` 上的现场文件为准。项目已按 [D-43](../decisions/confirmed-decisions.md#d-43)（旧记录 64）与 [ADR-0004](../decisions/0004-nsh-clean-shell.md) 剥离前期基于 GPUI 的 M1/M2/M4/M5 业务代码，收敛为纯 Rust NSH 干净桌面外壳 + 保留的 M3 安装/更新/托盘/静音门禁 3-crate 基线；前期 M1～M5 阶段报告保留在 `docs/evidence/` 作为历史 `reference`，进行中的工作见 [工作记录](worklog.md)。

| 已有路径 | 责任 |
| --- | --- |
| 根 Markdown（`README.md`、`README.en.md`、`CHANGELOG.md`、`AGENTS.md`、`CONTRIBUTING.md`、`REVIEW.md`、`LESSONS.md`、`SECURITY.md`、`DESIGN.md`、`CLAUDE.md`） | 中英双语产品入口、更新日志、开发/审核/安全/设计入口与开发教训 |
| `docs/guides`、`docs/reference`、`docs/assets` | 用户与运维上手指南、CLI 与打包参考及经无头管线导出的双主题工作台静态图 |
| `docs/requirements` | 稳定 FR/NFR 需求正本（全部 65 项编号保持不变） |
| `docs/design` | 当前 NSH 外壳与平台架构（`system-architecture.md`）、交互与托盘（`interaction-and-workflows.md`），以及 6 份后续重建业务设计草案（`draft`） |
| `docs/engineering` | 技术选型（`technology-selection.md`）、实施路线和 33 项 AC 定义（`delivery-plan.md`） |
| `docs/governance` | 文档权威与 Gen-2 自动化治理政策（`documentation-policy.md`；原手工登记表已退役至 Git 历史） |
| `docs/dev-rules`、`docs/design-rules`、`docs/product-rules` | 工程、UI、产品与本地参考约束 |
| `docs/decisions` | 已确认决定（D-01～D-44）、ADR-0001～0004、上游事项台账（含 `OSS-13`～`OSS-17`） |
| `docs/delivery`、`docs/evidence`、`docs/templates` | 需求追踪（`traceability.json`）与当前 M3 用例清单（`m3-stage-cases.json`）、带日期的 PoC 证据与历史阶段报告、模板 |
| `scripts`、`.github`、`.githooks` | 本地 `pre-push` 门禁（`.githooks/pre-push`，跑 `quick_gate.py --base origin/main`）、文档门禁（`check_docs.py`）、构建期逐包许可收集与回归（`collect_third_party_licenses.py`、`test_collect_third_party_licenses.py`）、CI/Release Build Check/分支保护配置 |

## 当前 3-Crate 工作区与依赖边界（D-43 已建立）

| 路径 | 所有权和依赖约束 |
| --- | --- |
| `crates/delta-app` | 共享纯 Rust 平台、行情数据与生命周期库：`build.rs`（编译期校验 `DELTA_VERSION`/`DELTA_IDENTITY`/`DELTA_CHANNEL`/`DELTA_SOURCE_FINGERPRINT`）、`identity.rs`（安装身份与构建元数据）、`version.rs`（Git 标签版本推算）、`paths.rs`（D-26 通道目录解析、隔离校验与 `delta.lock` 独占锁）、`process.rs`（D-25 静音进程助手、`QuietJobObject`、窗口哨兵与桌面外壳脱离启动）、`instance.rs`（单实例互斥量与同会话/同 SID 校验的命名管道 `focus`/`quit-for-update`）、`credentials.rs`（D-32 数据目录内 DPAPI 加密凭据文件）、`update.rs`（Ed25519 签名更新客户端与内置公钥 `release-signing-key.json`）、`backup.rs`（纯文件级更新前数据根快照与 SHA-256 清单恢复）、`market_data/`（`types.rs`、`okx.rs`、`store.rs`、`service.rs`：OKX Public v5 现货/永续历史 K 线分页下载与增量更新、限流退避、取消、标的列表摘要指标，以及按通道隔离的 `market_data/` 原子去重存储与单周期 `drawings.json` / 跨周期同步 `synced_drawings.json` 画线持久化）、`error.rs`（结构化错误信封）与 `sha256_file`。零 UI 依赖 |
| `crates/delta-desktop` | 二进制 `delta`：基于纯 Rust `nsh`（`0.8`，经根 `[patch.crates-io]` 暂锁 `0b172b6e` 至 `0.8.2` 发布，`default-features = false`）+ `nsh-longbridge`（`6a78f98b`）的 3 区桌面工作台外壳与首期行情页面：`shell.rs`（主窗口、独立非模态设置窗口与静音烟雾入口）、`titlebar.rs`（`TitleBarStyle::Hidden` 沉浸式可拖拽标题栏与原生标题按钮留白）、`settings_window.rs`（带左侧分类导航的独立设置窗口）、`workspace.rs`（左侧窄图标栏、中央页面主区、可展开右侧栏抽屉与页面专属/全局图标栏）、`state.rs`（共享响应式 `WorkspaceState` 与工作台级下载/增量更新轮询控制器）、`icons.rs`（内置线性 SVG 图标与线宽/线型预览）、`data_page/`（`mod.rs`、`filters.rs`、`download.rs`、`datasets.rs`、`preview.rs`：双栏 Master-Detail K 线数据工作台、筛选下载、本地数据集管理与真实 OHLCV 预览表）与 `chart_page/`（`mod.rs`、`header.rs`、`watchlist.rs`、`indicators.rs`、`indicator_panel.rs`、`drawings.rs`、`drawing_toolbar.rs`、`viewport.rs`、`renderer.rs`：纯 Rust `Canvas`/`Painter` 交互 K 线图表、可折叠标的列表、可自定义 MA/EMA/BOLL/MACD/RSI 指标与配置面板、可拖拽悬浮画线条与跨周期画线、概览/显示侧栏）；同时保留 Win32 `Shell_NotifyIconW` 系统托盘线程与深浅色标题栏同步（`tray.rs`，D-36/D-37）、单实例管道控制桥接/保存退出序列/更新编排（`lifecycle.rs`）、`settings/layout.json` 原子读写与损坏回退（`settings.rs`）、`--ui-smoke` 与 `--verification-resident` 门禁模式；`assets/icon.svg` / `icon.ico` 与 `icon-dev.svg` / `icon-dev.ico` 由 `scripts/generate_icon.py` 确定性生成，`build.rs` + `winresource` 按身份写入图标与 `VERSIONINFO`（MIT 版权）。只依赖 `delta-app` 及 NSH 视图层 |
| `crates/delta-cli` | 二进制 `delta-cli`：纯 Rust 命令行与验证入口，提供 `kline`（`kline_cmd.rs`：`download`、`update`、`list`、`read`、`delete`、`symbols`，复用 `delta_app::market_data`），并保留 `credential`、`control`、`install-release`、`package-build`（NSIS `setup.exe`）、`package-portable-build`（迁移诊断）、`installer-build`、`release-keygen`、`release-build`、`release-verify`、`release-rehearse` 与 `verify-stage --stage M3`；`installer/delta.nsi` 为 NSIS 3.13 按用户安装器模板（D-39 / D-40）；`verify_common.rs` 与 `verify_m3.rs` 负责源码指纹、静音门禁与测试身份安装/更新/NSH `--ui-smoke` 验证 |
| `THIRD-PARTY-NOTICES.txt` | 由 `python scripts/collect_third_party_licenses.py --write` 基于当前 3-crate `Cargo.lock` 生成的第三方开源通知清单，涵盖 `nsh`/`nsh-longbridge`（Apache-2.0）、全部宽松许可依赖（含 D-43 新增白名单 `Apache-2.0 WITH LLVM-exception` 与 `CDLA-Permissive-2.0`）与 NSIS 3.13 `zlib/libpng` 许可声明 |
| `release-keys/` | `release-signing-key.json` 仓库公钥镜像，由 `delta-app::update` 单元测试与编译内置 `crates/delta-app/src/release-signing-key.json` 强校验逐字节一致（私钥绝不入库） |
| `tests/fixtures` | 当前仅保留 `tests/fixtures/release/v0.1.1/`（`latest.json`、`delta-setup-0.1.1-x64.exe.sig`）作为内置公钥签名兼容离线回归夹具（对应历史 GitHub Release 与标签已按 [D-41](../decisions/confirmed-decisions.md#d-41) 移除）及来源说明 `PROVENANCE.md`；前期业务夹具随 D-43 移出当前树，归档于 Git 历史 |
| `scripts/` | 标准库 Python 工具：`check_docs.py`（文档门禁）、`collect_third_party_licenses.py`（许可收集）、`generate_icon.py`（图标生成）、`capture_docs_shots.py`（无头 NSH 几何断言与双主题截图导出/校验）、`clean_artifacts.py`（构建产物清理，见 [构建产物](local-files-and-references.md#build-artifacts)）、`quick_gate.py`（日常快速门禁，见 [两级门禁](quality-gates.md#gate-tiers)）、`deps.py`（依赖盘点与漏洞审计，D-35，例外见 `deps-exceptions.json`）、`fetch_nsis.py`（固定版本 NSIS 3.13 下载与校验）、`release.py`（每周 `Release Build Check` 版本计划与签名产物打包，`test_release.py`） |
| `.local`、`target`、`dist` | 忽略的隔离测试数据、历史备份 bundle 与构建产物；`dist/` 只放每个身份最新的安装包 |

实施阶段只创建当前有实际消费者的 crate 与模块；后续重建金融数据、账本、图表、训练与 AI 能力时再按需引入对应模块或 crate。前期 `delta-core`、`delta-data`、`delta-model` 与 `m{1,2,4,5}-stage-cases.json` 已按 D-43 移出当前树，可通过 Git 历史回看。
