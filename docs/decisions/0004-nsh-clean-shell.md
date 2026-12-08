# ADR-0004：基于纯 Rust NSH 重建干净桌面外壳（替代 GPUI）

日期：2026-12-08；状态：accepted（[D-43](confirmed-decisions.md#d-43)，Issue [#64](https://github.com/chialecode/delta/issues/64)，替代 [ADR-0003](0003-first-round-stack.md) 与 D-21 的 GPUI 桌面选型；保留 D-22 100% 纯 Rust 约束）；责任：维护者。关联证据：[2026-12-08 纯 Rust NSH PoC 证据](../evidence/2026-12-08-nsh-poc.md)。

## 1. 背景与约束

1. **桌面框架升级与重头打磨需求**：前期基于 `gpui-kit =0.9.0`（锁定 `gpui-pre =0.3.11`）构建了 M1～M5 完整原型，锁文件膨胀至 885 个第三方依赖（含 `dwrote`/`option-ext`/`cbindgen` 等 MPL-2.0 依赖）且与上游长期快照强耦合。用户决定放弃前期堆砌的 GPUI 与 M1/M2/M4/M5 业务代码，切换至长桥新一代纯 Rust 桌面框架 **`longbridge/nsh`** 与组件库 **`longbridge/nsh-longbridge`**，从一个干净的空白桌面页开始逐步重建产品能力（Issue [#64](https://github.com/chialecode/delta/issues/64)）。
2. **必须保持的工程与产品不变量**：
   - **100% 纯 Rust（D-22）**：产品运行期零 Python、零 QuickJS/WebView2、零 C/C++ 运行期库（`default-features = false`，仅启用纯 Rust 特性）。
   - **Windows 首发与独立分发（NFR-07 / NFR-11）**：保留 `x86_64-pc-windows-msvc` + `+crt-static` 静态运行库构建、PE 导入审查、D-26 通道隔离（`delta` / `delta-dev`）、D-32 DPAPI 凭据文件、D-36/D-37 Win32 系统托盘与关闭策略、D-39/D-40 NSIS 3.13 按用户安装器、D-41 Ed25519 签名更新与每周 `Release Build Check`、D-42 MIT 许可基线以及 D-25 前台无干扰门禁。

## 2. 候选与 PoC 证据

在独立隔离环境中按 Rust `1.99.1`（`edition = "2024"`、`x86_64-pc-windows-msvc`、`+crt-static`）完成了 `longbridge/nsh` + `longbridge/nsh-longbridge` 五项门禁实测（详数据见 [2026-12-08 NSH PoC 证据](../evidence/2026-12-08-nsh-poc.md)）：

- **版本与兼容性锁定**：`nsh-longbridge` `0.1.0`（`rev 6a78f98b9c0a4512fb77a9c0b7924a712e85fdcd`）依赖 `main` 分支 API（`input_modality`、`Dialog::auto_focus`），无法直接对 crates.io `nsh-* = "=0.8.1"` 编译；通过工作区根 `[patch.crates-io]` 将 `nsh-{core,base,engine,macros,platform-windows,testing}` 补丁至 `longbridge/nsh` `rev 0b172b6e3a3145dc55602dd3ef4302f026080b80`（其 crate 版本为 `0.8.0`，因此依赖声明须用 `version = "0.8"`），待上游 `nsh 0.8.2` 发布至 crates.io 后移除该 patch（登记 `OSS-13`）。
- **纯 Rust 与静态 CRT**：启用 `default-features = false` 及纯 Rust 特性（`nsh-core["svg"]`、`nsh-base["plot"]`、`nsh-platform-windows["plot", "svg"]`）后，Windows x64 活动依赖图仅 232 个 crate（225 个运行期），`0` 个 `cc` / `rquickjs` / `onig` / `webview2` / `ring` / 原生 `links` 库；冷构建耗时 `172.35s`，产物 `16.06 MiB`，PE 导入仅含 28 个 Windows 内置系统 DLL、0 个延迟加载 DLL、0 个外部 MSVC CRT DLL。
- **静音测试与画布性能**：`nsh-testing::Headless` 在 release 下 `0.01s` 通过，Win32 `EnumWindows` 实测 `0` 可见窗口、不抢焦点；1,000 根 K 线 `Canvas` 微基准（3,072 条 `CanvasOp`）release 中位数 `p50 = 0.092ms`、`p95 = 0.127ms`。
- **许可证核查**：340 个锁定包中 0 个 copyleft，全部自带本地 `LICENSE`；新增两种宽松许可需纳入白名单：`Apache-2.0 WITH LLVM-exception`（运行期 `winx 0.36.5`）与 `CDLA-Permissive-2.0`（仅 `[dev-dependencies]` 的 `webpki-roots` / `webpki-root-certs`）。

## 3. 决定与理由（D-43）

1. **桌面技术栈切换为 `longbridge/nsh` + `longbridge/nsh-longbridge`**：
   - 替代 D-21 / ADR-0003 的 `gpui-kit` 桌面选型，彻底移除 `gpui-kit` / `gpui-pre` 及其 MPL-2.0 传递依赖。
   - 采用 NSH 声明式组件 + `nsh-longbridge` 主题令牌体系（`provide_theme_scope`）构建干净的空白主窗口，并通过 `QuitMode::Explicit`、`WindowAttributes::close_on_press = Some(false)` 与 `.on_close_press` 承接关闭最小化到托盘与 `--background` 静默常驻。
   - 保持 `AppOptions::single_instance = false`，由 DELTA 既有 `delta_app::instance::SingleInstance`（命名互斥量与同会话/同 SID 校验的命名管道 `focus` / `quit-for-update`）继续作为唯一单实例与控制通道所有者，避免与 NSIS 安装器及 `install-dev` 协议冲突。
2. **精简为 3-crate 工作区（`delta-app`、`delta-desktop`、`delta-cli`）**：
   - 删除前期 M1/M2/M4/M5 业务 crate（`delta-core`、`delta-data`、`delta-model`）、业务数据/账本/AI/训练模块、历史业务夹具（`tests/fixtures/{calendar,libraries,market_data,statements}`）与历史阶段用例文件（`docs/delivery/m{1,2,4,5}-stage-cases.json`）。
   - 保留 `crates/delta-app` 名称与平台基础设施（`identity`、`paths`、`process`、`instance`、`version`、`update`、`credentials`、`release-signing-key.json`，新增文件级 `backup` 与 `error`），避免改动 `scripts/release.py`、`.github/workflows/ci.yml` 与 `.github/workflows/release.yml` 等高风险链路，并为后续按需重建领域 crate 保留清晰分层。
   - 保留 `crates/delta-desktop` 的 Win32 `Shell_NotifyIconW` 托盘线程、生命周期控制桥接、图标与 `VERSIONINFO` 资源、`settings/layout.json` 持久化，以及 `crates/delta-cli` 的 NSIS 3.13 打包、安装、开发版更新、签名发布与 M3 门禁。
3. **文档治理与需求追踪如实归位**：
   - 保留全部稳定需求编号（`FR-*`/`NFR-*`）、验收样本编号（`AC-01`～`AC-33`）与产品原则；6 份业务设计正本保留并标为 `draft`（作为后续重建草案），历史 M1～M5 阶段报告与 GPUI spike 保持 `reference`；追踪表将已剥离的业务需求重置为 `planned`（`evidence: []`），仅保留已实际保留并验证的外壳、安装与门禁项（`NFR-07`、`NFR-08`、`NFR-11`）为 `implemented`。
4. **扩展第三方宽松许可白名单**：
   - 在许可收集器与架构规则中新增 `Apache-2.0 WITH LLVM-exception` 与 `CDLA-Permissive-2.0`，保持零 copyleft、离线可核对。

## 4. 影响、退出条件与上游跟踪

- **数据与安装兼容性**：不改变 D-26 目录布局、`delta` / `delta-dev` 通道隔离、`settings/layout.json` 与 `settings/update.json` 格式、`delta.nsi` 静默/升级/卸载协议及 `tests/fixtures/release/v0.1.1/` 签名回归基线；更新前备份由原 SQLite Backup API 改为纯文件级数据根快照与 SHA-256 清单（`delta_app::backup`），待后续重建数据库层时再重新接入事务一致性快照。
- **已知上游跟踪项（见 [上游事项台账](open-questions.md)）**：
  - `OSS-13`：`nsh 0.8.2` 发布至 crates.io 后移除根 `Cargo.toml` 的 `[patch.crates-io]`。
  - `OSS-14`：`nsh-longbridge` 发布至 crates.io 后由 git pin 迁移为注册表版本依赖。
  - `OSS-15`：跟踪 `longbridge/nsh#4923`（Windows `gpu_view` 支持），按需评估高密度图表 GPU 视图。
  - `OSS-16`：跟踪纯 Rust 离屏整窗 `snapshot()` 公开 API（当前 `nsh_platform_windows::render::snapshot` 为 `pub(crate)` 且仅经拉入 QuickJS/WebView2 的 `dev` 特性暴露；现阶段以 `nsh-testing::Headless` 与 `Painter::render` 作为纯 Rust D-25 验证路径）。
  - `OSS-17`：跟踪 `longbridge/nsh#4869`（`Text` `font-feature-settings`），重建金融数值表与行情头时用于等宽数字（`tnum`）。
- **退出策略**：桌面层仅消费 `delta-app` 及后续领域服务的公开接口与状态模型；若 NSH 在 Windows 渲染、输入法或缩放上出现不可解决的上游阻塞，可在不重做平台、安装更新与未来领域核心的前提下替换 `crates/delta-desktop` 视图层。
