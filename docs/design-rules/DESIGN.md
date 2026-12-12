# DELTA UI 与交互约束

适用于桌面窗口、组件、图表、状态和文案变更（当前按 [D-43](../decisions/confirmed-decisions.md#d-43) 为纯 Rust NSH 干净空白外壳，后续业务页面按需逐步重建）。工作流见 [交互设计](../design/interaction-and-workflows.md)，金融口径草案见 [金融规则](../design/financial-engine.md)。

## 桌面与图表设计基线

1. **纯 Rust NSH 框架与核心解耦（D-43 / ADR-0004）**：按 [ADR-0004](../decisions/0004-nsh-clean-shell.md)，桌面层不拥有独立金融公式、SQL 或指标口径。桌面框架采用长桥新一代纯 Rust **`longbridge/nsh`**（`default-features = false`，仅启用 `svg`/`plot` 纯 Rust 特性，不引入 QuickJS/WebView2）与组件库 **`longbridge/nsh-longbridge`**，从干净空白页开始逐步构建工作台；主题与色彩令牌统一通过 `nsh_longbridge::provide_theme_scope(ScopeTokens::new())` 及语义令牌管理，支持浅色/深色主题并与 Windows 标题栏深浅色同步。
2. **图表与高频绘制基线**：后续重建行情与训练 K 线时，优先基于 NSH 纯 Rust `Canvas` / `CanvasNode` 配合外层视口滑动窗口（`visible_range` 滚轮缩放与拖拽平移切片）进行批量绘制（PoC 实测 1,000 根 K 线 3,072 条 `CanvasOp` 微基准 release `p50 = 0.092ms`、`p95 = 0.127ms`，见 [2026-12-08 NSH PoC 证据](../evidence/2026-12-08-nsh-poc.md)）；`Decimal` 仅在绘制边界转换。是否引入 Windows `gpu_view` 视 `OSS-15`（`longbridge/nsh#4923`）与实测帧时决定。
3. **信息层次与可读性**：重建业务视图时遵循“范围与数据质量（含数据源、同步时点、复权口径、缺失告警）→ 主要结果 → 分项解释 → 原始证据”的信息层次。金额使用等宽数字/右对齐（跟踪 `OSS-17` / `longbridge/nsh#4869` `font-feature-settings`）、明确币种和符号；缺失值不可显示成 0。涨跌采用符号与文字配合颜色，并支持两种市场配色习惯。
4. **诚实能力边界**：主导航只开放已可用功能；当前干净外壳仅呈现清晰简洁的空白状态与受支持的窗口/托盘/更新交互，不放置不可点击的空壳业务入口。后续 AI 面板显示当前模型、数据范围、运行/取消状态和可打开证据；内部协议名称不进入普通用户操作流。
5. **简洁布局与高信息密度方向**：保留清晰克制的桌面信息密度与明晰层级（可读基准字号、发丝分隔线、明确主次操作与状态栏反馈），具体页面布局随业务模块重建逐页落地。

## 必须覆盖的状态

随对应业务能力重建，空库、数据同步中、局部缺失（`partial`）、离线、鉴权/限流失败、保存失败、取消、过期报告、恢复失败均须给出明确原因与下一操作。流式 AI 文本在校验前标生成中；保存失败不能显示已保存。

键盘可操作导航、导入、表格、笔记、图表控制与对话框；保留焦点，`Esc` 行为一致。中文输入法组合态不能误提交；125%/150% 缩放、小窗口和长数字不遮挡关键操作。

## 证据要求

桌面与 UI 变更按 D-25 前台无干扰约束执行自动验证：

- **无头组件与交互测试**：统一使用纯 Rust `nsh-testing::Headless`（0 可见窗口、不抢焦点，不启用拉入 QuickJS/WebView2 的 `dev` 特性）。
- **画布离屏渲染验证**：纯 Rust 画布视觉验证使用公开的 `Painter::render(size, RenderOptions)` Direct2D 离屏 PNG 渲染；整窗离屏 `snapshot()` 待上游开放纯 Rust 公开 API（`OSS-16`）。
- **真实隐藏窗口冒烟**：通过 `delta.exe --ui-smoke` 与 `verify-stage --stage M3 --plan-version 1.0 --installer --ui-smoke` 验证 0 可见窗口、零焦点抢占。
- 自动测试与真实输入法/缩放人工检查分别记录；达到 NFR 性能必须实测硬件、数据量、窗口和统计口径。
