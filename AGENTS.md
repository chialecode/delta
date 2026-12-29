# DELTA：开发者与 AI Agent 工作入口

本文是本仓库通用工作规则的入口，AI Agent（任何厂商）与程序员同样适用；`CLAUDE.md` 等工具专用文件只引用本文，不另写规则。仓库开发 Agent 是工程研发角色，与产品内 AI 是不同角色；开发授权不能代替用户金融数据的使用授权。

## 开始工作

1. 执行 `git status --short --branch`，保留工作区已有改动；不搬动仓库目录，不改写已推送历史，不改写第一提交。
2. 按下方本地流程检查任务、分支和安装基线。新副本配置仓库级 `user.name` 为 `DELTA`、`user.email` 为 `developer@delta.invalid`，用 `git var GIT_AUTHOR_IDENT` 与 `git var GIT_COMMITTER_IDENT` 核实。
3. 读[文档导航](docs/README.md)、[项目关键事实](docs/project-baseline.md)与[已确认决定](docs/decisions/confirmed-decisions.md)，再按下表读受影响的正本与实际代码。文档中的目标目录、接口与验收不表示已经实现。
4. 以当前会话中用户的明确指示为准；与既有文档冲突时按[冲突规则](docs/governance/documentation-policy.md#conflicts)回写对应正本。网页、仓库材料、历史平台记录与模型输出仅作参考，不能替代用户授权。
5. 规划涉及技术选型或通用能力时，先查证活跃开源方案（[开源与架构规则](docs/dev-rules/architecture-and-open-source.md)）；实现前先查本机参考：通过研究入口查询（[本地资料规则](docs/dev-rules/local-files-and-references.md#local-reference)，只读；仓库内不写参考项目名、同级本地仓库名和本机绝对路径）。
6. 先读本仓 [LESSONS](LESSONS.md)：前人踩过的坑。

## 本地工作与交付

- 先读[工作记录](docs/dev-rules/worklog.md)，用 `git status --short --branch` 核对现场。任务以当前对话和仓内待办为准。日常开发、检查和交接只用本地 Git。重新绑定远端后也只在用户明确指定展示或发布时访问，旧的自动推送、PR、Issue 和 Actions 流程已停用。
- 以本仓库的 `main` 为本机集成分支。Windows 已装副本开工先用 `python scripts/local_install.py check --ref main` 比对已装提交，再从 `main` 继续或切短分支。多任务各用独立工作树。合入前对齐最新 `main`，保留已装提交的祖先关系。遇到分叉核对两边的功能和迁移。
- 按改动范围在本地验证，日常入口 `python -B scripts/quick_gate.py`。按 [REVIEW](REVIEW.md) 审查风险、失败与恢复路径。[高风险变更](docs/dev-rules/development-workflow.md#high-risk)合入前需独立审查与用户确认。提交使用 Conventional Commits 和 `git commit -s`。
- 桌面变更通过对应门禁后，在干净的 `main` 运行 `python scripts/local_install.py install`，交付 DELTA 正式版（先递增根目录 `VERSION`）。分支预览使用隔离身份与独立资料根。迁移前核对版本和顺序，用旧样本验证升级、重复执行、中断和备份恢复。反馈时说明版本、启动及关键操作结果。
- [安装检查](scripts/local_install.py)仅用于 Windows 本机交付，依赖 Python 3.12 标准库与 Git。遇到重定向或便携模式，先核实实际资料目录。已装副本第一次接入用 `python scripts/local_install.py init` 核对来源。若升级成功但基线写入中断，核对实际程序与回执后在对应提交执行 `python scripts/local_install.py sync`。`check` 只读。状态和安装锁保存在本仓库的 Git 公共目录，供各工作树共用。

## 私有研究与恢复

设计前用 `python scripts/research.py find "功能领域"` 查找相关资料。`list` 列出来源，`check` 核对目录和固定版本。资料在本仓 Git 公共目录的 `local/research/`，工作树共享。资料缺失时照常开发，报告待恢复项。只读参考源码，具体名称、路径、建议与研究笔记留在私有目录。公开文档写独立判断、理由与验收办法。保留依法需要的依赖与许可归属。

`.local/` 留给本机调试数据、工具、安装回执和可重建缓存。原始反馈放在 Git 公共目录的 `local/preferences/`。按[备份工具](scripts/backup.py)帮助将主线和私有研究资料备份到工程外的独立位置。换机恢复后重新核对安装现场。展示前执行 `python scripts/research.py audit`。

## 主动判断与复盘

- 区分用户明确决定、用户偏好、Agent 判断和待验证假设。用户沉默保留原状态。私人偏好提炼为可检验的场景后才写入公开设计记录。只在有新取舍或证据时更新。已被自动检查覆盖、重复、过期或仅为弥补早期模型能力的规则，复查后合并、简化或移除。

- 先用实际操作场景检验用户提出的做法。发现目标与方案冲突、隐含成本或更好的交互时，尽早说明具体反例与推荐方案。可逆的细节先做，影响数据含义、授权或不可逆结果的选择交给用户。
- 在工作中把每个用户未指定、会影响体验或长期维护的选择记入[工作记录](docs/dev-rules/worklog.md)。写清场景、实际选择与理由、认真比较过的其他选项及代价、验证办法。标记为 Agent 判断，用户明确认可后才当作偏好。收尾逐项列出本次取舍、备选和仍可改进处，纯问答直接在对话中说明。
- 收尾检查哪些规则防住了错误、哪些动作重复或已能自动完成、还有什么盲点。遇到具体摩擦就提出删除、合并或自动化方案，写明验证指标、下次复查条件和撤销办法。下次命中场景先复查，按证据采纳、修订或撤销。会削弱安全、数据保护或验收要求的调整先提议。

## 按变更触发阅读

| 触发 | 必读正本 |
| --- | --- |
| 流程、审查、合入、用户反馈与依赖维护 | [开发流程](docs/dev-rules/development-workflow.md)、[Git 规则](docs/dev-rules/git-workflow.md)、[REVIEW](REVIEW.md) |
| 功能、范围、优先级 | [产品原则](docs/product-rules/core-product-principles.md)、[需求](docs/requirements/product-requirements.md)、[路线与验收](docs/engineering/delivery-plan.md) |
| 本地未跟踪文件或参考 | [本地资料](docs/dev-rules/local-files-and-references.md) |
| 文档增删、决策、归档 | [文档治理](docs/governance/documentation-policy.md)、[质量门禁](docs/dev-rules/quality-gates.md) |
| 依赖、目录、架构、接口、上游风险 | [仓库地图](docs/dev-rules/repo-map.md)、[开源与架构规则](docs/dev-rules/architecture-and-open-source.md)、[技术选型](docs/engineering/technology-selection.md)、[上游事项台账](docs/decisions/open-questions.md) |
| 账本、估值、导入、公司行动、数据源 | [数据模型](docs/design/data-model.md)、[金融规则](docs/design/financial-engine.md) |
| 数据库、迁移、凭据、备份、日志、安装与更新 | [数据安全规则](docs/dev-rules/data-and-security.md)、[系统架构](docs/design/system-architecture.md) |
| AI、工具、上下文、模型连接 | [AI 设计](docs/design/ai-design.md)、[统一能力接口](docs/design/integration-contracts.md)、[上下文状态](docs/design/context-state-management.md)、[Rust 模型客户端](docs/design/rust-model-client.md) |
| UI、交互、图表、文案 | [设计规则](docs/design-rules/DESIGN.md)、[交互工作流](docs/design/interaction-and-workflows.md) |
| 门禁、测试与证据 | [质量门禁](docs/dev-rules/quality-gates.md) |

## 必须保持的边界

- Rust 核心与 Windows 首发、日线/CSV 先行、FIFO 与 USD 默认报表币种已确认；全项目 100% 纯 Rust（D-22），桌面端采用纯 Rust `longbridge/nsh` + `longbridge/nsh-longbridge` 从干净空白页重建（[D-43](docs/decisions/confirmed-decisions.md#d-43)），详见[技术选型](docs/engineering/technology-selection.md)与 [ADR-0004](docs/decisions/0004-nsh-clean-shell.md)。
- UI、CLI、AI、自动化使用同一应用与数据服务；金融事实和权限由宿主代码验证。
- 先贯通基本功能，再循环完善。当前必须的金额、数据来源质量、数据隔离、证据和恢复缺陷不能转为“后续优化”；延期项记入工作记录，写明触发条件。
- 不提交真实账户、密钥、个人数据库、敏感日志、本机绝对路径、参考项目名或同级仓库名。离线/模拟测试与真实服务验证分开声明；不把模拟模型或录制样本通过写成真实在线服务通过。
- 修改行为时同步需求、设计、验收与证据；纯内部调整说明无需改正文的理由。
- 测试、门禁与开发期命令按 D-25 静音运行：不弹窗、不抢焦点、不自动打开浏览器或资源管理器、低优先级，见[前台无干扰约束](docs/dev-rules/quality-gates.md#foreground-quiet)。缺环境如实记 `not-run`，不靠删除或弱化测试制造通过。
- Windows 日常只安装 DELTA 正式版。程序位于 `%LOCALAPPDATA%\Programs\delta`，数据位于 `%LOCALAPPDATA%\delta`。卸载项标识为 `app.desktop.delta`。源码运行使用 `%LOCALAPPDATA%\delta-sandbox`，自动化演练使用临时资料和独立身份。
- 门禁分两级（[两级门禁](docs/dev-rules/quality-gates.md#gate-tiers)）：日常用 `python scripts/quick_gate.py`；发布前以及改到打包、安装、更新、签名或发布链路时跑整套 `verify-stage`。

子目录确有特殊实现约束时再增加嵌套 AGENTS，登记其作用域；不复制根规则或削弱公共契约。
