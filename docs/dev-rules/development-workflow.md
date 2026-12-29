# 开发流程

适用于 DELTA 的需求管理、编码、验证、审查、合并与维护，程序员与 AI 同样适用。门禁见[质量门禁](quality-gates.md)，Git 与远端见 [Git 规则](git-workflow.md)，参考与未跟踪文件见[本地资料](local-files-and-references.md)。

<a id="issues"></a>
## 1. 本地待办与决定

[工作记录](worklog.md)收纳未完成工作、待实测项、主动设计判断和流程试验。对话中能完成的请求直接做。需要跨会话继续时写明复现场景、影响、下一步和验收条件。用户决定回写对应产品或技术正本，外部记录只作历史证据。

<a id="user-actions"></a>
<a id="agent-user"></a>
<a id="continuous-execution"></a>
### 1.1 什么时候找用户

- 可逆实现、依赖准备、自动验证、文档同步与本地修复连续完成。发现更合适的交互或更短的路径时，主动对照用户想取得的结果解释取舍。
- 真实账号、私密配置、硬件与主观体验先用合成样本和可用环境验证，剩余项目写明步骤、预期及 `not-run`。需要用户判断的事项在对话中说明，尚未确认的建议保留来源。
- 改变产品范围、数据语义、许可与权限边界、真实资料迁移或不可逆操作，依现有授权处理，缺少关键决定只暂停受影响步骤。展示同步、正式发布、改远端设置、签名密钥或重写历史分别以用户明确指示为准。

<a id="change-loop"></a>
<a id="agent-handoff"></a>
## 2. 每次改动的流程

1. 核对 `git status --short --branch`、工作记录和当前安装来源。`local` 串联本机已交付的功能。小改动在该分支完成，独立任务用 `git switch -c <类型>/<主题> local`。有并行工作时每个任务各用一棵工作树。
2. 从用户操作追到数据写入和恢复路径，先明确验收办法。按改动范围执行本地门禁，日常入口 `python -B scripts/quick_gate.py`，发布与安装链路变动执行完整门禁。用 `git diff --check` 核对差异，按路径暂存，使用 Conventional Commits 和 `git commit -s`。
3. 按 [REVIEW](../../REVIEW.md) 实看改动与证据。高风险变更保留独立审查与用户把关，预览只在隔离环境进行。普通任务先整合最新 `local`，复验后快进或正常合并，保留已经安装过的提交。
4. 交付前检查新提交是否包含上次成功安装的提交，数据库版本是否可读。核对迁移内容和顺序，同号分叉须解决冲突，用旧样本演练升级、二次启动和失败恢复，备好一致快照。单个版本号或 Git 祖先关系各自都不能证明兼容。
5. 只在交付桌面变更时从干净的 `local` 执行 `python scripts/local_install.py install`。失败或跳过时以最后成功的安装和现场核对为准。已迁移的资料使用前向修复，必要时将匹配的程序和备份在隔离目录配对恢复。

<a id="high-risk"></a>
### 2.1 高风险清单

下列任一项按高风险处理，进行独立审查并由用户确认后合入本机交付线。

- 安装包、安装与卸载行为、开发版自动安装（`package-build`、`install-dev`、安装器脚本、卸载项）；
- 更新、签名、发布流程与密钥（应用内更新、签名校验、`release-build`、发布工作流、内置公钥）；
- 数据库 schema 与迁移、备份与恢复、凭据存储、金融计算口径（FIFO、费用、汇率、复权、撮合）；
- `.github/`（工作流、规则集与仓库设置镜像、Dependabot 配置）；
- 删除或弱化测试、门禁与公开内容检查。

其余（功能、界面、修复、文档、依赖小版本、重构）都是低风险。拿不准就按高风险处理。

<a id="dev-install-at-handoff"></a>
### 2.2 开发版自动安装

交付入口依次调用 `cargo run -p delta-cli -- package-build` 和 `cargo run -p delta-cli -- install-dev`，目标为 `delta-dev`，沿用 NSIS 安装包与原卸载项。

