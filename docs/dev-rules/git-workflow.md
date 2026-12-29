# Git 与远端规则

## 1. 基础历史

1. 第一提交 `初始化节点`（空 `README.md`）为不可变基础提交，**严禁 amend 或改写其 SHA**。
2. 历史重建依据见 [D-20](../decisions/confirmed-decisions.md)。发生分叉先保留原提交，再核对差异。

<a id="dco"></a>

本机主线为 `local`。从这里开始任务，按[开发流程](development-workflow.md#change-loop)整合和验证。`main` 与 `develop` 仅作为已有历史或显式同步目标。提交前按路径暂存，检查差异和 `git diff --cached --check`。本机用 `git commit -s`，作者、提交者、签署行统一使用项目身份。

```sh
git config --local user.name "DELTA"
git config --local user.email "developer@delta.invalid"
git config --local push.default nothing
git config --local core.hooksPath .githooks
```

<a id="single-stage-commit"></a>
## 2. 分支与提交

- 使用短任务分支，保留已经安装的提交。
- 阶段编号（`M1`～`M7`）只用于路线与验收：人读标签大写，机器标识中的阶段部分小写（[D-30](../decisions/confirmed-decisions.md)）；阶段编号与 PR、issue 编号独立（D-28）。
- 暂存与提交前执行 `python scripts/check_docs.py` 与 `git diff --check`，用 `git add -u` 或明确文件路径暂存（严禁 `git add .` 或 `git clean -fdx`）；工作区里与任务无关的未跟踪文件（如 `workers/`）不混入暂存区。

<a id="remote-auth"></a>
<a id="github-hygiene"></a>
## 3. 远端

本地记录任务和审查结果。远端仅按用户指定展示快照或发布，重新添加远端本身不授权同步。展示时明确核对目标、分支、提交范围及公开内容，逐次显式指定目标。私密资料留在仓外。历史规则集和仓库设置记录供迁移参考，恢复远端时先核对是否适用。禁止默认推送全部分支、镜像推送或改写共享历史。

[CI](../../.github/workflows/ci.yml) 和 [Release Build Check](../../.github/workflows/release.yml) 只接受无参数 `workflow_dispatch`。日常验收以本地命令为准。远端构建演练保留 `main` 限制、只读权限、签名隔离与产物验证，正式发布需单独授权。[Dependabot](../../.github/dependabot.yml) 的版本更新 PR 上限为 0。安全审计仍按项目的本地命令执行。

<a id="github-requests"></a>
### 3.1 GitHub 请求频率

`gh` 命令、GitHub API、网页操作，以及对 GitHub 远端的 `git fetch`、`pull`、`push`，都记在所选账号上，所有仓库、所有 Agent 共用。为降低被 GitHub 限流、标记或暂停的风险，按下面执行：

- **串行**：同一时间只发一个 GitHub 请求；不并行调用，不用 `&`、`xargs -P` 或并行工具调用批量发。
- **写操作有间隔、有上限**：建、改、关 issue 或 PR，评论、打标签、合并、重跑 CI、发版都算写操作。相邻两次至少间隔 10 秒，一个任务累计不超过 20 次；一次要处理 10 个以上 issue 或 PR 的批量整理，先征得用户同意再分批做。不自动循环开关 PR、刷标签或发相同评论。
- **不轮询**：不运行 `gh pr checks --watch`、`gh run watch` 等长挂命令，不写循环查询，不建定时查询 GitHub 的任务。查同一个 PR 的 CI 状态，相邻至少间隔 5 分钟，等待期间先做别的事；超过 1 小时仍没有结果，停止查询并告知用户。
- **读请求合并、复用**：一次 `--json` 取齐所需字段；本地 Git 或已有输出里有的信息不再查远端；列表查询加 `--limit`，不用 `--paginate` 遍历全部 issue、PR 或 Actions 记录。
- **Git 远端** 只按用户明确指定的展示或发布任务执行，优先使用已有本地信息。
- **出错即停**：遇到 403、429、`rate limit`、`secondary rate limit`、`abuse`，或账号被标记、暂停的提示，立即停止全部 GitHub 请求，不自动重试，不换账号或令牌绕过，把发生时间和错误信息报告给用户。
