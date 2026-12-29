# 项目关键事实与接续入口

更新：2026-12-12（按 [D-43](decisions/confirmed-decisions.md#d-43) / 旧记录 64 切换至纯 Rust NSH 桌面外壳，保留 M3 安装、更新、托盘与静音门禁基线，并落地 3 区桌面工作台、双栏 OKX K 线数据工作台与含标的列表/自定义指标/悬浮画线条的纯 Rust 交互 K 线图表，见 旧记录 70）。本文保留项目的关键入口和上下文；具体事实以所链接正本为准。

## 产品定位与当前基线

DELTA 是本地优先的个人资产账本和投资复盘桌面工作台，目标覆盖美股、ETF、加密现货，并逐步贯通交易复盘、历史训练与策略研究。

按 [D-43](decisions/confirmed-decisions.md#d-43) 与 [ADR-0004](decisions/0004-nsh-clean-shell.md)，全项目保持 **100% 纯 Rust（D-22）**，但已放弃此前基于 `gpui-kit` 的前端及 M1/M2/M4/M5 业务代码，收敛为当前干净的 3-crate 工作区与可执行外壳基线，再逐步按需重建业务能力：

1. **当前已建立（3-crate 纯 Rust NSH 工作台、OKX K 线行情数据底座与图表 + M3 工程基线）**：工作区收敛为 `delta-app`（共享纯 Rust 平台、身份/通道隔离、DPAPI 凭据、Ed25519 更新、文件级备份，以及 `market_data` OKX Public v5 现货/永续历史 K 线分页下载、增量更新、本地去重存储与单周期/跨周期画线持久化）、`delta-desktop`（基于 `longbridge/nsh` + `nsh-longbridge` 的沉浸式标题栏 3 区桌面工作台、独立非模态设置窗口、双栏 Master-Detail K 线数据工作台与含标的列表/自定义指标/悬浮画线条的纯 Rust `Canvas`/`Painter` 交互 K 线图表，保留 Win32 系统托盘与无头/冒烟门禁）与 `delta-cli`（`kline` 子命令 `download`/`update`/`list`/`read`/`delete`/`symbols`、NSIS `3.13` 打包、`install-dev`、签名演练与 M3 门禁）；3-crate 完整目录清单与模块边界的唯一事实源见 [仓库地图](dev-rules/repo-map.md)。
2. **待逐步重建（目标与设计草案已保留）**：
   - 金融数据来源底座与账本核心（M1）、复盘工作台与只读 AI 复盘（M2）、K 线训练与训练工作台（M4/M5）、策略研究（M6）与扩展能力（M7）。6 份业务设计文档保留为 `draft`，65 项需求与 33 项 AC 编号保持稳定；前期 M1～M5 阶段报告保留为历史 `reference`，不代表当前代码库已实现对应业务功能。

## 新接手时恢复哪些信息

| 问题 | 唯一维护入口 |
| --- | --- |
| 如何推进一次改动 | [AGENTS](../AGENTS.md)、[开发流程](dev-rules/development-workflow.md) |
| 现在交付到哪里、下一步是什么 | `local` 上的代码、[逐需求追踪](delivery/traceability.json)、[工作记录](dev-rules/worklog.md) |
| 什么已经确认、什么只是默认值 | [有效决定](decisions/confirmed-decisions.md) |
| 用户决定、人工检查、外部配置与具体远端授权 | [工作记录](dev-rules/worklog.md) |
| 开源缺陷与上游适配缺口 | [上游事项台账](decisions/open-questions.md)（含 NSH 上游跟踪 `OSS-13`～`OSS-17`）；返工与后续优化在 [工作记录](dev-rules/worklog.md) |
| 做什么、何时验收 | [需求](requirements/product-requirements.md)、[路线与验收](engineering/delivery-plan.md) |
| 当前干净外壳、安装与更新架构 | [系统架构](design/system-architecture.md)、[数据与安全规则](dev-rules/data-and-security.md)、[仓库地图](dev-rules/repo-map.md) |
| 后续业务重建设计草案（`draft`） | [金融规则](design/financial-engine.md)、[数据模型](design/data-model.md)、[统一接口](design/integration-contracts.md)、[AI 设计](design/ai-design.md)、[上下文状态](design/context-state-management.md)、[Rust 模型客户端](design/rust-model-client.md) |
| 为什么切换至纯 Rust NSH 与平台栈选型 | [选型](engineering/technology-selection.md)、[ADR-0004](decisions/0004-nsh-clean-shell.md)、[2026-12-08 NSH PoC 证据](evidence/2026-12-08-nsh-poc.md)（历史参考：[ADR-0003](decisions/0003-first-round-stack.md)） |
| 哪些结果有实证 | [证据索引](evidence/README.md)、[需求追踪](delivery/traceability.json) |

## 关键知识保留规则

聊天中改变需求、选择接口、发现隐含数据假设或确认验收后，当轮回写正本及相关决定/证据。区分**开发上下文**（通过仓库文档、Git 和交付报告接续）与**产品 AI 上下文**（按运行协议和数据权限持久化）。
