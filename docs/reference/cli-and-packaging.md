# DELTA CLI、环境变量与打包运维参考

本文是当前 `main`（3 区纯 Rust NSH 工作台、OKX K 线图表进阶与双栏数据工作台 + M3 安全/打包基线）的命令行、环境变量、通道路径、本地行情存储、DPAPI 凭据、命名管道 IPC 与 NSIS/Ed25519 打包契约速查手册，全部条目均对齐 `crates/delta-desktop/src/`、`crates/delta-cli/src/` 与 `crates/delta-app/src/` 实际源码。

## 1. 桌面端参数（`delta` / `delta-dev`）

| 参数 | 说明 |
| --- | --- |
| `--data-dir <dir>` | 覆盖本次运行的应用数据目录（4 级优先级：`--data-dir` > `DELTA_DATA_DIR` > 可执行文件同级 `.delta-portable` 标记 -> `<exe_dir>/data` 旁路 `%LOCALAPPDATA%` > 通道默认 `%LOCALAPPDATA%\<identity>`）；不可写时立即失败不回退 |
| `--background` | 启动后驻留系统托盘且不显示主窗口（若托盘注册失败则退化为任务栏最小化且不抢焦点）；若同身份实例已在运行则静默退出 |
| `--ui-smoke [--data-dir <dir>]` | 在临时目录执行静音隐藏窗口 NSH 挂载冒烟与 `settings/layout.json` 读写校验，输出 JSON 并断言 0 可见窗口、0 焦点抢占 |
| `--build-info` | 输出 JSON 构建元数据（`product`、`version`、`channel`、`identity`、`source_fingerprint`） |
| `--version` / `-V` | 输出 `<identity> <version> (<channel>)` |
| `--help` / `-h` | 输出桌面端可用参数列表 |
| `--restore-args <hex>` | 由安装器更新重启时传入，还原更新前的命令行参数（十六进制编码；非法输入返回退出码 `2`） |
| `--verification-resident` | 门禁专用隐藏常驻验证模式，仅限测试身份（`delta-test` / `delta-dev-test`）或源码构建，正式版与 `delta-dev` 一律拒用（退出码 `2`） |

## 2. 命令行工具子命令（`delta-cli`）

所有 `delta-cli` 正常输出与错误均采用终端安全转义后的 RFC 8259 JSON（过滤/转义 C0/C1 控制字符）。全局参数 `--data-dir <dir>` 与 `--channel <release|dev|source>` 支持 `--flag value` 或 `--flag=value`；非正式版构建传入 `--channel release` 会被 `channel_isolation` 拒绝。

### 2.1 历史 K 线行情命令（`delta-cli kline`）

