# 教训

开发中踩过、值得后来者避开的坑。每条：**规则** → 原因 → 证据（PR 号或日期）→ 出现次数。出现 3 次的提升进[开发规则](docs/dev-rules/development-workflow.md#lessons)或 [AGENTS](AGENTS.md)，并从这里删除。对其他项目也适用的教训，去那些仓库开 issue 分享。

## 本机环境

- **从 Agent 命令里启动常驻程序要先脱离作业对象。** Agent 的命令沙箱结束时会结束作业里的全部进程，托盘常驻的开发版会被一起关掉；先经 `explorer.exe` 启动，再核对进程不在活动作业里（已写进 `install-dev`，D-36）。证据：2026-11-22。出现 1 次。
- **Windows 11 会对隐藏窗口的进程节流（EcoQoS）。** 同一二进制的帧时间可以成倍波动；性能测量进程要退出执行速度节流并在报告记录 `power_throttling`，提高优先级无效（[质量门禁](docs/dev-rules/quality-gates.md)）。证据：TEST-03（2026-11-09）。出现 1 次。
- **在 Windows 上用 Python 或脚本改文本文件要保留原换行符。** Python 的 `Path.write_text` 会把 `\n` 写成 `\r\n`，整个文件被改成 CRLF，文档检查与源码匹配型测试随之失败。读写用字节或 `newline=""`。证据：2026-11-24 另一个项目。出现 1 次。

## 测试与 CI

- **测试里不要写死会过期的日期。** 固定的过期时间、证书有效期或“未来”日期到期后测试会突然失败；用相对当前时间计算。证据：2026-11-24 另一个项目的 CI。出现 1 次。
- **冷启动的子进程要用显式就绪信号，而不是固定等待。** 刚重新构建的 debug 可执行文件冷启动慢，按固定 2 s 等待持锁会偶发失败；改为等子进程发出持锁就绪信号。证据：TEST-02（2026-11-12）。出现 1 次。

## 打包与安装

- **安装器的压缩算法也要过许可证白名单。** NSIS 的安装器外壳与 zlib 模块是 zlib/libpng 许可，但 LZMA 模块是带链接例外的 CPL-1.0，会静态进每个安装包；本仓的安装包只用 zlib（D-39）。证据：[#22](https://github.com/chialecode/delta/issues/22)。出现 1 次。
- **NSIS 的 `GetOptions` 认不出整段加了引号的参数。** Rust 与 Python 给带空格的参数整段加引号（`"/LOG=<带空格的日志路径>"`），`GetOptions` 取不到值；先把 `"/LOG=` 换成 `/LOG="` 再取。值里的 `/` 也会被当成下一个选项的开头，所以传给安装器的路径一律先换成反斜杠（`Path::join` 拼出的 `.local/reports/...` 就带 `/`）。`/D=` 则必须放在最后且不加引号，否则 NSIS 不认它，还会混进别的参数。证据：[#22](https://github.com/chialecode/delta/issues/22) 的安装冒烟。出现 1 次。
- **makensis 打不开超过 260 个字符的路径。** 门禁在 `%TEMP%` 下暂存安装内容，暂存目录名带身份、版本和 UUID，再加上第三方许可证的长文件名就超过 MAX_PATH，`File` 报 “failed opening file”，单独在仓库目录里打包却正常；暂存目录名要短，编译失败时把 makensis 的最后几行写进错误信息（日志所在的临时目录会被门禁删掉）。证据：[#22](https://github.com/chialecode/delta/issues/22) 的 M3 门禁。出现 1 次。

## 桌面框架（NSH）

- **`[patch.crates-io]` 不会匹配低于精确锁定版本的 Git 源码版本号。** `nsh-longbridge` 依赖 `longbridge/nsh` `main` 分支（其 `Cargo.toml` 版本为 `0.8.0`），若依赖声明写成 `=0.8.1`，根 `[patch.crates-io]` 不会生效且会因缺失 `main` API 编译失败；须声明 caret `version = "0.8"` 才能命中补丁（同时 `nsh-base` 没有 `svg` 特性，`svg` 在 `nsh-core` 与 `nsh-platform-windows` 上）。证据：[#64](https://github.com/chialecode/delta/issues/64)（2026-12-08 NSH PoC）。出现 1 次。
- **不要对隐藏的 NSH 窗口用 Win32 `PrintWindow` 截屏，也不要为截图开启 `dev` 特性。** `nsh-platform-windows` 的 `window_proc` 不处理 `WM_PRINT`/`WM_PRINTCLIENT` 且隐藏时 `is_paintable` 为 `false`，而内部 `render::snapshot` 仅经拉入 QuickJS/WebView2 的 `dev` 特性暴露（违反 D-22）；纯 Rust 静音验证使用 `nsh-testing::Headless` 与公开的 `Painter::render`。证据：[#64](https://github.com/chialecode/delta/issues/64)（2026-12-08 NSH PoC）。出现 1 次。