1. **首次安装也自动完成**：本机没有 `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\app.desktop.delta-dev` 就直接首次安装；已装版本不低于安装包时报 `INSTALL_DEV_DOWNGRADE`、本机不变；在干净的 `local` 上运行，从不碰正式版。`DELTA_DEV_AUTO_INSTALL=0` 时跳过（`reason=disabled`），只影响 `delta-dev`，不影响门禁的 `delta-dev-test`。
2. **窗口开着时推迟**：`delta-dev` 在运行且已安装的 `delta-dev.exe` 有可见的顶层窗口（最小化也算，隐藏到托盘不算）时，说明用户正在使用，每 2 秒检查一次，最多等 10 分钟；仍开着就跳过这次安装（跳过不算失败，退出码 0），回执记 `reason=window_open` 。关窗后从 `local` 重试 `python scripts/local_install.py install`。窗口按已安装的 `delta-dev.exe` 路径匹配，`cargo run` 从源码运行的副本不算。
3. **请托盘中的实例保存后退出**：经控制管道 `quit-for-update`，最多等 30 秒，从不强杀；忙碌或保存失败时放弃本次安装（`INSTALL_DEV_APP_BUSY`），本机不变。
4. **静默安装并核对**：以 `/S /LOG=<日志>` 安装（覆盖安装时跳过开始菜单快捷方式区段，不重建也不改写已有开始菜单 `.lnk`，同时仍可创建桌面快捷方式；D-40），从卸载项与已安装程序的 `--build-info` 双重核对版本等于安装包；装完不论原来是否在运行，都以 `--background` 在系统托盘常驻、不打开主窗口、不抢焦点（D-36 / D-37）。
5. **回执**：打印到标准输出并写 `.local/reports/m3/install-dev/install-dev.json`（失败时也写，带已知的旧版本、是否在运行与安装日志；门禁的测试身份写 `install-dev-delta-dev-test.json`，不覆盖它），字段统一为 camelCase：`identity`、`installed`、`skipped`、`reason`、`error`、`firstInstall`、`oldVersion`、`newVersion`、`installLocation`、`wasRunning`、`windowOpen`、`deferred`、`deferMs`、`quitMs`、`relaunched`、`background`、`inJob`、`elapsedMs`、`at`，另有 `installer`、`sourceFingerprint`、`gitBranch`、`gitCommit`、`verifiedRegistryVersion`、`verifiedExeVersion`、`restartProcessId`、`launchMethod`、`guidance`、`setup`。`inJob: true` 时请用户从开始菜单打开一次。

把版本、源码指纹、分支、提交和回执摘要交回本地对话。自动化门禁仅使用测试身份。

<a id="next-step"></a>
### 2.3 收尾报告

交代用户可观察的结果、验证命令与未运行项、限制和实际安装状态。逐项列出本次主动判断、考虑过的方案与权衡，说明流程改进与复查条件。区分技术验证、独立审查和用户验收。

<a id="mvp-loop"></a>
## 3. MVP 优先与反馈循环

先贯通基本功能的端到端闭环（范围见[路线与验收](../engineering/delivery-plan.md)），再按反馈迭代：不等单一模块的边缘打磨全部清零才推进下一核心能力，也不得把缺失的主流程包装成“后续优化”。按 D-20，项目先完成金融数据来源与本地自动化数据底座，再推进桌面复盘、训练与策略。

<a id="lessons"></a>
## 4. 教训循环（`LESSONS.md`）
- [LESSONS](../../LESSONS.md) 记录已发生的失败。能固化为测试的先补测试，能删除失效步骤的就删，人工规则只保留自动检查覆盖不到的部分。
- 把使用成本高、重复或缺少效果的规则作为可验证假设写进[工作记录](worklog.md)。下次出现相同场景时复查耗时、漏检和返工，决定保留、简化或撤回，说明证据。

<a id="weekly"></a>
## 5. 每周维护

开始较大改动或升级依赖前按[依赖盘点与漏洞审计](quality-gates.md#dependencies)执行，结论和后续事项写入工作记录。
