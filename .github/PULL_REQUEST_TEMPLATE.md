Closes #

## 做了什么

<!-- 行为变化、关联需求 FR/NFR 与验收场景 AC；没有行为变化的文档/维护工作直接说明。 -->

## 验证

<!-- 实际命令、被测源码指纹、结果与证据路径；录制模拟与真实在线服务分开写；没运行的写 not-run 和原因。 -->
<!-- 验证记录统一使用普通列表 `- `，不要在 PR 正文里写 `- [ ]` 任务复选框（CI 状态由 GitHub Checks 原生追踪，避免 Agent 提交 PR 时留下未勾选待办提示；如 PR 正文确有显式任务清单，Agent 合并前须用 `gh pr edit` 同步勾完）。 -->

- 通过：`python scripts/quick_gate.py`（补源码指纹与结果摘要）
- not-run：<项与原因，无则删>

## 风险

<!-- 金额、数据、权限、兼容与恢复的变化；是否碰了高风险清单（docs/dev-rules/development-workflow.md#high-risk），碰了就加 risk:high 标签。 -->

风险等级：低风险 / 高风险（选一，删掉另一项；高风险需加 `risk:high` 标签，完成审核前本机 dev 安装并等用户测试后合并）

每个提交都带 `Signed-off-by`（`git commit -s`）。
