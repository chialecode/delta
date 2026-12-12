# Git 与远端规则

## 1. 基础历史

1. 第一提交 `8329f638536e4f303764045a2f10a2c1ab31fcd3`（空 `README.md`）为不可变基础提交，**严禁 amend 或改写其 SHA**。
2. 按用户 2026-11-07 指示（[D-20](../decisions/confirmed-decisions.md)），项目已从文档治理基线重建；远端 `chialecode/delta` 同日重建，旧仓库改名保留。远端重建或历史改写后，先核对本地 `main` 与 `origin/main` 是否分叉再切换；分叉的旧提交先用 `git bundle` 备份到 `.local/` 再对齐。
3. 本仓设置 `core.autocrlf=false`、`pull.ff=only`、`fetch.prune=true`，并执行一次 `git config --local core.hooksPath .githooks` 启用 [`pre-push`](../../.githooks/pre-push)：每次 `git push` 前自动跑 `python scripts/quick_gate.py --base origin/main`（对 `merge-base(origin/main, HEAD)` 以来的已提交改动与工作树改动按作用域跑门禁；`origin/main` 缺失、改动共享文件或命中多 crate dev-feature 扩展时自动回退 `--all` / `--workspace`）。确需跳过时用 `git push --no-verify`，并在 PR 里写明原因；hook 不代替远端规则集。

<a id="dco"></a>

**DCO（D-27）**：仓库启用 DCO 检查，**每个提交**都必须带与作者一致的 `Signed-off-by` 尾注，一律使用 `git commit -s`。push 前核对：`git log --format='%h %(trailers:key=Signed-off-by,valueonly)' origin/main..HEAD`，任何一行缺签名先补签再推送。

<a id="single-stage-commit"></a>
## 2. 分支、提交与 PR