直接复用 `delta_app::market_data::MarketDataService`，与桌面端共享 `<data_dir>\market_data\` 存储及通道隔离校验：

| 子命令 | 用法与参数 | 说明 |
| --- | --- | --- |
| `kline download` | `kline download --symbol <sym> [--market spot\|swap] [--timeframe 1m\|5m\|15m\|30m\|1h\|4h\|1d\|1w] [--range 7d\|30d\|90d \| --start <ts> [--end <ts>]] [--exchange okx] [--include-unconfirmed] [--base-url <url>]` | 从 OKX Public v5 分页拉取历史 K 线并去重写入 `candles.csv` + `meta.json`；默认 `exchange=okx`、`market=spot`、`timeframe=15m`、`range=30d`；`--start`/`--end` 支持毫秒时间戳、RFC3339 或 `YYYY-MM-DD`，不可与 `--range` 混用 |
| `kline update` | `kline update --symbol <sym> [--market spot\|swap] [--timeframe <tf>] [--exchange okx] [--base-url <url>]` | 按本地已有数据集最新时间增量拉取并去重合并新 K 线，返回更新后的数据集摘要（含最新收盘与涨跌幅） |
| `kline list` | `kline list` | 列出当前数据目录下全部本地 K 线数据集摘要（按 `updated_at_ms` 倒序） |
| `kline read` | `kline read --symbol <sym> [--market spot\|swap] [--timeframe <tf>] [--exchange okx] [--start <ts>] [--end <ts>] [--limit <n>]` | 按可选时间区间与尾部条数上限读取本地已存储的升序 OHLCV K 线记录 |
| `kline delete` | `kline delete --symbol <sym> [--market spot\|swap] [--timeframe <tf>] [--exchange okx]` | 删除指定本地 K 线数据集目录及其对应的单周期 `drawings.json` |
| `kline symbols` | `kline symbols [--exchange okx] [--market spot\|swap] [--online] [--base-url <url>]` | 返回内置精选标的列表；加 `--online` 时实时请求 OKX Public v5 标的目录 |

### 2.2 凭据、控制、打包、签发与门禁命令

| 子命令 | 用法与参数 | 说明 |
| --- | --- | --- |
| `credential` | `credential set\|get\|delete [--provider <p>] [--user <u>] [--prefix <delta-test-*>] [--stdin]` | 读写/删除数据目录内 DPAPI 加密凭据；`set` 强制要求 `--stdin`（拒绝 `--secret` 命令行传密，长度上限 16,384 字节），`get` 只返回不透明引用 `credential://<ns>:<provider>` 不回显明文；默认 `provider=tiingo`、`user=default` |
| `package-build` | `package-build [--identity delta-dev\|delta-test\|delta-dev-test] [--version <v>] [--out-dir <dir>]` | 静态 CRT（`+crt-static`）Release 编译 + PE 导入表审查 + NSIS `3.13` 打包至 `dist/`（同时写出 `.package.json` 旁车并清理同身份旧包）；别名 `installer-build`；禁止直接构建 `delta` 正式包 |
| `install-dev` | `install-dev [--package <setup.exe>] [--test-identity]` | 校验旁车哈希后静默安装/升级本机 `delta-dev`（加 `--test-identity` 指向 `delta-dev-test`）并经桌面壳脱离 Job Object 启动 `--background`，回执含 `sourceFingerprint` / `gitHeadSha` / `dirty` 并写入 `.local/reports/m3/install-dev/` |
| `release-keygen` | `release-keygen [--key-file <file>]` | 生成正式版 Ed25519 私钥（默认 `%APPDATA%\delta-release\update-signing.key`）并提示同步更新 `crates/delta-app/src/release-signing-key.json` 与 `release-keys/release-signing-key.json`；拒绝覆盖已有文件，拒绝写进 Git 仓库内 |
| `release-build` | `release-build --version 0.1.N [--key-file <file>] [--out-dir <dir>]` 或加 `--test-identity --key-file <tmp>` | 构建并签名正式版或测试身份发布包，输出 `*-setup-<ver>-x64.exe`、`latest.json` 与 `*.sig`；默认输出至 `.local/reports/m3/release` |
| `release-verify` | `release-verify --dir <dir> --version 0.1.N` | 使用编译内置公钥验证签名发布包完整度、版本、哈希及篡改拒装行为 |
| `release-rehearse` | `release-rehearse` | 在隔离 `delta-test` 身份使用一次性临时密钥完整演练打包、安装、签名升级与篡改拒装，回执绑定并校验 `sourceFingerprint` 与 `gitHeadSha` |
| `update-test-source` | `update-test-source --release-dir <dir> [--seconds <n>]` | 启动本地 `127.0.0.1` 环回 HTTP 更新源供测试身份演练（`10..=14400` 秒，默认 `1800`） |
| `control` | `control focus\|quit-for-update [--identity <id>] [--timeout-secs <n>]` | 向运行中同身份实例的命名管道发送聚焦或优雅退出指令（超时 `1..=120` 秒，默认 `30`）；跨身份调用返回 `CONTROL_IDENTITY` |
| `verify-stage` | `verify-stage --stage M3 --plan-version 1.0 [--installer] [--ui-smoke]` | 运行完整 M3 阶段自动化门禁，生成带源码指纹的报告至 `.local/reports/m3/` |
| `--build-info` / `--version` / `--help` | 无附加参数 | 输出构建元数据 JSON、版本字符串或子命令帮助 |

诊断与迁移专用子命令（仅用于测试与兼容诊断，非日常安装入口）：`package-portable-build [--out-dir <dir>]`、`package-install [--package-dir <dir>] [--local-app-data <dir>] [--out-dir <dir>] [--channel <ch>]`、`package-uninstall [--local-app-data <dir>] [--channel <ch>]`。

## 3. 环境变量参考

### 3.1 运行期与门禁脚本环境变量

