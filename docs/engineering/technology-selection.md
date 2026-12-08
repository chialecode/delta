# DELTA 技术栈与通用能力比较

版本 2.0 · 2026-12-08 · 按 [D-43](../decisions/confirmed-decisions.md#d-43)（Issue [#64](https://github.com/chialecode/delta/issues/64)）与 [ADR-0004](../decisions/0004-nsh-clean-shell.md)，桌面框架由前期 `gpui-kit` 切换为纯 Rust **`longbridge/nsh`** + **`longbridge/nsh-longbridge`**，同时保持 **D-22 100% 纯 Rust 实现** 与 **M3 Windows 打包/安装/签名更新/托盘工程栈**。详细实测见 [2026-12-08 NSH PoC 证据](../evidence/2026-12-08-nsh-poc.md)；前期业务调研保留作历史参考（[2026-11-07 调研报告](../evidence/2026-11-07-stack-and-data-research.md)、[2026-11-07 上游快照](../evidence/2026-11-07-upstream-snapshot.json)、[2026-09-26 调研报告](../evidence/2026-09-26-technology-research.md)）。

## 1. 当前生效栈：100% 纯 Rust NSH 桌面外壳与 Windows 平台基线（D-43）

1. **全项目 100% 纯 Rust 实现（D-22）**：
   - 运行期零 Python、零 QuickJS/WebView2、零外部 C/C++ 运行期动态库。
   - 当前工作区收敛为 3 个 crate：`crates/delta-app`（平台/身份/路径/静音进程/单实例 IPC/凭据/签名更新/文件级备份）、`crates/delta-desktop`（NSH 干净空白外壳与 Win32 托盘/生命周期）与 `crates/delta-cli`（NSIS 3.13 打包、开发版更新、签名发布与 M3 门禁）。
2. **纯 Rust 桌面框架（D-43 / ADR-0004，替代 D-21 的 `gpui-kit`）**：
   - **`longbridge/nsh`**：依赖 `nsh-core`（`default-features = false`, `features = ["svg"]`）、`nsh-base`（`default-features = false`, `features = ["plot"]`）、Windows 平台后端 `nsh-platform-windows`（`default-features = false`, `features = ["plot", "svg"]`），测试使用 `[dev-dependencies]` 的 `nsh-engine` 与 `nsh-testing`（`default-features = false`）。因 `nsh-longbridge` 依赖 `main` API（`input_modality`、`Dialog::auto_focus`），根 `Cargo.toml` 暂以 `[patch.crates-io]` 将 `nsh-*` 指向 `rev 0b172b6e3a3145dc55602dd3ef4302f026080b80`（声明 `version = "0.8"`），待 crates.io 发布 `nsh 0.8.2` 后移除（`OSS-13`）。
   - **`longbridge/nsh-longbridge`**：`0.1.0`，Git 锁定 `rev 6a78f98b9c0a4512fb77a9c0b7924a712e85fdcd`（Apache-2.0，待 crates.io 发布后迁移，`OSS-14`），提供主题令牌（`provide_theme_scope`）与标准组件原语。
   - **纯 Rust 实测基线**（Rust `1.99.1`、`x86_64-pc-windows-msvc`、`+crt-static`）：活动 Win64 依赖图 232 crate（225 运行期），`0` 个 `cc`/`rquickjs`/`onig`/`webview2`/`ring`/原生 `links` 库；冷构建 `172.35s`，可执行体积 `16.06 MiB`，仅导入 28 个内置 Windows 系统 DLL、0 个延迟导入 DLL、0 个外部 MSVC CRT DLL；`nsh-testing::Headless` release `0.01s`、`0` 可见窗口；1,000 根 K 线 `Canvas` 微基准 release `p50 = 0.092ms`、`p95 = 0.127ms`。
3. **当前生效的平台、安装、签名与安全栈（保留自 M3 / D-32 / D-36～D-42）**：

| 能力 | 选定方案 | 来源与许可边界 |
| --- | --- | --- |
| 桌面框架与组件 | `nsh`（`0.8` patched `0b172b6e`）+ `nsh-longbridge`（`6a78f98b`） | Apache-2.0；`default-features = false` 仅开纯 Rust 特性；上游缺口见 `OSS-13`～`OSS-17` |
| UI 无头测试与画布验证 | `nsh-testing::Headless` + `Painter::render(size, RenderOptions)` | Apache-2.0；0 可见窗口、不抢焦点（D-25）；不启用拉入 QuickJS/WebView2 的 `dev` 特性（`OSS-16`） |
| Windows 系统托盘与进程静音 | Win32 `windows-sys`（`Shell_NotifyIconW`、`TaskbarCreated`、`WM_ENDSESSION`、`QuietJobObject`、`EnumWindows`） | MIT OR Apache-2.0；与 NSH `QuitMode::Explicit` / `close_on_press = Some(false)` 配合；`AppOptions::single_instance = false` 以保留 DELTA 自有命名管道单实例协议 |
| 凭据存储（D-32） | 数据目录内 DPAPI（`CryptProtectData`）加密文件 | `windows-sys`（MIT OR Apache-2.0）；不用 Windows 凭据管理器，不进备份与日志 |
| 安装程序（D-39 / D-40） | **NSIS 3.13** 按用户安装（`RequestExecutionLevel user`、中文界面、zlib 压缩）；`winresource` 写图标与 `VERSIONINFO`；`semver` 版本比较；`ed25519-dalek` 更新签名；`reqwest`（`native-tls`、`gzip`）下载 | `scripts/fetch_nsis.py` 固定官方 `nsis-3.13.zip`（SHA-256 `ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8`），解压至 `.local/tools/nsis-3.13/`；`delta.nsi` 校验 `NSIS_VERSION` 且 `makensis -WX`。NSIS 外壳、System/nsExec 插件与 zlib 模块均为 zlib/libpng 许可（禁用 CPL-1.0 LZMA 与 bzip2 模块）；`winresource` MIT、`semver` MIT OR Apache-2.0、`ed25519-dalek` BSD-3-Clause |
| 静态运行库与 PE 审查 | 显式目标 `x86_64-pc-windows-msvc` + `+crt-static`（覆写 `CARGO_ENCODED_RUSTFLAGS`） | 构建与门禁有界解析普通与延迟 PE 导入，保存 `binary-imports.json`，拒绝 `vcruntime*`/`msvcp*`/`msvcr*`/`concrt*` |
| 第三方许可白名单（D-42 / D-43） | 15 项宽松许可白名单（见 [开源与架构规则](../dev-rules/architecture-and-open-source.md#license-whitelist)） | 在原 13 项基础上，D-43 新增 `Apache-2.0 WITH LLVM-exception`（运行期 `winx`）与 `CDLA-Permissive-2.0`（仅 dev 的 `webpki-roots`/`webpki-root-certs`）；全量 0 copyleft，构建期由 `scripts/collect_third_party_licenses.py` 打包逐包通知 |

## 2. 后续业务重建目标选型草案（待按需引入，当前未编入工作区）

以下为前期调研并保留作后续逐步重建参考的纯 Rust 候选方案；在真正消费前不加入 `Cargo.toml`（符合 [仓库地图](../dev-rules/repo-map.md)“只创建当前阶段有实际消费者的 crate 与模块”）。历史调研细节见 [2026-11-07 调研报告](../evidence/2026-11-07-stack-and-data-research.md) 与 [2026-11-08 ccxt POC](../evidence/2026-11-08-ccxt-rust-poc.md)。

### 2.1 金融数据来源与连接器候选（重构 M1 时复核）

| 领域 | 首选纯 Rust 候选 | 备选 / 扩展候选 | DELTA 整合与自研边界 |
| --- | --- | --- | --- |
| 美股/ETF 历史日线与公司行动 | 零配置：Yahoo Finance Chart v8（还原原始价）主 + 东方财富美股日线接口（`push2his`）核验；配置 Token：Tiingo REST 主 + Yahoo 核验 | Alpaca Market Data REST、Longport Rust SDK、Databento Rust SDK | 统一 `MarketDataProvider` 契约、标的别名映射、拆股/分红交叉核验与 `partial/warning` 质量诊断 |
| 加密现货行情 | 欧易（OKX）公开现货 REST（`bar=1Dutc`，`confirm="1"`）+ 币安公开行情镜像（`data-api.binance.vision`）与归档（`data.binance.vision` + `.CHECKSUM`） | 官方 Rust `ccxt`（按需评估 `f64`/栈边界，见 [POC-D06](../evidence/2026-11-08-ccxt-rust-poc.md)） | 统一 `VENUE:BASE/QUOTE` 身份、事务游标推进、只读硬约束 |
| 法币与稳定币汇率（FX） | Frankfurter REST（ECB 法币汇率）；Coinbase / Bitstamp / Kraken 稳定币真实日线（`USDT/USD`、`USDC/USD`） | 东方财富外汇 / FRED | 严格区分 `USD`/`USDT`/`USDC`（FR-LED-02 / AC-06），遵循 A-07 `carried_forward` 规则 |
| 交易日历与时段切分 | Rust `chrono` + `chrono-tz`（`America/New_York`）+ 内置版本化特殊闭市表 | 交易所官方日历核验 | 区分休市、缺数据与日历未覆盖（AC-21） |
| 券商/交易所账单导入 | 富途牛牛 CSV、欧易（OKX）现货 CSV、通用 CSV（`csv`）、IBKR Flex XML、币安现货 CSV | 老虎、长桥、嘉信、东方财富、IBKR Activity CSV | 哈希与来源主键幂等去重；跨文件疑似重复进入人工核对 |

所有未来数据源须在 `capabilities()` 声明 `requires_key`、`rate_limit` 与条款类别（`public_open` / `official_free_personal` / `unofficial_personal`）。项目 MIT 代码许可不授予任何行情数据的再分发权。

### 2.2 本地存储、计算与 AI 候选（重构 M1/M2/M4/M6 时复核）

| 能力 | 首选纯 Rust 候选 | 备选 / 取舍 | 自研边界 |
| --- | --- | --- | --- |
| 控制面、事务账本与日线行情 | SQLite + `rusqlite`（bundled、WAL、Backup API，A-01） | Parquet + DuckDB 推迟至大规模扫描或实测不足时接入（`OSS-10`） | 迁移事务、幂等批次、冲销更正、水位线、`dataset_version` 与一致性备份 |
| 金额与十进制精度 | `rust_decimal` | `bigdecimal` | FIFO 批次、费用分摊、第三资产扣费、多币种折算；禁止 SQL `REAL` 求和 |
| K 线图表渲染 | NSH 纯 Rust `Canvas` / `CanvasNode` + 外层视口滑动窗口（`visible_range`） | 视实测评估 Windows `gpu_view`（`OSS-15`） | 视口切片、缩放平移、十字光标、交易与笔记标记；`Decimal` 仅在绘制边界转换 |
| 技术指标与模拟撮合 | 纯 Rust 确定性实现（MA/EMA/MACD/RSI、`Decimal` 撮合与 SHA-256 确定性抽样） | 不引入 LGPL 引擎 | 固定起点计算、未来哨兵截断与确定性重放 |
| AI 模型客户端（D-08 / ADR-0002） | 参考 Codex 官方 Rust 实现自研窄 `ModelClient`（`tokio` + `reqwest` + SSE 流解析，支持 Responses 与 Chat Completions 双协议） | 不引入外部编码 Agent 运行时或 Python 进程 | 运行时私有于应用层；只读工具网关、范围冻结与证据校验 |

## 3. 历史已退役选型说明

- **`gpui-kit =0.9.0` / `gpui-pre =0.3.11`**：已于 2026-12-08 按 [D-43](../decisions/confirmed-decisions.md#d-43) / [ADR-0004](../decisions/0004-nsh-clean-shell.md) 退役，历史实测保留于 [2026-11-08 GPUI Kit spike](../evidence/2026-11-08-m2-gpui-kit-spike.md) 与 [M2 阶段报告](../evidence/2026-11-09-m2-stage-report.md)。
- **Inno Setup 7.1.1**：已于 2026-11-25 按 [D-39](../decisions/confirmed-decisions.md#d-39) 替换为 NSIS 3.13（历史记录见 [M3 阶段报告](../evidence/2026-11-12-m3-stage-report.md)）。
- **`keyring` / Windows 凭据管理器**：已于 2026-11-09 按 [D-32](../decisions/confirmed-decisions.md) 替换为数据目录内 DPAPI 加密文件。
