# 验证与交付门禁

只声明实际执行结果。文档、Cargo、`cargo run -p delta-cli -- verify-stage --stage M1 --plan-version 2.6`（M1 实际结果见 [M1 阶段报告](../evidence/2026-11-08-m1-stage-report.md)）以及 M2 的 `cargo run -p delta-cli -- verify-stage --stage M2 --plan-version 1.0 [--live] [--ui-smoke] [--ui-bench]`、依赖边界检查与按用户打包验证均已建立（M2 结论见 [M2 阶段报告](../evidence/2026-11-09-m2-stage-report.md)）；M3 的安装程序与更新门禁已建立（结论见 [M3 阶段报告](../evidence/2026-11-12-m3-stage-report.md)）；M4 的训练门禁已建立（结论见 [M4 阶段报告](../evidence/2026-11-14-m4-stage-report.md)）。运行结论和源码指纹写在对应 PR 或 `docs/evidence/` 下带日期的报告，本规范不预先宣称某版本通过。

## 1. 当前已存在并可运行的检查

在仓库根执行：

- `python scripts/check_docs.py`
- `python scripts/quick_gate.py [--all | --base <ref>]`：日常的快速门禁，见下方[两级门禁](#gate-tiers)
- `python scripts/deps.py [--audit]`：依赖盘点与已知漏洞，见下方[依赖盘点](#dependencies)
- `git diff --check`
- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace --locked`
- `cargo run -p delta-cli -- verify-stage --stage M1 --plan-version 2.6 [--live]`
- `cargo run -p delta-cli -- verify-stage --stage M2 --plan-version 1.0 [--live] [--ui-smoke] [--ui-bench]`
- `cargo run -p delta-cli -- verify-stage --stage M3 --plan-version 1.0 [--installer] [--ui-smoke]`（**已建立**，结果见 [M3 阶段报告](../evidence/2026-11-12-m3-stage-report.md)）：默认执行文档、diff、格式、Clippy、工作区测试（M3-G-01～05）、`delta.nsi` 与身份契约（M3-G-06）和命名单元测试映射（M3-A-01/02/07）；`--installer` 需要固定版本的 NSIS 3.13（`python -B scripts/fetch_nsis.py`），构建四个测试身份安装包与一个测试签名发布，只真实静默安装/升级/卸载 `delta-test` / `delta-dev-test`（数据根在本次临时目录），全程采样可见与前台窗口，比对开发者 `delta` / `delta-dev` 安装文件哈希、HKCU 卸载键、开始菜单快捷方式与数据根目录树，并要求同一源码指纹下 M1 v2.6、M2 v1.0 报告已通过。缺 `--installer` 时安装/更新用例与 overall 保持 not-run；`DELTA_GATE_SKIP_MECHANICAL=1` 只用于调试安装用例，跳过的必需项使 overall 不可能为 passed
- `cargo run -p delta-cli -- verify-stage --stage M4 --plan-version 1.0 [--ui-smoke] [--ui-bench]`（**已建立**，结果见 [M4 阶段报告](../evidence/2026-11-14-m4-stage-report.md)）：默认执行文档、diff、格式、Clippy、工作区测试（M4-G-01～05）、架构与训练端口静态边界核查（M4-G-06）及 `M4-A-01～16` 命名测试与端到端校验（未来哨兵截断、撮合与费用手算夹具、Schema 5 迁移备份与真实账本隔离、崩溃恢复与三路确定性重放、双协议 AI 回环、CLI 与无头 UI 一致性）；`--ui-smoke` 运行 release `delta.exe --m4-ui-smoke` 隐藏原生窗口冒烟；`--ui-bench` 运行 release `delta.exe --m4-ui-bench` 实测 1,000 根可见历史＋默认指标连续 300 步“下一根”交互延迟（独立重算 p50/p95/p99，要求 `execution_speed_opt_out`、0 可见窗口、焦点未变且 `p95 <= 100.0 ms`）；`M4-A-18` 校验同一源码指纹下 M1 v2.6、M2 v1.0（`--ui-smoke --ui-bench`）、M3 v1.0（`--installer --ui-smoke`）报告全部 passed。缺 `--ui-smoke` 与 `--ui-bench` 时 `M4-K03` / `M4-A-17` 与 overall 保持 not-run；人工 `M4-M-01`（[#21](https://github.com/chialecode/delta/issues/21)）与真实模型 `M4-L-01`（[#16](https://github.com/chialecode/delta/issues/16)）保持 not-run
- `cargo run -p delta-cli -- verify-stage --stage M5 --plan-version 1.0 [--ui-smoke] [--ui-bench] [--live-data]`（**已建立**，结果见 [M5 阶段报告](../evidence/2026-11-15-m5-stage-report.md)）：默认执行文档、diff、格式、Clippy、全量测试、依赖漏洞审计与盘点（`deps.py --audit` 退出码 2 记为 not-run）、架构检查（`M5-G-01～07`），以门禁进程跨进程驱动 `delta-cli training` 在回环行情夹具上完成准备数据→练习账户开局→快捷成交/限价/改单/撤销→推进→CLI 与宿主四路重放哈希一致与 DTO 一致→放弃结算（`M5-K03`），并把 `M5-A-01～14、17` 映射到实际测试结果；`--ui-smoke` 跑 release 隐藏窗口冒烟，`--ui-bench` 跑 `M5-K02` 连续播放（每步 p95 ≤ 100 ms、实际间隔 p95 ≤ 200 ms，门禁按原始样本重算）；`--live-data` 在临时资料库对真实公开源跑一次比特币 `1d`/`4h`/`1h` 全量准备、增量与 `1h` 候选池计时（`M5-K01` / `M5-L-01`），结果与录制夹具分开声明，网络不可用记 not-run。`M5-A-16` 要求同指纹 M1～M4 回归报告。建议用 release 构建运行（`cargo run --release -p delta-cli -- verify-stage --stage M5 ...`），使真实数据准备耗时反映产品构建。

<a id="gate-tiers"></a>**两级门禁（2026-11-14 用户决定）。** M1～M4 的 `verify-stage` 合起来约 20 分钟，所以不再在每次修改后跑：

- **整套 `verify-stage`**：发布正式版前，以及改到打包、安装、更新、签名或发布链路时，在同一源码指纹下跑一次（D-38）。
- **快速门禁 `python scripts/quick_gate.py [--all | --base <ref>]`**：其余时候都用它，包括每个 PR、审查后的修复与按用户反馈的修复（本地 `pre-push` hook 自动传 `--base origin/main`）。目标 5 分钟内，静默、低优先级执行，依次跑：
  - 文档检查、`git diff --check`、`cargo fmt --check`；
  - 改动涉及 `scripts/`、工作流/模板/策略、许可文件或图标资源时跑 Python 脚本单测（未改图标生成器或图标资源时跳过 `test_generate_icon.py`，`--all` 全跑）；
  - 对自上次提交以来（或 `--base <ref>` 的 `merge-base` 与工作树合集）改动过的 crate 及其反向依赖跑 `clippy --all-targets -D warnings` 与 `cargo test --locked`（各库 crate 已在 `Cargo.toml` 关闭空 doctest，`delta` 二进制已关闭空测试目标）。改了 `Cargo.toml`、`Cargo.lock`、工具链、夹具、许可文件，或受影响子集不是唯一的 dev-feature 扩展 crate（例如仅改 `delta-cli` 或多 crate 子集，只单独改 `delta-desktop` 保持 `-p delta-desktop`），或 `--base` 不可解析 / 加 `--all` 时，自动覆盖 `--workspace`（避免 `-p` 丢弃工作区特性统一造成跨特性整仓重编与重复缓存）。
- 远端 CI [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) 在 job 内运行 `quick_gate.py --ci-scope`（不在 `on:` 配 `paths:`，确保 `repository-quality` 必报）：纯文档改动仅跑文档/空白检查，仅改脚本/模板/`release.yml` 时加跑 Python 脚本单测并跳过 Rust，其余（含 Rust、`ci.yml`、许可、未知路径或基线不可用）跑全量检查。每周 [`.github/workflows/release.yml`](../../.github/workflows/release.yml) 按 Option A 比对 `main` `HEAD`：无新提交的静默周只跑 Linux `idle-audit`（文档、空白、脚本单测、`deps.py --audit`），有新提交或手动 `workflow_dispatch` 时先跑 `deps.py --audit` 快速失败再执行完整 Windows 构建、演练与签名校验。
- 快速门禁超过 300 秒会提示；它不写证据，不能代替整套 `verify-stage`。
- PR 里写清楚：跑了哪一级门禁、对应哪个源码指纹；跑过整套门禁的，之后的修改用快速门禁验证了什么。

<a id="dependencies"></a>**依赖盘点（D-35、D-38）。** [每周维护](development-workflow.md#weekly)时做一次，结果写在维护 PR 里：

1. **还开着的 Dependabot PR**：Cargo 兼容更新与 `rust-toolchain.toml` 小版本在本机拉取该分支跑通 `python scripts/quick_gate.py`（改了 `Cargo.lock` 或工具链时覆盖整个工作区）且 CI `repository-quality`（含 Rust 格式、Clippy 与全工作区测试）通过后按低风险合并；含不兼容（主版本）变化的，或 GitHub Actions 的更新（改的是 `.github/workflows/`），按[高风险](development-workflow.md#high-risk)加 `risk:high` 等用户合并；不采用的写明原因关闭。安全修复随时尽快处理，风险分级不变。
2. **盘点** `python scripts/deps.py`：列出工作区直接依赖的 crates.io 包与 `rust-toolchain.toml` 满 7 天（与 Dependabot 冷却期相同）的新版本，分兼容（`cargo update -p` 可取）与不兼容（要改 `Cargo.toml`）。兼容的默认全部升级；不兼容的单独升级并跑回归，失败回退，在维护 PR 写明尝试的版本、失败命令与复查条件。工具链升级同时核对 `clippy`。
3. **漏洞** `python scripts/deps.py --audit`：用 OSV（含 RustSec 数据库）查 `Cargo.lock` 里的全部 crates.io 包。有修复版本的先升级；确实无法修复或不适用的登记到 `scripts/deps-exceptions.json`，写明原因和复查日期 `reviewBy`，同时写进维护 PR。RustSec 的“停止维护”“不健全”类告警只列出，不算失败。
4. **发布前复跑**：发布正式版、跑整套 `verify-stage` 时一并复跑盘点和 `--audit`；`--audit` 退出码 1（有未登记的漏洞或过期例外）时不发布。新版本没升只在 PR 里说明。

两个命令都要联网（crates.io 索引、GitHub 发行记录、OSV），跑不起来退出码 2，记为 not-run，不写成通过。快速门禁不包含这两项。

要求 Python 3.12+ 标准库，无第三方包依赖。`check_docs.py` 校验：

1. 全部自有 Markdown 均已在 [document-registry.json](../governance/document-registry.json) 登记，且 `kind/status/owner/scope/reviewed/basis` 合法；
2. `currentStage` 与 `retireAfter` 按里程碑序（`M1 < M2 < M3 < M4 < M5 < M6 < M7`）一致，防止跨阶段遗留过程文档；
3. 全仓 `active`/`draft` 正本无旧 `S0`–`S4` 或 `R1`–`R2` 阶段名回流；
4. 内联相对链接、文件存在性与标题/显式 HTML 锚点有效；
5. `CLAUDE.md` 仅包含 `@AGENTS.md`；
6. [需求文档](../requirements/product-requirements.md) 的 62 项 FR/NFR、[实施路线](../engineering/delivery-plan.md) 的 30 项 AC 与 [traceability.json](../delivery/traceability.json) 双向完整映射，且正本中引用的 `FR-*`/`NFR-*`/`AC-*` 编号均真实存在；
7. 若存在当前阶段用例清单（`docs/delivery/<currentStage 小写>-stage-cases.json`），自动校验用例字段与阶段需求覆盖；存在阶段计划文件 `docs/delivery/stage-plan.md` 时再交叉校验工作包引用（D-38 后计划在 issue 里，该文件已退役）；
8. **公开内容与秘密/本机路径门禁**：扫描工作树（跟踪文件与未忽略的未跟踪文件）及 Git 暂存区，拦截本机绝对路径（Windows 盘符路径或 Unix 用户目录路径）、本地外部参考路径泄露（`reference/delta`、`external/github.com`）、私钥/API Token、内嵌凭据 URL 以及禁止入库的 `.env`/`.sqlite`/`.db` 等敏感文件。

## 2. M1 产品工程必需门禁（已建立）

<a id="fast-gate-order"></a>
<a id="bounded-validation"></a>
<a id="temp-cleanup"></a>

| 变更范围 | 要求与证据 |
| --- | --- |
| Rust 核心与数据平面 | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked` |
| 美股/ETF 与加密数据源适配（纯 Rust） | 免 Key 公共源（欧易 OKX 公共行情、Binance 公开行情镜像与归档、Coinbase/Bitstamp/Kraken 稳定币、Frankfurter、Yahoo Chart v8、东方财富 `push2his`）与官方 API（Tiingo）录制报文回放、分页游标事务推进、限流退避、拆股/分红交叉核验与缺失诊断测试；可开关的 live 探针结果单独记录 |
| 交易日历与时区 | `XNYS`/`XNAS` 节假日、13:00 ET 半日市、`America/New_York` 夏令时及加密 `24×7` UTC 切分对照测试（AC-21） |
| 账本、FIFO 与多币种估值 | AC-01～07、AC-22 独立手算期望对照（含主力富途牛牛 CSV 与欧易 OKX 现货 CSV）、Decimal 精度/守恒性质测试、`USD`/`USDT`/`USDC` 独立估值验证 |
| 存储与备份恢复 | SQLite 迁移幂等、故障注入无半笔事件、Backup API 一致性快照与哈希核验、新目录一致性恢复校验（AC-09）、导出/删除预览与日志脱敏（AC-20 子集） |
| 后台作业隔离与技术指标（纯 Rust） | `delta-app` 后台同步/连接器作业超时、取消与异常响应隔离恢复（AC-16）；Rust 指标手算对照与未来哨兵截断（AC-11） |

B 在 M1-W06 建立纯 Rust 统一验证入口 `cargo run -p delta-cli -- verify-stage --stage M1 --plan-version 2.6`，按**由快到慢快速失败顺序**串联执行：

1. 文档与公开卫生门禁（`python scripts/check_docs.py`、`git diff --check`）；
2. 静态检查（`cargo fmt`、`cargo clippy`）；
3. `cargo test --workspace` 执行 core/data/app 测试，实际包顺序由 Cargo 决定；
4. SQLite 百万行 POC、跨进程凭据文件/独占锁、超时进程树与管道收口、初始化库的非 TTY 删除/递归范围与静音崩溃；
5. 从捕获的命名测试结果生成验收映射，缺测试或未执行不能写 pass；
6. 显式开启的真实网络探针（`--live`，与离线确定性门禁分开统计）。

**有界验证与零临时残留约束**：

- 所有测试、HTTP 请求和后台作业必须设置显式超时与资源上限，严禁无界等待或无限重试。
- 测试使用系统 TEMP 下的隔离目录；stage gate 把 `DELTA_DATA_DIR`、`DELTA_DOCUMENTS_DIR` 与 `LOCALAPPDATA` 指向本次临时根，结束检查门禁根与本次新建的已知测试目录是否残留。真实 `LOCALAPPDATA/delta[-dev]` 只观察目录元数据，不能读写个人金融数据；该观测不等于全系统文件追踪（D-26，见 [安装与数据位置](data-and-security.md#install-and-data-locations)）。
- 机器可读验证报告与原始日志输出至忽略目录 `.local/reports/<阶段小写>/`（如 `m1`、`m2`），仅将脱敏摘要写进 PR 或 `docs/evidence/` 下带日期的报告。
- 每条 docs/diff/fmt/clippy/test 命令保存 stdout/stderr/退出码/是否超时；每条命令持有独立 Windows Job，直接子进程退出或超时后先收口后代进程，再回收输出管道。错误或 POC panic 也写 failed 报告，不能早退丢失证据。报告绑定 Rust/Cargo/工具链/夹具/检查器源码 SHA-256，执行后核对未变。命名测试映射的 elapsed_ms=0 表示未单独计时，实际套件耗时在 command 记录中；结果状态只用 passed/failed/blocked/not-run。POC-D06 独立历史实测在证据文档保存，本次 gate 未重跑则标 not-run；私有服务同样 not-run。

<a id="foreground-quiet"></a>

**前台无干扰约束（[D-25](../decisions/confirmed-decisions.md)，适用于产品测试、`verify-stage` 与 Agent 开发期命令）**：测试和门禁在后台运行时，不得弹出窗口、抢走焦点、发出声音或明显拖慢前台工作。

| 干扰来源 | 规则 | 自动证据 |
| --- | --- | --- |
| 子进程控制台窗口闪现（从无控制台的 Agent/IDE 启动时最常见） | 产品与门禁代码只通过统一的静默进程助手启动子进程：Windows 上设置 `CREATE_NO_WINDOW`，`stdin` 为空，`stdout`/`stderr` 捕获到报告目录；`clippy.toml` 以 `disallowed-methods` 禁止在助手模块外直接调用 `std::process::Command::new` | clippy 零警告；窗口哨兵 |
| Windows 防火墙“允许访问”对话框 | 回环测试服务只绑定 `127.0.0.1:0`（随机端口），禁止绑定 `0.0.0.0`、`::` 或固定端口；统一由测试支持模块提供 | 门禁扫描测试源码中的非回环绑定，命中即失败 |
| 崩溃/错误报告对话框（WER“已停止工作”、找不到文件/磁盘错误框） | `verify-stage` 启动即设置 `SetErrorMode(SEM_FAILCRITICALERRORS \| SEM_NOGPFAULTERRORBOX \| SEM_NOOPENFILEERRORBOX)`，由全部子进程继承；崩溃只记录退出码与日志 | 注入一个崩溃子进程的自测：无窗口出现且报告为 failed |
| 交互式提示阻塞或弹出 | 测试与门禁全部非交互：CLI 确认类命令在非 TTY/空 `stdin` 下直接以错误退出（测试显式传 `--yes`）；git 子进程设置 `GIT_TERMINAL_PROMPT=0`、`GCM_INTERACTIVE=never`；凭据测试只在本次运行的临时数据目录写 `delta-test-<run-id>` 凭据文件并清理，不触碰真实数据目录 | 空 `stdin` 下确认命令在超时内退出的测试 |
| 打开浏览器、资源管理器或其他应用 | 产品命令默认不自动打开任何文件或网址（打开动作需显式 `--open`），测试与门禁禁止使用；Agent 开发期同样不运行 `start`、`explorer`、`gh … --web` 等会切到前台的命令 | 窗口哨兵 |
| 声音 | 不调用系统提示音或通知；终端输出对外部数据（行情字段、账单文本、错误信息）中的控制字符（含 BEL `\x07` 与 ANSI 转义）转义后再打印，既避免响铃也防止终端注入 | 含 `\x07` 与 ANSI 序列的夹具输出测试 |
| 抢占 CPU 拖慢前台 | `verify-stage` 将自身设为 `BELOW_NORMAL_PRIORITY_CLASS`（子进程继承），并发构建/测试默认 `max(1, 逻辑核数 - 2)`，可用 `DELTA_GATE_JOBS` 调整；live 探针保持默认关闭 | 报告记录实际优先级与并发数 |

**窗口哨兵与进程树收口**：`verify-stage` 将当前进程及继承的子进程放入 Windows Job Object（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`），执行静音命令期间用 `EnumWindows` 轮询该 Job 的可见顶层窗口；出现窗口即判 failed，报告保存 PID 与标题。实际优先级通过系统查询记录。该哨兵不观测其他进程的全部桌面窗口。依赖为 `windows-sys`（MIT OR Apache-2.0，仅在 Windows 目标启用）。

M2 起的桌面测试沿用同一约束：界面逻辑测试使用 GPUI 测试平台，不创建真实窗口；真实窗口冒烟测试只在显式开关下运行，窗口创建时不激活、不置前，结束后由 Job 收口；该类测试的哨兵改为检查“焦点是否被切走”。M2 细化见 M2 计划 S-22（计划已归档于 Git 历史，结果见 [M2 阶段报告](../evidence/2026-11-09-m2-stage-report.md)）：视图逻辑测试统一用 `gpui-kit` `test-support` 无头窗口（2026-11-08 A spike 实测 0 可见窗口、前台焦点不变，见 [spike 证据](../evidence/2026-11-08-m2-gpui-kit-spike.md)）；真实窗口只在 `verify-stage --ui-smoke` / `--ui-bench` 显式运行。

M2 门禁已建立。无 `--ui-smoke --ui-bench` 时 K02/K06/A20 与 overall 保持 not-run，退出 0 只表示已执行检查无失败；完整阶段自检使用两个显式开关。原生 HWND 必须有有效尺寸、实际图表/表格绘制计数与原始帧样本，门禁独立重算 p50/p95/p99 并拒绝 dev 构建或切片样本冒充 release 帧。首屏为 5 个新进程的 AC-02 工作台，常规交互 300 次，100k 表格/图表各 20 预热＋300 实测帧；报告说明隐藏窗口、OS loader/缓存与定时器口径。Windows 11 会对隐藏/后台窗口的进程施加执行速度节流（EcoQoS），使同一二进制的帧时间成倍波动（2026-11-09 同机实测图表 p95 约 39 ms 对 8.6 ms），因此测量进程在保持低优先级的同时退出执行速度节流，报告记录 `power_throttling`，门禁只接受 `execution_speed_opt_out` 下的样本；门槛本身不变。测试清理须先关闭窗口、join 宿主并断言成功，不能静默忽略锁导致的残留。

M2-K04 用真实两通道静态 CRT 包执行包内 CLI 安装、外部 CLI 卸载及安装目录内自卸载拒绝，核对数据与未知文件保留。构建和安装有界解析普通/延迟 PE 导入，拒绝外部 MSVC 运行库；`binary-imports.json` 纳入文件哈希清单。开发机的成功启动不能代替该导入检查或干净机器检查（[#19](https://github.com/chialecode/delta/issues/19)）。

## 3. 阶段完成判断

| 判断 | 必须满足的条件 |
| --- | --- |
| 实现完成 | 阶段对应 issue 的全部可执行范围与自动检查通过，无工程缺口转交用户 |
| 独立审查通过 | 非作者按 [REVIEW](../../REVIEW.md) 核对实际 diff、代码、测试与数据质量边界，阻断问题为零；高风险 PR 等用户合并（D-38） |
| 真实私有账户/Key 验收 | 用户按 [#15](https://github.com/chialecode/delta/issues/15) 提供真实配置后独立验证；未测前保持 not-run，不冒充已通过 |