| 变量 | 适用范围 | 说明 |
| --- | --- | --- |
| `DELTA_DATA_DIR` | `delta` / `delta-cli` | 覆盖应用数据根目录（低于 `--data-dir`，高于可执行文件同级 `.delta-portable` 标记与 `%LOCALAPPDATA%\<identity>`）；开发/源码构建仍禁止指向正式版目录 |
| `DELTA_DOCUMENTS_DIR` | `delta` / `delta-cli` | 覆盖用户文档根目录（默认经 Win32 `SHGetKnownFolderPath(FOLDERID_Documents)` 解析），影响 `exports/` 与 `backups/` 默认路径 |
| `DELTA_MAKENSIS` | `delta-cli package-build` / `release-build` | 显式指定 `makensis.exe` 路径（未设置时默认查找 `.local/tools/nsis-3.13/makensis.exe`） |
| `DELTA_DEV_AUTO_INSTALL` | `delta-cli install-dev` | 设为 `0` 时跳过对真实 `delta-dev` 的自动安装并输出跳过回执（不影响 `delta-dev-test`） |
| `DELTA_RELEASE_SIGNING_KEY` / `UPDATE_SIGNING_KEY_PEM` | `delta-cli release-build` | 发布签名私钥（支持 32 字节十六进制或 PKCS#8 Ed25519 PEM），仅正式发布未指定 `--key-file` 时生效；优先读 `UPDATE_SIGNING_KEY_PEM` |
| `DELTA_UPDATE_SOURCE` / `DELTA_UPDATE_PUBLIC_KEY` | `delta-test` 更新演练 | 仅为门禁测试身份覆盖环回更新源 URL 与一次性测试公钥（正式版与开发版不可用） |
| `DELTA_GATE_JOBS` | `delta-cli verify-stage` | 控制完整门禁并发构建数 |
| `DELTA_GATE_SKIP_MECHANICAL` | `delta-cli verify-stage` | 设为 `1` 时跳过部分前置机械步骤（仅调试门禁使用） |
| `DELTA_TEST_ROOT` | Rust 单元/集成测试 | 重定向测试临时目录根路径（默认使用系统临时目录） |
| `DELTA_EXPORT_DOCS_SHOTS` | `cargo test -p delta-desktop --test uishots` | 设为 `1` 时将 Direct2D 离屏渲染的双主题工作台截图原子导出至 `docs/assets/{hero-shell,data-workbench}-{light,dark}.png` |
| `DELTA_REFERENCE_DIR` | `scripts/check_docs.py` | 指定外部只读参考索引目录以执行参考项目名防泄露扫描 |
| `CARGO_BUILD_JOBS` / `CARGO_INCREMENTAL` | Cargo 构建与打包 | 推荐设为 `4` / `0`，平衡 4 核构建速度与 `target/` 体积 |

### 3.2 编译期环境变量（仅由打包器注入 `build.rs`）

| 变量 | 说明 |
| --- | --- |
| `DELTA_CHANNEL` | 编译期通道：`release` 或 `dev`（未设置时默认为 `source`） |
| `DELTA_IDENTITY` | 编译期身份：`delta`、`delta-dev`、`delta-test`、`delta-dev-test`（`build.rs` 强校验与 `DELTA_CHANNEL` 一致） |
| `DELTA_VERSION` | 编译期语义版本号（覆盖 `Cargo.toml` 版本并写入 Windows `VERSIONINFO`） |
| `DELTA_SOURCE_FINGERPRINT` | 打包器注入的源码指纹（未打包源码构建为 `source`） |

> 注：DELTA 的 D-25 静音低优先级约束（`BELOW_NORMAL_PRIORITY_CLASS`、`SetErrorMode`、`CREATE_NO_WINDOW`、`QuietJobObject`）在 `delta-app` 与 `scripts/_quiet.py` 中默认无条件生效，无需额外环境变量开启。

## 4. 四身份隔离、配置与本地行情目录结构