- 一个 issue 一个小 PR，分支 `<type>/<issue号>-<简短描述>`，Conventional Commits（`type(scope): 具体结果`），正文写最终行为、验证和限制；PR 合并时 squash 成一个提交，分支里提交几次都可以（[每次改动的流程](development-workflow.md#change-loop)）。
- 阶段编号（`M1`～`M7`）只用于路线与验收：人读标签大写，机器标识中的阶段部分小写（[D-30](../decisions/confirmed-decisions.md)）；阶段编号与 PR、issue 编号独立（D-28）。
- 暂存与提交前执行 `python scripts/check_docs.py` 与 `git diff --check`，用 `git add -u` 或明确文件路径暂存（严禁 `git add .` 或 `git clean -fdx`）；工作区里与任务无关的未跟踪文件（如 `workers/`）不混入暂存区。

<a id="remote-auth"></a>
<a id="github-hygiene"></a>
## 3. 远端

远端为 [chialecode/delta](https://github.com/chialecode/delta)。

| 动作 | 条件 |
| --- | --- |
| push、建 PR、更新 PR | 长期授权；push 只推指定分支，不用 `--all`/`--mirror` |
| 合并低风险 PR | CI `repository-quality` 与独立审查通过后由 Agent 用 `gh pr merge <号> --squash --match-head-commit <头提交>` 合并 |
| 合并[高风险](development-workflow.md#high-risk) PR | CI 与独立审查通过后，先从 PR 分支更新本机开发版并把回执记入 PR，等用户实测并审核后合并 |
| 发布正式版、改远端设置与规则集、签名密钥、改写已推送历史 | 用户对具体动作授权（改写时用指定旧 SHA 的 `--force-with-lease`） |

- **规则集 `main-protection`**：`main` 只经 PR 写入，禁止强推和删除，线性历史，只允许 squash 合并，所有讨论必须解决，必需检查为 `repository-quality`（[`.github/workflows/ci.yml`](../../.github/workflows/ci.yml)：`on:` 不设路径过滤以确保每个 PR 必报；job 内经 `fetch-depth: 0` 与 `quick_gate.py --ci-scope` 做步骤级范围判定，纯文档改动约半分钟完成，纯脚本/模板/`release.yml` 改动加跑 Python 脚本单测并跳过 Rust，Rust/共享文件/`ci.yml`/许可改动跑全量 `cargo fmt --check`、`cargo clippy -D warnings` 与 `cargo test --workspace --locked`；`actions/cache` 将 Cargo registry 按 `Cargo.lock` 单独缓存，将 `target/debug` 滚动按 `main` `github.sha` 保存并在保存前用 `quick_gate.py --prune-ci-target` 清理旧工作区重复产物，PR 以 `base.sha` 命中 `main` 缓存减少重复上传，仓库总量上限 10 GB，见 [#27](https://github.com/chialecode/delta/issues/27)），无绕过名单。
- **仓库入口**：开启 [Issues](https://github.com/chialecode/delta/issues)（只允许协作者创建）与 [Discussions](https://github.com/chialecode/delta/discussions)，关闭 Wiki 与 Projects；PR 仅协作者可创建；允许自动合并与更新分支，合并后删除分支；网页提交要求 DCO 签名；来自 fork 的 PR 运行 workflow 前须维护者批准（所有外部贡献者）；安全问题走私密漏洞报告。远端设置的镜像是 [repository-settings.json](../../.github/repository-settings.json)、[rulesets/main.json](../../.github/rulesets/main.json) 与 [actions-policy.json](../../.github/actions-policy.json)，以 GitHub 实际回读为准，改远端设置时同步更新镜像；其中 `issue_creation_policy` 与 `pull_request_creation_policy` 的 REST 接口不返回，用 GraphQL 仓库字段 `issueCreationPolicy` / `pullRequestCreationPolicy` 核对。
- **Actions**：当前远端白名单只允许镜像里列出的官方 action（`actions/checkout`、`actions/cache`、`actions/upload-artifact`、`actions/download-artifact`），远端强制固定完整 SHA 并注明版本，Dependabot 同步更新；token 默认只读。每周发布构建校验工作流 [`.github/workflows/release.yml`](../../.github/workflows/release.yml)（`Release Build Check`，[D-41](../decisions/confirmed-decisions.md#d-41) / [#55](https://github.com/chialecode/delta/issues/55)）仅由每周一 00:00 UTC 定时与无参数 `workflow_dispatch` 触发，并发组 `release-build-check`（`cancel-in-progress: false`），顶层 `permissions: {}`，全部 job（`plan`、`idle-audit`、`check`、`build`）限定 `github.ref == 'refs/heads/main'` 且均为只读权限（`contents: read`，仅 `plan` 额外持有 `actions: read` 以查询上次成功运行的 `head_sha`）；按 Option A 门控：`workflow_dispatch` 恒定跑完整 `check` + `build`，定时触发在 `main` `HEAD` 与上次成功运行一致时仅跑 Linux `idle-audit`（文档、空白、脚本单测与 OSV `deps.py --audit`）并跳过 Windows 重构建，有新提交或历史查询异常时 fail-open 跑完整 `check` + `build`（`check` 先跑 `deps.py --audit` 快速失败再装工具链与编译，并经 `actions/cache` 与 `build` 共享 `target/release` 与 `.local/target-packages`），最后经 `actions/upload-artifact` 保留 7 天构建产物，不设自动发布 job、不授予 `contents: write`、不创建 GitHub Release 或标签；签名私钥为 `release` 环境（只允许 `main` 部署）的 secret `UPDATE_SIGNING_KEY_PEM`，只在 `build` 的签名步骤读取并在 `finally` 删除（远端白名单、`release` 环境与 secret 变更须经用户授权并同步镜像）。
- **Dependabot**（[.github/dependabot.yml](../../.github/dependabot.yml)，D-35 / [D-44](../decisions/confirmed-decisions.md#d-44)）：Cargo、`rust-toolchain.toml` 与 Actions 均按每日检查（Dependabot 支持的最快周期），不设上游发布等待期，新版本发现后立即提 PR 提示；兼容更新合为一组，关闭自动 rebase；风险分级见[依赖盘点](quality-gates.md#dependencies)：Cargo 兼容更新与 `rust-toolchain.toml` 小版本按低风险，主版本与 Actions 更新按高风险。Dependabot 告警与自动安全修复 PR 已打开，安全修复 PR 有就尽快处理。
- **GitHub API / CLI 低频原则**：优先单次 `gh api` / `gh pr view` 获取所需字段，禁止高频轮询 CI 状态或重复调用远端写操作。
