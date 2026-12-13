# 更新日志

记录 DELTA 面向开发与未来正式发行版的变更。早期 `v0.1.1` 发布标签已按 [D-41](docs/decisions/confirmed-decisions.md#d-41) 移除，当前无公开正式版发布（每周 `Release Build Check` 工作流仅执行只读构建、签名校验演练与 7 天产物留存，不自动创建公开 GitHub Release）。未来每个正式版以 `v0.1.x` 作为二级标题，并与 `scripts/release.py` 发布说明保持同步。

## Unreleased

### K 线图表进阶与双栏数据工作台（`旧记录 71`）

- **行情数据增量更新与画线持久化（`delta-app`、`delta-cli`）**：新增 `delta_app::market_data` 增量拉取与去重合并及 `delta-cli kline update`；数据集摘要补充最新收盘价与涨跌幅统计；新增按通道隔离的单周期 `drawings.json` 与跨周期同步 `synced_drawings.json` 持久化（`DRAWINGS_SCHEMA_VERSION = 1`）。
- **交互 K 线图表进阶（`delta-desktop`）**：新增左侧可折叠本地标的列表（搜索、现货/永续筛选、涨跌色同步与一键切图）；新增纯 Rust 指标引擎与配置面板（MA / EMA 最多 12 条自定义周期/颜色/线宽、BOLL、Volume / MACD / RSI，持久化至 `settings/layout.json`）；新增可拖拽悬浮画线条（水平线、趋势线、区间测距、10×8 80 色矩阵 + 透明度、1–4px 线宽、5 种线型、锁定、跨周期同步与精确坐标编辑弹窗）。
- **双栏 Master-Detail 数据工作台（`delta-desktop`）**：左侧可折叠下载配置面板（现货/永续、标的筛选与快捷芯片、2×4 周期网格、2×2 日期网格、吸底下载操作与进度卡）；右侧 KPI 筛选栏、本地数据集主表（一键增量更新/打开图表/删除）与真实 `candles.csv` OHLCV 明细预览表（最新 50 条 / 最早 50 条）。

### 3 区纯 Rust NSH 工作台、OKX K 线底座与独立设置窗口（`旧记录 69`）

- 交付 3 区纯 Rust NSH 桌面工作台：沉浸式 40pt 可拖拽标题栏（`TitleBarStyle::Hidden`、原生 Win11 控制按钮留白与深浅色同步）、左侧窄图标栏、中央主视图区、右侧可展开抽屉与窄图标栏（区分页面专属与全局本地数据工具），以及共享 `WorkspaceState` 的独立非模态设置窗口。
- 落地 `delta_app::market_data` OKX Public v5 现货/永续历史 K 线分页拉取、限流退避（429/50011）、中途取消与通道隔离本地去重存储，以及复用的 `delta-cli kline`（`download` / `list` / `read` / `delete` / `symbols`）与首版交互蜡烛图页。

### D-43 · 纯 Rust NSH 干净桌面底座重建（`旧记录 65`）

- 切换桌面端至纯 Rust `longbridge/nsh` + `longbridge/nsh-longbridge`，清理前期 `gpui-kit` 前端与 M1–M5 业务代码，确立 3-crate（`delta-app`、`delta-desktop`、`delta-cli`）纯 Rust 底座基线（[D-43](docs/decisions/confirmed-decisions.md#d-43)、[ADR-0004](docs/decisions/0004-nsh-clean-shell.md)）。
- 完整保留 M3 平台与桌面运维基础设施：编译期通道身份与版本校验、双通道路径隔离与 `delta.lock`、Win32 系统托盘常驻与 `--restore-args` 状态恢复、`settings/layout.json` 原子写入与坏档自愈、同 SID 单实例控制管道、D-32 Win32 DPAPI 通道熵加密凭据、D-41 Ed25519 签名更新客户端与排除 `credentials/` 且防符号链接逃逸的更新前 SHA-256 备份，以及 NSIS `3.13` 按用户安装器与 `+crt-static` PE 导入表静态审查。

### 工具链、依赖与许可证

- 按 [D-44](docs/decisions/confirmed-decisions.md#d-44) 移除依赖 7 天上游发布等待冷却期，将 `.github/dependabot.yml` 全部生态检查频率调整为每日检查，同步升级 `scripts/deps.py`（`旧记录 72`）。
- 将工具链锁定版本自 Rust `1.99.1` 升级至 **`1.100.0`**（`rust-toolchain.toml`，`旧记录 10`）。
- 将工作区依赖 `zip` 升级至 `=9.9.0` 并同步更新 `THIRD-PARTY-NOTICES.txt`（`旧记录 62`）；按 [D-42](docs/decisions/confirmed-decisions.md#d-42) 确立项目自有源码与文档采用 MIT 许可证。
- 按 [文档治理政策](docs/governance/documentation-policy.md) 将废弃的 `1.41 MB` GPUI 时期 885-crate 依赖许可 JSON 快照归档至 Git 历史提交 `历史版本`。

### CI、安全门禁与文档同步

- 收敛至 Gen-2 自动化文档治理（退役手工 `document-registry.json`，新增工具链锁文件、Rust Schema 常量、反幽灵依赖与双语 README 四项零依赖机械防漂移守卫）。
- 在 `.github/workflows/ci.yml` 新增零第三方 Action 依赖的机械 DCO `Signed-off-by` 校验步骤，并补齐 `.github/` 工作流与策略镜像静态契约测试 `scripts/test_workflows.py`。
- 升级 `scripts/check_docs.py` 支持零硬编码动态同级 `.git` 仓库与工作树通用目录防串仓泄漏扫描，并在 `scripts/quick_gate.py` 中将 `docs/assets/` 纳入 docs-only 快速路径。
- 新增 `crates/delta-desktop/tests/uishots.rs` 与 `scripts/capture_docs_shots.py` 无头几何断言和 Direct2D 离屏双主题 PNG 导出管线（覆盖 3 区 K 线图表进阶、双栏数据工作台、独立设置窗与 `EmptyShellPage`），同步刷新 `README.md`、`README.en.md`、快速上手指南与 CLI 运维参考。
