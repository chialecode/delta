# 项目关键事实与接续入口

更新：2026-12-12（按 [D-43](decisions/confirmed-decisions.md#d-43) / Issue [#64](https://github.com/chialecode/delta/issues/64) 切换至纯 Rust NSH 桌面外壳，保留 M3 安装、更新、托盘与静音门禁基线，并落地 3 区桌面工作台、双栏 OKX K 线数据工作台与含标的列表/自定义指标/悬浮画线条的纯 Rust 交互 K 线图表，见 Issue [#70](https://github.com/chialecode/delta/issues/70)）。本文保留项目的关键入口和上下文；具体事实以所链接正本为准。

## 产品定位与当前基线

DELTA 是本地优先的个人资产账本和投资复盘桌面工作台，目标覆盖美股、ETF、加密现货，并逐步贯通交易复盘、历史训练与策略研究。

按 [D-43](decisions/confirmed-decisions.md#d-43) 与 [ADR-0004](decisions/0004-nsh-clean-shell.md)，全项目保持 **100% 纯 Rust（D-22）**，但已放弃此前基于 `gpui-kit` 的前端及 M1/M2/M4/M5 业务代码，收敛为当前干净的 3-crate 工作区与可执行外壳基线，再逐步按需重建业务能力：

1. **当前已建立（3-crate 纯 Rust NSH 工作台、K 线行情数据底座 + M3 工程基线）**：
   - `crates/delta-app`：安装身份与版本推算、通道数据目录隔离与独占锁（D-26）、D-25 静音进程与窗口哨兵、单实例互斥量与本通道命名管道 IPC、DPAPI 加密凭据文件（D-32）、Ed25519 签名在线更新与文件级更新前数据备份/恢复，以及 `market_data` 模块（OKX Public v5 现货/永续历史 K 线分页拉取与增量更新、可取消后台下载、时间戳去重合并、标的目录与涨跌摘要，以及按通道隔离的 `market_data/` 原子本地存储与单周期/跨周期画线 `synced_drawings.json` 持久化）。
   - `crates/delta-desktop`（二进制 `delta`）：基于纯 Rust **`longbridge/nsh`**（`0.8`，经 `[patch.crates-io]` 暂锁 `rev 0b172b6e` 至 `0.8.2` 发布）与 **`longbridge/nsh-longbridge`**（`rev 6a78f98b`）的 3 区桌面工作台（采用沉浸式无系统标题栏 `TitleBarStyle::Hidden` 自定义可拖拽标题栏与原生 Win11 窗口控制按钮、左侧窄图标栏、中央主视图区、可展开右侧栏抽屉与右侧图标栏，区分页面专属工具与全局本地数据工具，并提供带左侧分类导航的独立非模态设置窗口），已提供双栏 Master-Detail K 线数据工作台（左侧可折叠筛选下载面板与跨页保活后台下载、右侧 KPI 筛选栏、本地数据集主表、一键增量更新与真实 OHLCV 预览表）与纯 Rust `Canvas`/`Painter` 交互 K 线图表页（可折叠本地标的列表、多周期切换、一键增量更新、悬停十字线与 OHLCV 读数、拖拽平移、滚轮缩放、可自定义参数/颜色/线宽的 MA/EMA/BOLL 叠加与 Volume/MACD/RSI 副图、可拖拽悬浮画线条与水平线/趋势线/区间测距、支持 80 色与透明度/5 种线型/锁定/跨周期同步、显示图层与明暗主题切换）；同时保留 Win32 `Shell_NotifyIconW` 系统托盘常驻、关闭最小化到托盘与更新重启窗口状态恢复（D-36 / D-37）、图标与 `VERSIONINFO` 资源、`settings/layout.json` 持久化、`nsh-testing::Headless` 静音测试与 `--ui-smoke` / `--verification-resident` 门禁模式。
   - `crates/delta-cli`：提供 `kline` 子命令（`download`、`update`、`list`、`read`、`delete`、`symbols`）直接复用 `delta_app::market_data`，并保留 NSIS 3.13 按用户安装包构建（D-39 / D-40）、`install-dev` 本机开发版更新、Ed25519 发布签名演练（D-41）与 M3 阶段自动化门禁 `verify-stage --stage M3 --plan-version 1.0 --installer --ui-smoke`。
2. **待逐步重建（目标与设计草案已保留）**：
   - 金融数据来源底座与账本核心（M1）、复盘工作台与只读 AI 复盘（M2）、K 线训练与训练工作台（M4/M5）、策略研究（M6）与扩展能力（M7）。6 份业务设计文档保留为 `draft`，65 项需求与 33 项 AC 编号保持稳定；前期 M1～M5 阶段报告保留为历史 `reference`，不代表当前代码库已实现对应业务功能。

## 新接手时恢复哪些信息

| 问题 | 唯一维护入口 |
| --- | --- |
| 如何推进一次改动 | [AGENTS](../AGENTS.md)、[开发流程](dev-rules/development-workflow.md) |
| 现在交付到哪里、下一步是什么 | `main` 上的代码、[逐需求追踪](delivery/traceability.json)、[Issues](https://github.com/chialecode/delta/issues) |
| 什么已经确认、什么只是默认值 | [有效决定](decisions/confirmed-decisions.md) |
| 用户决定、人工检查、外部配置与具体远端授权 | [`needs-user` issue](https://github.com/chialecode/delta/issues?q=is%3Aissue+label%3Aneeds-user) |
| 开源缺陷与上游适配缺口 | [上游事项台账](decisions/open-questions.md)（含 NSH 上游跟踪 `OSS-13`～`OSS-17`）；返工与后续优化在 [Issues](https://github.com/chialecode/delta/issues) |
| 做什么、何时验收 | [需求](requirements/product-requirements.md)、[路线与验收](engineering/delivery-plan.md) |
| 当前干净外壳、安装与更新架构 | [系统架构](design/system-architecture.md)、[数据与安全规则](dev-rules/data-and-security.md)、[仓库地图](dev-rules/repo-map.md) |
| 后续业务重建设计草案（`draft`） | [金融规则](design/financial-engine.md)、[数据模型](design/data-model.md)、[统一接口](design/integration-contracts.md)、[AI 设计](design/ai-design.md)、[上下文状态](design/context-state-management.md)、[Rust 模型客户端](design/rust-model-client.md) |
| 为什么切换至纯 Rust NSH 与平台栈选型 | [选型](engineering/technology-selection.md)、[ADR-0004](decisions/0004-nsh-clean-shell.md)、[2026-12-08 NSH PoC 证据](evidence/2026-12-08-nsh-poc.md)（历史参考：[ADR-0003](decisions/0003-first-round-stack.md)） |
| 哪些结果有实证 | [证据索引](evidence/README.md)、[需求追踪](delivery/traceability.json) |

## 关键知识保留规则

聊天中改变需求、选择接口、发现隐含数据假设或确认验收后，当轮回写正本及相关决定/证据。区分**开发上下文**（通过仓库文档、Git 和交付报告接续）与**产品 AI 上下文**（按运行协议和数据权限持久化）。
