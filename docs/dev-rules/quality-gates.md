# 验证与交付门禁

只声明实际执行结果。按 [D-43](../decisions/confirmed-decisions.md#d-43)（旧记录 64），当前代码库为 3-crate 纯 Rust NSH 干净外壳 + 保留的 M3 安装/更新/托盘基线；文档门禁、日常快速门禁、许可收集校验与 M3 阶段门禁 `cargo run -p delta-cli -- verify-stage --stage M3 --plan-version 1.0 [--installer] [--ui-smoke]` 为当前有效检查。前期 M1/M2/M4/M5 阶段门禁随业务代码剥离退役，将在对应业务模块重建时重新建立；前期阶段报告仅作为历史 `reference` 保存在 `docs/evidence/`。运行结论和源码指纹写在对应 PR 或 `docs/evidence/` 下带日期的报告，本规范不预先宣称某版本通过。

## 1. 当前已存在并可运行的检查

在仓库根执行：

- `python scripts/check_docs.py`
- `python scripts/collect_third_party_licenses.py --check`
- `python scripts/quick_gate.py [--all | --base <ref>]`：日常的快速门禁，见下方[两级门禁](#gate-tiers)
- `python scripts/deps.py [--audit]`：依赖盘点与已知漏洞，见下方[依赖盘点](#dependencies)
- `git diff --check`
- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace --locked`
- `cargo run -p delta-cli -- verify-stage --stage M3 --plan-version 1.0 [--installer] [--ui-smoke]`（**当前活跃阶段门禁**）：默认执行文档、diff、格式、Clippy、工作区测试（含纯 Rust `nsh-testing::Headless` 无头测试）、`delta.nsi` 与身份契约检查及命名单元测试映射（`M3-A-01`/`02`/`07`）；`--installer` 需要固定版本的 NSIS 3.13（`python -B scripts/fetch_nsis.py`），构建四个测试身份安装包与一个测试签名发布，只真实静默安装/升级/卸载 `delta-test` / `delta-dev-test`（数据根在本次临时目录，校验 `settings/layout.json`、`settings/update.json`、哨兵文件与文件级更新前备份/恢复），全程采样可见与前台窗口，比对开发者 `delta` / `delta-dev` 安装文件哈希、HKCU 卸载键、开始菜单快捷方式与数据根目录树；`--ui-smoke` 运行 release `delta.exe --ui-smoke` 验证 NSH 隐藏窗口 0 可见窗口、零焦点抢占与 `build_info` 一致。缺 `--installer` 或 `--ui-smoke` 时对应安装/更新/UI 用例与 overall 保持 not-run；`DELTA_GATE_SKIP_MECHANICAL=1` 只用于调试安装用例，跳过的必需项使 overall 不可能为 passed

<a id="gate-tiers"></a>**两级门禁（D-38）。** 整套安装/更新门禁耗时较长，所以不在每次修改后跑：

- **整套 `verify-stage`**：发布正式版前，以及改到打包、安装、更新、签名、发布链路或 NSH 外壳基础生命周期时，在同一源码指纹下跑一次 `verify-stage --stage M3 --plan-version 1.0 --installer --ui-smoke`（D-38）。
- **快速门禁 `python scripts/quick_gate.py [--all | --base <ref>]`**：其余时候都用它，包括每个 PR、审查后的修复与按用户反馈的修复（本地 `pre-push` hook 自动传 `--base origin/main`）。目标 5 分钟内，静默、低优先级执行，依次跑：
  - 文档检查、`git diff --check`、`cargo fmt --check`；
  - 改动涉及 `scripts/`、工作流/模板/策略、许可文件或图标资源时跑 Python 脚本单测（未改图标生成器或图标资源时跳过 `test_generate_icon.py`，`--all` 全跑）；
  - 对自上次提交以来（或 `--base <ref>` 的 `merge-base` 与工作树合集）改动过的 crate 及其反向依赖跑 `clippy --all-targets -D warnings` 与 `cargo test --locked`（各库 crate 已在 `Cargo.toml` 关闭空 doctest，`delta` 二进制已关闭空测试目标）。改了 `Cargo.toml`、`Cargo.lock`、工具链、夹具、许可文件，或受影响子集与 dev-feature 扩展不匹配，或 `--base` 不可解析 / 加 `--all` 时，自动覆盖 `--workspace`。
- 远端 CI [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) 在 job 内运行 `quick_gate.py --ci-scope`（不在 `on:` 配 `paths:`，确保 `repository-quality` 必报）：纯文档改动仅跑文档/空白检查，仅改脚本/模板/`release.yml` 时加跑 Python 脚本单测并跳过 Rust，其余（含 Rust、`ci.yml`、许可、未知路径或基线不可用）跑全量检查。每周 [`.github/workflows/release.yml`](../../.github/workflows/release.yml) 按 Option A 比对 `main` `HEAD`：无新提交的静默周只跑 Linux `idle-audit`（文档、空白、脚本单测、`deps.py --audit`），有新提交或手动 `workflow_dispatch` 时先跑 `deps.py --audit` 快速失败再执行完整 Windows 构建、演练与签名校验。
- 快速门禁超过 300 秒会提示；它不写证据，不能代替整套 `verify-stage`。
- PR 里写清楚：跑了哪一级门禁、对应哪个源码指纹；跑过整套门禁的，之后的修改用快速门禁验证了什么。

<a id="dependencies"></a>**依赖盘点（D-35、D-38、[D-44](../decisions/confirmed-decisions.md#d-44)）。** 收到 Dependabot 新版本 PR 或[每周维护](development-workflow.md#weekly)时处理，结果写在对应 PR 里：

1. **还开着的 Dependabot PR**：Cargo 兼容更新与 `rust-toolchain.toml` 小版本在本机拉取该分支跑通 `python scripts/quick_gate.py`（改了 `Cargo.lock` 或工具链时覆盖整个工作区）且 CI `repository-quality`（含 Rust 格式、Clippy 与全工作区测试）通过后按低风险合并；含不兼容（主版本）变化的，或 GitHub Actions 的更新（改的是 `.github/workflows/`），按[高风险](development-workflow.md#high-risk)加 `risk:high` 等用户合并；不采用的写明原因关闭。安全修复随时尽快处理，风险分级不变。
2. **盘点** `python scripts/deps.py`：列出工作区直接依赖的 crates.io 包与 `rust-toolchain.toml` 的全部最新稳定版本（不设上游发布等待期，与 Dependabot 一致），分兼容（`cargo update -p` 可取）与不兼容（要改 `Cargo.toml`）。兼容的默认全部升级；不兼容的单独升级并跑回归，失败回退，在维护 PR 写明尝试的版本、失败命令与复查条件。工具链升级同时核对 `clippy`；同时复查 `OSS-13`/`OSS-14`（`nsh 0.8.2` 与 `nsh-longbridge` 上架进展）。
3. **漏洞** `python scripts/deps.py --audit`：用 OSV（含 RustSec 数据库）查 `Cargo.lock` 里的全部 crates.io 包。有修复版本的先升级；确实无法修复或不适用的登记到 `scripts/deps-exceptions.json`，写明原因和复查日期 `reviewBy`，同时写进维护 PR。RustSec 的“停止维护”“不健全”类告警只列出，不算失败。
4. **许可核查** `python scripts/collect_third_party_licenses.py --check`：核对全锁文件是否均落在 [15 项宽松许可白名单](architecture-and-open-source.md#license-whitelist)（含 D-43 新增的 `Apache-2.0 WITH LLVM-exception` 与 `CDLA-Permissive-2.0`）内且 `THIRD-PARTY-NOTICES.txt` 与当前锁文件一致。
5. **发布前复跑**：发布正式版、跑整套 `verify-stage` 时一并复跑盘点、`--audit` 与许可检查；`--audit` 退出码 1（有未登记的漏洞或过期例外）时不发布。新版本没升只在 PR 里说明。

联网盘点与 `--audit` 需要访问 crates.io 索引、GitHub 发行记录与 OSV，跑不起来退出码 2，记为 not-run，不写成通过。快速门禁不包含这两项。

要求 Python 3.12+ 标准库，无第三方包依赖。`check_docs.py` 校验：

1. **Gen-2 必需入口与受控 `docs/` 子目录**：校验全部必需根文档（含 `README.md` / `README.en.md` / `CHANGELOG.md` / `AGENTS.md` / `CLAUDE.md` 等）与核心治理/交付文件齐全，强制 `docs/` 仅使用白名单子目录，禁止重新引入已退役的手工登记表；
2. **阶段命名卫生**：全仓规范正本（`requirements/`、`design/`、`engineering/delivery-plan.md`、`delivery/`）无旧 `S0`–`S4` 或 `R1`–`R2` 阶段名回流；
3. **链接与锚点完整性**：内联相对链接、文件存在性与标题/显式 HTML 锚点有效（禁用引用式链接）；
4. **`CLAUDE.md` 单行软指针**：`CLAUDE.md` 仅包含 `@AGENTS.md`；
5. **需求与验收双向追溯**：[需求文档](../requirements/product-requirements.md) 的 65 项 FR/NFR、[实施路线](../engineering/delivery-plan.md) 的 33 项 AC 与 [traceability.json](../delivery/traceability.json) 双向完整映射，全部 `P0` 保持 `stage = "M2"`，且正本中引用的 `FR-*`/`NFR-*`/`AC-*` 编号均真实存在；
6. **阶段用例清单校验**：自动扫描并校验 `docs/delivery/` 下全部现存的 `m[1-7]-stage-cases.json`（当前为 `m3-stage-cases.json`）字段与需求/AC 覆盖；存在阶段计划文件 `docs/delivery/stage-plan.md` 时再交叉校验工作包引用（D-38 后计划在 issue 里，该文件已退役）；
7. **四项零依赖 CI 机械防漂移守卫**：① **工具链锁文件一致**（读取 `rust-toolchain.toml` 锁定版本，断言 `README.md` 与 `README.en.md` 精确匹配）；② **Schema 版本守卫**（抽取 `crates/**/src/**/*.rs` 中的现行 `*SCHEMA_VERSION` 常量如 `BACKUP_SCHEMA_VERSION` / `LAYOUT_SCHEMA_VERSION`，校验文档引用与代码一致）；③ **反幽灵依赖守卫**（禁止 `README.md` / `README.en.md` 现行技术栈肯定性宣称已退役的 `GPUI`、`delta-model` 或 `delta-core`）；④ **双语 `README.md` ↔ `README.en.md` 对齐**（校验二级标题 `## ` 数量一致、顶部互链切换器、磁盘 `docs/assets/*` 图片集合完全一致，以及 `README.en.md` 中全部纯中文 `docs/` 链接带 `(zh-CN)` 标识）；
8. **公开内容与秘密/本机路径/同级仓防泄露门禁**：扫描工作树（跟踪文件与未忽略的未跟踪文件），拦截本机绝对路径（Windows 盘符路径或 Unix 用户目录路径）、私钥/API Token、内嵌凭据 URL、动态发现的参考/同级仓库名以及禁止入库的 `.env`/`.sqlite`/`.db` 等敏感文件。

## 2. 工程必需门禁与前台无干扰约束

<a id="fast-gate-order"></a>
<a id="bounded-validation"></a>
<a id="temp-cleanup"></a>

| 变更范围 | 要求与证据 |
| --- | --- |
| Rust 工作区与平台层 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked` |
| 桌面外壳与组件逻辑（NSH） | 纯 Rust `nsh-testing::Headless` 无头测试（0 可见窗口、零焦点抢占）与显式 `--ui-smoke` 隐藏窗口校验；不启用拉入 QuickJS/WebView2 的 `dev` 特性 |
| 安装器、更新与静态 CRT | NSIS 3.13 测试身份 `delta-test` / `delta-dev-test` 静默安装/升级/迁移/卸载演练、回环 Ed25519 更新与文件级备份恢复、`x86_64-pc-windows-msvc` + `+crt-static` 有界 PE 普通/延迟导入审查（`binary-imports.json` 拒绝外部 MSVC CRT） |
| 依赖许可与卫生 | `python scripts/check_docs.py`、`git diff --check`、`python scripts/collect_third_party_licenses.py --check` |

`verify-stage --stage M3` 按**由快到慢快速失败顺序**串联执行：

1. 文档与公开卫生门禁（`python scripts/check_docs.py`、`git diff --check`）；
2. 静态检查（`cargo fmt`、`cargo clippy`）；
3. `cargo test --workspace --locked`（含平台、更新、凭据、备份、托盘与 `nsh-testing::Headless` 无头测试）；
4. `delta.nsi` 身份契约、第三方许可核查、测试身份安装包构建与静默安装/升级/迁移/回环更新/卸载演练，以及显式 `--ui-smoke`；
5. 从捕获的命名测试与演练结果生成用例映射，缺测试或未执行不能写 `passed`。

**有界验证与零临时残留约束**：

- 所有测试、HTTP 请求和后台任务必须设置显式超时与资源上限，严禁无界等待或无限重试。
- 测试使用系统 TEMP 下的隔离目录；stage gate 把 `DELTA_DATA_DIR`、`DELTA_DOCUMENTS_DIR` 与 `LOCALAPPDATA` 指向本次临时根，结束检查门禁根与本次新建的已知测试目录是否残留。真实 `LOCALAPPDATA/delta[-dev]` 只观察目录元数据与安装文件哈希，不能读写或修改真实通道数据（D-26，见 [安装与数据位置](data-and-security.md#install-and-data-locations)）。
- 机器可读验证报告与原始日志输出至忽略目录 `.local/reports/m3/`，仅将脱敏摘要写进 PR 或 `docs/evidence/` 下带日期的报告。
- 每条命令保存 stdout/stderr/退出码/是否超时，持有独立 Windows Job，退出或超时后先收口后代进程再回收输出管道。报告绑定 Rust/Cargo/工具链/夹具/检查器/`docs/delivery/m3-stage-cases.json` 源码 SHA-256，执行后核对未变。结果状态只用 `passed`/`failed`/`blocked`/`not-run`。

<a id="foreground-quiet"></a>

**前台无干扰约束（[D-25](../decisions/confirmed-decisions.md)，适用于产品测试、`verify-stage` 与 Agent 开发期命令）**：测试和门禁在后台运行时，不得弹出窗口、抢走焦点、发出声音或明显拖慢前台工作。

| 干扰来源 | 规则 | 自动证据 |
| --- | --- | --- |
| 子进程控制台窗口闪现（从无控制台的 Agent/IDE 启动时最常见） | 产品与门禁代码只通过统一的静默进程助手启动子进程：Windows 上设置 `CREATE_NO_WINDOW`，`stdin` 为空，`stdout`/`stderr` 捕获到报告目录；`clippy.toml` 以 `disallowed-methods` 禁止在助手模块外直接调用 `std::process::Command::new` | clippy 零警告；窗口哨兵 |
| Windows 防火墙“允许访问”对话框 | 回环测试服务只绑定 `127.0.0.1:0`（随机端口），禁止绑定 `0.0.0.0`、`::` 或固定端口；统一由测试支持模块提供 | 门禁扫描测试源码中的非回环绑定，命中即失败 |
| 崩溃/错误报告对话框（WER“已停止工作”、找不到文件/磁盘错误框） | `verify-stage` 启动即设置 `SetErrorMode(SEM_FAILCRITICALERRORS \| SEM_NOGPFAULTERRORBOX \| SEM_NOOPENFILEERRORBOX)`，由全部子进程继承；崩溃只记录退出码与日志 | 崩溃子进程无弹窗且报告为 failed |
| 交互式提示阻塞或弹出 | 测试与门禁全部非交互：CLI 确认类命令在非 TTY/空 `stdin` 下直接以错误退出；git 子进程设置 `GIT_TERMINAL_PROMPT=0`、`GCM_INTERACTIVE=never`；凭据测试只在本次运行的临时数据目录写测试凭据文件并清理，不触碰真实数据目录 | 空 `stdin` 超时内退出与隔离测试 |
| 打开浏览器、资源管理器或其他应用 | 产品命令默认不自动打开任何文件或网址，测试与门禁禁止使用；Agent 开发期同样不运行 `start`、`explorer`、`gh … --web` 等会切到前台的命令 | 窗口哨兵 |
| 声音 | 不调用系统提示音或通知；终端输出对外部数据与错误信息中的控制字符（含 BEL `\x07` 与 ANSI 转义）转义后再打印，既避免响铃也防止终端注入 | 含 `\x07` 与 ANSI 序列的夹具输出测试 |
| 抢占 CPU 拖慢前台 | `verify-stage` 将自身设为 `BELOW_NORMAL_PRIORITY_CLASS`（子进程继承），并发构建/测试默认 `max(1, 逻辑核数 - 2)`，可用 `DELTA_GATE_JOBS` 调整 | 报告记录实际优先级与并发数 |

**窗口哨兵与进程树收口**：`verify-stage` 将当前进程及继承的子进程放入 Windows Job Object（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`），执行静音命令期间用 `EnumWindows` 轮询该 Job 的可见顶层窗口；出现窗口即判 `failed`，报告保存 PID 与标题。实际优先级通过系统查询记录。依赖为 `windows-sys`（MIT OR Apache-2.0，仅在 Windows 目标启用）。

**NSH 桌面测试静音约束（D-25 / D-43）**：

- 视图组件与交互逻辑测试统一使用纯 Rust `nsh-testing::Headless`（2026-12-08 PoC 实测 release `0.01s`，测试内 Win32 `EnumWindows` 断言 `0` 可见窗口、零焦点抢占，见 [2026-12-08 NSH PoC 证据](../evidence/2026-12-08-nsh-poc.md)）；严禁为测试开启拉入 QuickJS/WebView2 的 `dev` 特性。
- 纯 Rust 画布视觉验证使用公开的 `Painter::render(size, RenderOptions)` 离屏渲染；整窗离屏快照待上游开放纯 Rust 公开 API（`OSS-16`）。
- 真实隐藏窗口冒烟测试只在显式 `--ui-smoke` 开关下运行（`delta.exe --ui-smoke`），要求 0 可见窗口、不抢前台焦点、`native_window_created: true` 与完整 `build_info`，结束后由 Job 收口。
- 后续重建行情与训练图表性能基准时，保持 Windows 11 隐藏窗口进程退出执行速度节流（EcoQoS，`execution_speed_opt_out`）并独立重算原始样本 `p50`/`p95`/`p99`，不把开发构建或微基准冒充真实完整渲染帧。
- 构建和安装均有界解析普通/延迟 PE 导入，拒绝外部 MSVC 运行库；`binary-imports.json` 纳入校验。开发机成功启动不能代替导入检查或干净机器人工实测（旧记录 19）。

## 3. 阶段完成判断

| 判断 | 必须满足的条件 |
| --- | --- |
| 实现完成 | 对应 issue 的全部可执行范围与自动检查通过，无工程缺口转交用户 |
| 独立审查通过 | 非作者按 [REVIEW](../../REVIEW.md) 核对实际 diff、代码、测试与边界，阻断问题为零；高风险 PR 先安装本机开发版再等用户实测与合并（D-38 / D-40） |
| 真实机器与私有配置验收 | 干净 Windows 机器（旧记录 19）、更新体验（旧记录 20）及未来真实私有账户/Key 在 `needs-user` issue 独立验证；未测前保持 not-run，不冒充已通过 |
