# 证据与调研索引

本目录保存带日期和版本边界的调研、快照与验证记录；reference 文档不代表未声明范围已经验收。

| 文件 | 范围 |
| --- | --- |
| [2026-12-08 纯 Rust NSH 技术验证（PoC）](2026-12-08-nsh-poc.md) | 按 [D-43](../decisions/confirmed-decisions.md#d-43) / [ADR-0004](../decisions/0004-nsh-clean-shell.md) 切换桌面栈前的五项实测：Rust `1.99.1` 纯 Rust 依赖图（232 crate、0 C/QuickJS/WebView2）、`+crt-static` PE 导入审查（`16.06 MiB`、28 个系统 DLL）、340 包许可核查、`nsh-testing::Headless` D-25 静音测试、1,000 根 K 线 `Canvas` 微基准及 Windows 上游缺口 |
| [2026-11-07 GPUI 合理性复盘与金融数据底座调研](2026-11-07-stack-and-data-research.md)、[2026-11-07 上游快照](2026-11-07-upstream-snapshot.json) | 历史参考（D-20 重建期）：GPUI 合理性复盘、美股/ETF 与加密现货数据接口/开源项目比较、本地自动化数据平面设计；第 4 节为 M1 计划 v2.1 自审与美国网络出口公共端点实测 |
| [M1 阶段报告](2026-11-08-m1-stage-report.md)、[M2 阶段报告](2026-11-09-m2-stage-report.md)、[M3 阶段报告](2026-11-12-m3-stage-report.md)、[M4 阶段报告](2026-11-14-m4-stage-report.md)、[M5 阶段报告](2026-11-15-m5-stage-report.md) | 历史阶段证据（D-43 剥离前期 M1/M2/M4/M5 业务代码前的实现、门禁、审核与未测边界；M3 的安装/更新/托盘机制在 D-43 中保留演进） |
| [2026-11-08 GPUI Kit spike](2026-11-08-m2-gpui-kit-spike.md)、[依赖许可盘点](2026-11-08-dependency-licenses.md)、[官方 Rust ccxt POC](2026-11-08-ccxt-rust-poc.md) | 历史参考：前期 M1/M2 隔离 spike、885 包旧锁文件许可盘点与 `ccxt =4.5.91` 实测 |
| [2026-09-26 技术调研](2026-09-26-technology-research.md)、[上游快照](2026-09-26-upstream-snapshot.json) | 首轮 crates.io、PyPI、npm 与官方仓库查询记录（历史基线对照） |
| [2026-09-26 Codex Rust 研究](2026-09-26-model-client-research.md)、[快照](2026-09-26-model-client-snapshot.json) | Codex 官方固定提交源码、API 与许可证核查 |
| [2026-09-26 文档框架验证](2026-09-26-documentation-framework.md) | 初始文档门禁与负向夹具验证记录 |
