# DELTA 开发与贡献

AI Agent 与程序员遵循同一套规则：开工前先读 [AGENTS](AGENTS.md)，再看[文档导航](docs/README.md)与[已确认决定](docs/decisions/confirmed-decisions.md)。

## 完成一次改动

1. 阅读[本地工作记录](docs/dev-rules/worklog.md)，对照需求确认本次目标和可复现的验收场景。
2. 阅读相关设计；新增通用能力先比较开源方案（[开源与架构规则](docs/dev-rules/architecture-and-open-source.md)），上游缺口登记进[上游事项台账](docs/decisions/open-questions.md)。
3. 按[开发流程](docs/dev-rules/development-workflow.md#change-loop)从最新 `local` 开工。修改范围清晰的小任务可以在本机主线完成，独立任务使用短分支。
4. 运行 `python -B scripts/quick_gate.py`，按变更补足验证，按 [REVIEW](REVIEW.md) 核对证据。明确暂存路径，执行 `git diff --cached --check` 和 `git commit -s`。交付结果写在本地，跨会话事项记入工作记录。

局部修复直接描述问题和验证；跨模块功能可用[变更模板](docs/templates/change-proposal.md)，长期取舍用 [ADR 模板](docs/templates/decision-record.md)，模块契约用[模块模板](docs/templates/module-spec.md)；按需选用，不为每个小变更生成全部材料。

## 许可、讨论与安全

本仓自有源码和文档采用 [MIT](LICENSE)（[D-42](docs/decisions/confirmed-decisions.md#d-42)），不另签贡献协议，每次提交通过 `git commit -s` 附带 DCO（`Signed-off-by`）声明；第三方依赖保留各自的许可和通知（见 [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)）。依赖许可和数据授权分别盘点，安全问题按 [SECURITY](SECURITY.md) 私密报告。