| 身份 | 通道 | 安装目录（固定） | 应用数据目录（默认） | 可执行文件 | 互斥量 / 命名管道 | AUMID | 在线更新 |
| --- | --- | --- | --- | --- | --- | --- | :---: |
| `delta` | `release` | `%LOCALAPPDATA%\Programs\delta` | `%LOCALAPPDATA%\delta` | `delta.exe` / `delta-cli.exe` | `delta-instance` / `\\.\pipe\delta-control` | `delta.app` | GitHub Releases（Ed25519） |
| `delta-dev` | `dev` | `%LOCALAPPDATA%\Programs\delta-dev` | `%LOCALAPPDATA%\delta-dev` | `delta-dev.exe` / `delta-dev-cli.exe` | `delta-dev-instance` / `\\.\pipe\delta-dev-control` | `delta.app.dev` | 否（本地 `install-dev`） |
| `delta-test` | `dev` | `%LOCALAPPDATA%\Programs\delta-test` | `%LOCALAPPDATA%\delta-test` | `delta-test.exe` / `delta-test-cli.exe` | `delta-test-instance` / `\\.\pipe\delta-test-control` | `delta.app.test` | 仅环回测试源 |
| `delta-dev-test` | `dev` | `%LOCALAPPDATA%\Programs\delta-dev-test` | `%LOCALAPPDATA%\delta-dev-test` | `delta-dev-test.exe` / `delta-dev-test-cli.exe` | `delta-dev-test-instance` / `\\.\pipe\delta-dev-test-control` | `delta.app.dev-test` | 否 |
| 源码构建 | `source` | 未安装 | 默认同 `delta-dev`（建议 `DELTA_DATA_DIR` 隔离） | `delta.exe` / `delta-cli.exe` | 无安装身份互斥量（依赖 `delta.lock`） | `DELTA.DELTA.Source` | 否 |

应用数据目录核心文件布局：

