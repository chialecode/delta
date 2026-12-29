# DELTA 文档导航

[本地待办、设计取舍与流程试验](dev-rules/worklog.md)随代码交接。

基线：2026-09-26；D-43 纯 Rust NSH 底座重建与首期 3 区 K 线图表/数据工作台：2026-12-13（[D-43](decisions/confirmed-decisions.md#d-43) / [ADR-0004](decisions/0004-nsh-clean-shell.md)）。文档按受众拆分为**用户与运维文档**和**架构与开发正本**两层；active 设计与需求正本不代表全部产品业务功能均已实现。实际实现状态以 `local` 代码、[逐需求追踪](delivery/traceability.json)与[证据](evidence/README.md)为准；进行中的工作和待用户处理的事项见[工作记录](dev-rules/worklog.md)。

## 用户与运维文档

面向首次试用、从源码运行、本地打包安装或查阅命令行与安全契约的读者：

| 文档 | 适用场景 | 覆盖内容 |
| --- | --- | --- |
| **[快速上手指南](guides/quick-start.md)** | 首次编译、体验 K 线工作台与本地安装 | Windows Rust `1.100.0` / MSVC 环境准备、`.local/` 隔离运行、OKX K 线下载与图表进阶体验、NSIS `3.13` 本地打包与 `install-dev`、SmartScreen 与 Ed25519 验签、更新前快照备份与恢复 |
| **[CLI 与打包运维参考](reference/cli-and-packaging.md)** | 查阅参数、环境变量与安装安全契约 | `delta` 桌面标志、`delta-cli kline` 与打包全量子命令、`DELTA_*` 环境变量、四身份与本地行情目录布局、DPAPI 凭据、同 SID 命名管道 IPC、NSIS 退出码与门禁脚本 |
| **[项目首页](../README.md)**与**[更新日志](../CHANGELOG.md)** | 30 秒了解定位、进度与变更 | 3 区 NSH K 线图表进阶与双栏数据工作台双主题预览、能力边界、Quick Start 与最近变更摘要 |
| **[数据与安全声明](../SECURITY.md)**与**[贡献指南](../CONTRIBUTING.md)** | 安全上报与外部协作 | 本地优先数据边界、安全漏洞私密报告入口、DCO 签名与提交约定 |

## 架构与开发正本

首次接手开发或 AI Agent 协作最短路径：根 [AGENTS](../AGENTS.md) → [项目关键事实](project-baseline.md) → [开发流程](dev-rules/development-workflow.md) → [工作记录](dev-rules/worklog.md)。按变更触发读专题，不要求每次全量阅读。

| 专题 | 正本 | 管理内容 |
| --- | --- | --- |
| 协作 | [开发流程](dev-rules/development-workflow.md)、[Git](dev-rules/git-workflow.md)、[门禁](dev-rules/quality-gates.md)、[审核](../REVIEW.md)、[教训](../LESSONS.md) | 本地整合 → CI 与独立审查 → 合并、找用户的时机、每周维护 |
| 本地资料 | [本地文件与参考](dev-rules/local-files-and-references.md) | 忽略目录、本机参考的边界 |
| 治理 | [政策](governance/documentation-policy.md) | 权威分层、Gen-2 自动化目录治理、更新/冲突/归档 |
| 产品 | [原则](product-rules/core-product-principles.md)、[需求](requirements/product-requirements.md) | 长期行为、FR/NFR、阶段范围 |
| 架构与数据底座 | [系统架构](design/system-architecture.md)、[数据模型](design/data-model.md)、[金融规则](design/financial-engine.md) | 3-crate 平台底座与后续业务数据平面、SQLite 单库存储、数值与恢复 |
| AI 整合 | [AI](design/ai-design.md)、[统一接口](design/integration-contracts.md)、[上下文状态](design/context-state-management.md)、[Rust 客户端](design/rust-model-client.md) | 模型协议、工具、scope、会话/压缩/恢复（待重建草案） |
| UI | [规则](design-rules/DESIGN.md)、[工作流](design/interaction-and-workflows.md) | 纯 Rust NSH 桌面与图表基线、无头与离屏渲染证据约束、交互工作流 |
| 工程 | [仓库地图](dev-rules/repo-map.md)、[开源与架构](dev-rules/architecture-and-open-source.md)、[数据安全](dev-rules/data-and-security.md) | 代码位置、复用、数据和权限、安装与更新 |
| 技术与数据源 | [选型](engineering/technology-selection.md)、[2026-12-08 NSH PoC 证据](evidence/2026-12-08-nsh-poc.md)、[2026-11-07 调研证据](evidence/2026-11-07-stack-and-data-research.md) | 纯 Rust NSH 桌面外壳验证、NSIS/Ed25519 平台栈、美股/加密数据源比较与待测替换 |
| 决定与上游 | [索引](decisions/README.md)、[确认/假设](decisions/confirmed-decisions.md)、[上游事项台账](decisions/open-questions.md) | 不依赖聊天的决定、开源风险与适配缺口 |
| 交付 | [路线/AC](engineering/delivery-plan.md)、[逐需求追踪](delivery/traceability.json) | M1～M7 演进、验收定义、阶段用例 |
| 证据 | [证据索引](evidence/README.md) | 版本化观察、各阶段验证与交付报告 |
| 模板 | [变更](templates/change-proposal.md)、[ADR](templates/decision-record.md)、[模块](templates/module-spec.md)、[验证](templates/validation-report.md) | 按规模选用，不全套强制 |

## 维护约定

保留稳定 FR/NFR/AC。需求、设计、验收和证据随行为变化同步；关键决定同轮回写。候选与正式依赖锁分开，录制模拟与真实在线服务验证分开。需求、缺陷、后续迭代与用户事项在[工作记录](dev-rules/worklog.md)；上游与开源适配缺口在上游事项台账。

机械检查：`python -B scripts/check_docs.py`；不代表产品实现或人工验收通过。
