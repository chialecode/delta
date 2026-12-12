# 架构与开源复用规则

触发：新依赖、公共模块、接口、技术替换或自研通用能力。依据为 [系统架构](../design/system-architecture.md)、[技术比较](../engineering/technology-selection.md) 和 [统一接口](../design/integration-contracts.md)。

## 开源选择流程

先比较：业务适配、维护与发布、目标平台、许可/分发、集成复杂度、退出成本。记录官方 URL、查询日期、版本、归档/维护证据和未证实项；不能以 star 数或发布日期单项结论代替适配判断。稳定老库不自动淘汰，快发版也不自动可信。

同功能、同目标环境且许可适配时，优先最近功能提交/发布更活跃的方案；查 GitHub 默认分支 commit、`pushed_at`、release 与必要的近期频率。`updated_at` 不等于代码更新时间，不同功能库不按日期互替；本地源码位置和参考范围只进本机索引。

引入重大新依赖或更换基础栈前须做隔离 PoC/spike，锁定兼容版本、工具链和传递依赖，保存功能/失败/打包/PE 导入/许可证据；安装成功不算验收。上游主分支文档可能领先已发布版本，API 签名以锁定包及同版本说明为准。

按“上游配置/现成 API → 薄适配 → 最小隔离补丁 → 经记录的替换/自研”处理缺口。每个上游问题进入 [上游事项台账](../decisions/open-questions.md) 的 OSS 项，包含复现、版本、影响、临时方案、移除条件和下次复核。

- **D-22（100% 纯 Rust）**：产品运行期不引入 Python、QuickJS、WebView2 或外部 C/C++ 运行期动态库。
- **D-43（纯 Rust NSH 干净外壳）**：桌面端采用 `longbridge/nsh`（`default-features = false`，仅启用纯 Rust 特性）与 `longbridge/nsh-longbridge` 从干净空白页重建，详见 [ADR-0004](../decisions/0004-nsh-clean-shell.md)。
- **D-08（未来 AI 模型客户端）**：后续重建 AI 复盘时，参考 Codex 官方 Rust 源码自研窄模型客户端与上下文整合，边界见 [模型客户端](../design/rust-model-client.md)；通用网络/序列化/流解析继续复用开源。

<a id="license-whitelist"></a>

## 第三方许可白名单（D-42 / D-43）

项目自有源码与文档采用 MIT（[D-42](../decisions/confirmed-decisions.md#d-42)）。所有传递依赖须经 `scripts/collect_third_party_licenses.py` 基于完整 `Cargo.lock` 核验并生成 `THIRD-PARTY-NOTICES.txt`；不允许未审批的强 copyleft 许可进入锁文件。当前允许的 15 项宽松/弱 copyleft 许可白名单（按偏好序）：

- `MIT`、`Apache-2.0`、`Apache-2.0 WITH LLVM-exception`（D-43 新增，用于运行期 `winx`）、`Unicode-3.0`、`BSD-3-Clause`、`ISC`、`BSD-2-Clause`、`MPL-2.0`、`Zlib`、`0BSD`、`CC0-1.0`、`NCSA`、`BSL-1.0`、`MIT-0`、`CDLA-Permissive-2.0`（D-43 新增，用于 dev-only `webpki-roots` / `webpki-root-certs`）。
- 打包工具 NSIS 3.13 仅允许 `zlib/libpng` 许可的外壳、插件与 zlib 压缩模块，禁用 CPL-1.0 LZMA 模块（D-39）。

## 依赖方向与数据所有权

- 当前平台共享层集中在 `delta-app`，同时服务 `delta-desktop` 与 `delta-cli`；桌面视图层不直接实现安装器、更新验签或底层备份逻辑。
- 后续按需重建领域核心（如未来 `delta-core`）与数据平面（如未来 `delta-data`）时：领域核心不依赖 UI、数据库驱动、模型客户端或网络；数据平面与基础设施实现宿主定义的窄接口。
- CLI、桌面 UI、AI、批处理调用同一应用与数据服务。统一 DTO、错误、权限、数据版本和取消语义，不按前端或模型供应商复制业务逻辑。
- 模块化单体，只为当前有实际消费者的能力建 crate/模块；没有当前消费者不预建插件系统、消息总线或远程服务。
- 后续重建数据层默认以 SQLite 为控制面、业务事实、日线行情与 Rust 会话状态的主存储，Parquet/DuckDB 仅在 `OSS-10` 触发时经 `dataset_partition` 抽象接入；模型传输不拥有业务或会话仓储。
- 数值、行情复权、公司行动、训练时钟和未来可见性不能交给图表库、第三方爬虫或 LLM 自行决定。