- `<data_dir>\settings\layout.json`（`LAYOUT_SCHEMA_VERSION = 1`）：持久化 `close_action`（`"minimize_to_tray"` 或 `"quit"`）、`active_page`（`"chart"` / `"data"`）、`theme_mode`（`"light"` / `"dark"` / `"system"`）、`right_sidebar_open`、`right_sidebar_tool` 与 `chart_display`（涨跌色、网格/高低点/最新价线/标的栏开关、主图 MA/EMA/BOLL 参数样式与副图 `volume`/`macd`/`rsi`/`none`）；未知字段经 `#[serde(flatten)]` 保留，坏档自动回退默认值。
- `<data_dir>\settings\shell-state.json`（`SHELL_STATE_SCHEMA_VERSION = 1`）：保存更新重启前后的窗口/托盘恢复状态。
- `<data_dir>\market_data\<exchange>\<market>\<symbol>\<timeframe>\`：`candles.csv`（严格升序去重 OHLCV）、`meta.json`（`DATASET_SCHEMA_VERSION = 1`，含最新收盘与涨跌摘要）及单周期 `drawings.json`（`DRAWINGS_SCHEMA_VERSION = 1`）；跨周期同步画线保存在 `<symbol>\synced_drawings.json`。全部读写经通道隔离检查、符号链接拒收与临时文件原子重命名完成。
- `<data_dir>\delta.lock`：Win32 `LockFileEx(LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY)` 独占锁，进程退出或异常终止时由操作系统自动释放。

## 5. DPAPI 凭据、命名管道 IPC 与签名更新契约

- **DPAPI 加密凭据（`D-32`，`crates/delta-app/src/credentials.rs`）**：
  - 存储路径：`<data_dir>\credentials\<namespace>\<provider_hex>.<user_hex>.bin`，文件头 `DELTA-CRED-1\n` + Win32 `CryptProtectData`（`CRYPTPROTECT_UI_FORBIDDEN`，当前用户范围）密文。
  - 附加熵绑定 `"{namespace}\n{provider}\n{account_user}"`；跨槽位、跨通道、跨用户或跨机器复制密文均无法解密。解密后原始堆缓冲通过 `write_volatile` + `compiler_fence(SeqCst)` 零化。
- **同 SID 命名管道 IPC（`crates/delta-app/src/instance.rs`）**：
  - 管道属性：`PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE` + `PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS`。
  - 服务端逐连接核验客户端进程与服务端同 Windows Session 且同用户 SID，并核验请求体中的 `identity` 一致，否则返回 `rejected` 且不触发宿主回调；响应状态枚举为 `ok`、`busy`、`save-failed`、`rejected`。
- **Ed25519 更新签名（`D-41`，`crates/delta-app/src/update.rs`）**：
  - 签名域 `delta-update-v1`，签名原文为 `delta-update-v1\n{channel}\n{version}\n{file}\n{sha256}`；编译内置公钥 `crates/delta-app/src/release-signing-key.json` 与仓库镜像 `release-keys/release-signing-key.json` 由单测强校验逐字节一致。
  - 正式版仅允许白名单 HTTPS 主机（`github.com`、`api.github.com`、`objects.githubusercontent.com`、`release-assets.githubusercontent.com`），安装包上限 `512 MiB`，支持 `.partial` Range 断点续传，自动检查周期 24 小时。

## 6. NSIS 3.13 安装器参数与退出码

NSIS 模板 `crates/delta-cli/installer/delta.nsi` 固定使用 `SetCompressor zlib`、`RequestExecutionLevel user`、`Unicode true`、`ManifestDPIAware true`（忽略 `/D=` 参数，强制安装至 `%LOCALAPPDATA%\Programs\<identity>`），卸载键位于 `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\app.desktop.<identity>`。

- 支持参数：`/S`（静默安装）、`/RELAUNCH`（安装后重启应用）、`/DELTAARGS=<hex>`（向重启进程传递 `--restore-args`）、`/LOG=<file>`（追加安装日志）。
- 退出码约定：

| 退出码 | 含义 |
| :---: | --- |
| `0` | 安装或升级成功 |
| `1` / `2` | 用户取消 / NSIS 常规中止 |
| `3` | 运行中的 DELTA 响应 `busy` 或保存失败，安装安全中止并保持原版本 |
| `4` | 发送 `quit-for-update` 后超过 35 秒仍未退出，绝不强杀进程 |
| `5` | DELTA 拒绝退出请求 |
| `6` | 同身份另一安装器实例正在运行（`<identity>-setup` 互斥量冲突） |
| `7` | 目标安装目录已存在其他程序的 `Uninstall.exe`，拒绝覆盖 |
| `8` | 目标文件正被占用无法写入，保持原有安装与卸载信息不变 |
| `9` | 便携版迁移辅助流程失败 |

## 7. 仓库自动化门禁脚本（`scripts/`）

| 脚本 | 常用命令 | 职责 |
| --- | --- | --- |
| `scripts/quick_gate.py` | `python -B scripts/quick_gate.py [--all \| --base <ref>]` | 日常快速门禁（文档、diff、fmt、脚本单测、反向依赖裁剪 clippy & test）；`--ci-scope` 供 CI 路径分类 |
| `scripts/check_docs.py` | `python -B scripts/check_docs.py` | Gen-2 文档治理、相对链接与锚点、FR/NFR/AC 追踪、工具链/Schema/反幽灵依赖/双语 README 守卫、Git Index 双快照与动态同级仓名防泄露 |
| `scripts/fetch_nsis.py` | `python -B scripts/fetch_nsis.py [--force]` | 拉取并 SHA-256 校验 NSIS `3.13` 便携包至 `.local/tools/nsis-3.13/` |
| `scripts/capture_docs_shots.py` | `python -B scripts/capture_docs_shots.py [--check]` | 运行 `delta-desktop` 无头几何断言并导出/校验 `docs/assets/{hero-shell,data-workbench}-{light,dark}.png` |
| `scripts/deps.py` | `python -B scripts/deps.py --audit` | 基于 `Cargo.lock` 执行 OSV（RustSec）漏洞与最新稳定版盘点（[D-44](../decisions/confirmed-decisions.md#d-44) 无等待冷却期；例外登记于 `scripts/deps-exceptions.json`） |
| `scripts/collect_third_party_licenses.py` | `python -B scripts/collect_third_party_licenses.py --check` | 核验 `Cargo.toml`/`Cargo.lock` 覆盖、15 项宽松许可白名单与 `THIRD-PARTY-NOTICES.txt` 漂移校验 |
| `scripts/generate_icon.py` | `python -B scripts/generate_icon.py --check` | 校验品牌图标 `icon*.svg` / `icon*.ico` 逐字节确定性一致 |
| `scripts/clean_artifacts.py` | `python -B scripts/clean_artifacts.py` | 清理过期 `target/` 中间产物与临时目录 |
| `scripts/release.py` | `python -B scripts/release.py --help` | 每周只读 `Release Build Check` 版本计划与签名校验辅助 |
