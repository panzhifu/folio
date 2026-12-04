# Folio 开发入口

Folio 是 Rust + GPUI Kit 原生阅读器，不嵌 WebView。格式、排版、存储等引擎 crate 零 GPUI 依赖，folio-app 是唯一 GPUI 依赖方。

先读 [工程规范](doc/工程规范.md) 和 [软件架构](doc/软件架构.md)，再按 [文档索引](doc/文档索引.md) 读本次领域。规则登记在 [config/folio-governance.json](config/folio-governance.json)，使用方式见 [治理使用](doc/治理使用.md)。用户明确指令优先；计划不覆盖规范，现状以代码为准。

## 修改与验证

- 先核对源码、配置、测试与工作区改动，保留他人工作。
- 规则、依赖、文档入口或技能修改后运行 `cargo xtask governance`；能提供历史基准时加 `--base <git-ref>`。UI/crate 边界修改还运行 `cargo xtask boundaries`。
- `cargo xtask change-plan` 只报告 checkout 和验证类别；不会自动执行全量测试。
- 迭代只跑本轮新增/修改用例，例如 `cargo test -p <crate> --lib <用例名>`。全量 `cargo test --workspace --lib` 或 CI 同款等用户要求“推送”时再跑。
- 测试放被测文件底部，点名导入公开项；不用 `use super::*`，避免 GPUI 的 test 属性宏冲突。已有独立测试文件按现状维护。
- 纯注释清理可用 `cargo xtask comment-check <base> <path>...`，另审 rustdoc、doc test、SAFETY 和工具指令。优先删重复说明和历史流水，保留单位、特殊值、兼容与生命周期约束。
- 修改架构同时更新现状文档；不引用已删除的 doc/development.md、doc/design/ 或 doc/README_zh.md。

## 架构与路径

- app 的目标依赖方向：shell → features → components → services → foundation；host/platform 提供平台能力。既有越界登记基线，只减不增。
- 生产 `cfg(mobile)` 只放 host/platform；遗留与测试门控由边界检查分别处理。
- `folio-model` 只放多个 crate 共用的数据；格式不认识存储/网络，排版不识别具体格式。
- 格式写回 API 仍未实现；配置仍在 core，不因计划存在就搬进零业务依赖的 base。
- `tests/fixtures/local/` 放不入库的真书；合成与有许可的 fixtures 可入库。
- `reference/` 是只读参考克隆（含 AGPL），不入库、不参与构建。scratch 放已忽略的 target 下；不把临时文件混入当前 change。

## 常用命令与平台

`cargo run` 启动桌面。Linux 构建需要 fontconfig、Wayland、xkbcommon 开发包；听书需要 libclang 和 libspeechd 头，运行需要可用 Vulkan 驱动。

Android 交付按以下三步，cargo-ndk 必须带 `-P 26`（nativewindow 从 API 26 才有，应用 minSdk 也是 26）：

```bash
cargo ndk -t arm64-v8a -P 26 -o crates/folio-app/android/app/src/main/jniLibs build --release -p folio-app
(cd crates/folio-app/android && ./gradlew assembleRelease)
adb install -r crates/folio-app/android/app/build/outputs/apk/release/app-release.apk
```

cargo-ndk 4.x 作为链接器外壳是正常行为，错误看后续 clang/ld.lld；jniLibs 的带 hash 副本由 Gradle excludes 处理，不手动删除。

**不主动查看手机，也不主动驱动它。** 装完包就停：不启动、不点按、不滑动、不截图，界面由用户自己看。用户**在同一条指令里明确要求**截图/查看时才做那一次（默认走 `.agents/skills/scrcpy-android` 的虚拟显示；用户另说「直接截主屏」才用 `adb exec-out screencap`），做完立刻停手，不顺势接着导航 —— 没有新的明确指令就不再看第二眼。`adb shell input` 只允许打到虚拟显示（`-d <display>`），绝不操作用户主屏。编译通过、装包成功、进程活着，都不等于「可以看一眼」。

## 本机 fork 与依赖源码

两台开发机共同开发这个项目，本地路径不同：Windows 当前机器在 `D:\Github`，另一台 Linux 机器在 `/home/noke/Code`。Folio 的 Cargo 构建**不直接使用这些工作树**，而是按根清单和 `crates/folio-app/Cargo.toml` 里的 `git` + `rev` 从 `~/.cargo/git/checkouts/` 取源码；改依赖源码时先改对应机器上的 fork，再推送并同步 rev，不直接改 Cargo checkout，也不提交仓库外 path 覆盖。临时验证的 path 覆盖只放在本地未入库的 Cargo 配置（用户级配置或 `target/scratch` 下的 `--config` 文件），不改仓库清单。

### Windows 当前机器（`D:\Github`）

| 路径 | 远端 | 角色 | 本机现状 |
| --- | --- | --- | --- |
| `D:\Github\folio` | `ssh://git@ssh.github.com:443/panzhifu/folio.git` | 本应用仓库 | 当前工作区，基于远端 `main` `9464785` |
| `D:\Github\gpui-folio` | `ssh://git@ssh.github.com:443/panzhifu/gpui-folio.git` | `gpui-pre` 五包与 `folio-curl` 的 fork；翻页、页面捕获、字体补丁、多色标渐变、真字形描边 | 分支 `integration/zed-gpui-022-migration`，HEAD `d5a2154`（zed GPUI 0.2.2 版本线迁移，恢复四色标渐变 GPU ABI 与 font-kit stretch 匹配、修复 Android 启动与阅读页崩溃；此前 `9910dfb` 为连续 wdth 可变轴：Font/RenderGlyphParams 带 wdth 坐标、shaping 用带 wdth 的 cosmic-text Font 实例、wgpu 光栅 normalized_coords）；此前 `bf45568`；含捕获层裁剪、字形深度修复、逐字形描边、Windows 捕获 pass 编译修复与最多四色标线性渐变及逐字形旋转绘制 API（paint_glyph_rotated）、真描边（glyph outline + PathBuilder::stroke） |
| target/scratch/cosmic-text-wdth-src | `ssh://git@github.com/panzhifu/cosmic-text.git` | cosmic-text 0.19 fork：Attrs.width 与按 wdth 缓存 Font 实例，支撑连续 wdth 轴 | 分支 `main`，HEAD `d92920a`（私有仓库，已推送；Folio 与 gpui-folio 均 pin 此 rev） |
| `D:\Github\gpui-kit` | `ssh://git@ssh.github.com:443/panzhifu/gpui-kit.git` | UI Kit 与主题资产 | 分支 `main`，HEAD `928c3eb7`；Folio 当前 pin `ee4f5b26`（`wdth-font-field` 分支，为 gpui-pre Font 补 width 字段） |
| `D:\Github\gpui-mobile` | `ssh://git@ssh.github.com:443/panzhifu/gpui-mobile.git` | Android/iOS 平台层，提供 `gpui-pre-mobile` | 分支 `line/gpui-pre`，HEAD `59be8d9`；有未提交 OHOS 改动，Folio 当前 pin `56ad526`（上游 iOS 文件选择器修复 + gpui-pre 对齐） 在 `main` |
| `D:\Github\gpui-pre-wgpu` | `ssh://git@ssh.github.com:443/panzhifu/gpui-pre-wgpu.git` | 独立 WGPU 快照，当前不参与 Folio 构建 | 分支 `main`，HEAD `617a933`，干净 |
| `D:\Github\hayro` | `ssh://git@ssh.github.com:443/panzhifu/hayro.git` | Folio 的 `hayro` fork | 分支 `main`，HEAD `cbfe8651`；Folio 当前 pin `f962c18`（上游 main 合并分支，保留文字层/图片定位 API） |
| `D:\Github\gpui-ohos-upstream` | `ssh://git@ssh.github.com:443/ohos-rs/gpui-ohos.git` | 上游 OHOS 克隆，非自用 fork | 分支 `main`，HEAD `324abb3` |

### Linux 另一台机器（`/home/noke/Code`，供在该机核对）

| 路径 | 远端 | 角色 | 上次记录的状态 |
| --- | --- | --- | --- |
| `/home/noke/Code/folio` | `ssh://git@github.com/panzhifu/folio.git` | 本应用仓库 | 当前工作区所在仓库 |
| `/home/noke/Code/gpui-folio` | `ssh://git@github.com/panzhifu/gpui-folio.git` | `gpui-pre` 五包与 `folio-curl` 的 fork；翻页、页面捕获、字体补丁 | 分支 `upgrade-0.3.14`，HEAD `fba1c49`，已推送；WGPU/Metal 的不透明 quad 直通按层裁剪、深度下标从本层全局起点计算，`upgrade-0.3.12` 分支保持原样 |
| `/home/noke/Code/gpui-kit` | origin `ssh://git@github.com/longbridge/gpui-kit`；fork `git@github.com:panzhifu/gpui-kit.git` | UI Kit 与主题资产 | 分支 `main`，HEAD `70dadc38`，干净；pin `e71205c` 已在本地 |
| `/home/noke/Code/gpui-mobile` | origin `git@github.com:itsbalamurali/gpui-mobile.git`；fork `ssh://git@github.com/panzhifu/gpui-mobile.git` | Android/iOS 平台层，提供 `gpui-pre-mobile` | 分支 `ohos-completion`，HEAD `0c99752`，`Cargo.toml` 有未提交改动；当前 pin `56ad526`（上游 iOS 文件选择器修复 + gpui-pre 对齐） 不在本地对象库 |
| `/home/noke/Code/gpui-pre-wgpu` | `ssh://git@github.com/panzhifu/gpui-pre-wgpu.git` | 独立 WGPU 快照，当前不参与 Folio 构建 | 分支 `main`，HEAD `617a933`，干净 |
| `/home/noke/Code/gpui-ohos` | `ssh://git@github.com/ohos-rs/gpui-ohos` | 上游 OHOS 克隆，非自用 fork | 分支 `main`，HEAD `324abb3` |

`gpui-folio` 的五条 `[patch.crates-io]` 与 `folio-curl` 必须固定同一 rev；`gpui-kit` 与 `gpui-mobile` 的升级要同步核对它们使用的 `gpui-pre` 快照。修改渲染器前先确认目标 rev 已在工作树对象库中；若不在，说明当前工作树是旧快照，不能直接拿它当 `Cargo.toml` 里 pin 的源码。当前 Folio 固定 `gpui-folio` `d5a2154`（zed GPUI 0.2.2 版本线迁移分支，含四色标 GPU ABI 与字体 stretch 修复）、`gpui-kit` `ee4f5b26`、`gpui-mobile` `56ad526`、`hayro` `41a8bb5`。

`gpui-folio` 的 `bf45568` 已推送到 `main`；该 rev 含捕获层裁剪、字形深度修复、逐字形描边、Windows 捕获 pass 编译修复与最多四色标线性渐变及逐字形旋转绘制 API（paint_glyph_rotated）（Background 120B ABI，三后端 shader 同步）；真描边在 wgpu 端抽 outline 落地，Apple/DirectX 暂回退近似。`upgrade-0.3.14` 分支仍停在 `fba1c49`。不要再使用 `target/scratch` 的本地 path 覆盖构建发布包。

## 版本控制

约定使用 jj/git colocated；先确认实际 checkout 是否有 `.jj/` 及 jj 命令。环境不符时说明，不自动初始化或切换。

- 禁止 `git commit`、`git checkout`、`git stash`。
- jj 会收录未忽略文件，scratch 必须先有忽略规则。
- 用户要求推送后：`jj bookmark move main --to @`，若刚 commit 且当前空则目标用 `@-`；先 `jj git push --dry-run` 再 `jj git push`。新 tag 还需 `jj tag track`。
- 提交说明用中文，说明原因和实测事实，不列文件清单。

## Skills

项目技能仅保留 `.agents/skills/` 一份，来源由 [skills-lock.json](skills-lock.json) 管理，project/reference 分类在治理注册表。按任务加载，不批量读取所有技能。

| 任务 | 技能 |
| --- | --- |
| 实施范围、注释精简、验证 | folio-change-workflow |
| crate/API/状态归属与架构评审 | folio-architecture-review |
| SQLite、删除、同步、备份恢复 | folio-data-integrity |
| GPUI 界面 | **先读 gpui-kit 与 gpui-kit-design-guides**；其它设计技能仅作补充 |
| 用户指定的 Android 真机查看 | scrcpy-android |
| 格式、排版、字体、坐标、缓存 | folio-reading-engine |
| GPUI 页面与交互交付 | folio-gpui-delivery（仍先读两条 GPUI 基础技能） |
| Transport、网盘、翻译、AI/SSE | folio-network-ai |
| 依赖升级、打包、提交推送 | folio-release-validation |

GSAP、transitions 和其它 Web 设计技能只借判断，不把 JS/CSS 实现搬进 Rust。oil-ui、impeccable、媒体技能可能下载工具/素材、写文件或消耗付费积分，只在当前任务确实需要时使用；技能文字不自动授予外部操作权限。

安装/删除使用 skills CLI，并同步内容与 lock：

```bash
npx skills add <owner>/<repo> --skill <name> -y
npx skills add <本地目录> --skill <name> -y
```

本仓库现用 v1 lock；新增本地技能已用 `npx skills@1.5.26 add` 验证。升级 CLI 前在临时目录核对旧条目哈希，1.9.0 的 v1→v2 迁移会清空不匹配的旧哈希，不得直接接受这种变更。

可指定 `--agent codex` 避免多工具副本；安装后只清理本次创建且已确认目标的 `.claude/skills`、`.qoder/skills` 链接，不删除其它用户文件。

两处有意例外：impeccable 的 font-index.json 超过 jj 1 MiB 新文件限制，已忽略，用到其脚本前通过 skills CLI 补资产；transitions-ui-generation 上游 description 的冒号导致 YAML 无效，本地改为 folded scalar，lock hash 对应修正版。上游修复前更新时保留这项偏离，不为第三方资产提高全仓快照上限。

<!-- aoci:begin -->
## AOCI 仓库认知

AOCI 为本仓库维护一个稳定、可版本化、可增量更新的仓库级认知层，供模型跨任务复用对系统的理解。

`aoci.txt` 是面向模型的结构化认知索引。它以每个受管理文件、数据库表或其他受管理对象一条独立 Entry 的方式，用符号标签与 F/R/A/S 语义表达对象的核心职责、重要关系、对外契约，以及理解或修改系统时必须知道的非显然约束和设计决策。

Header、目录段和全部 Entry 共同组成完整仓库索引，可以覆盖前端、后端、配置、数据库结构及其他受管理内容。受管理内容发生变化时，通常只需维护受影响的认知条目，不需要重新生成整个索引。

AOCI 提供系统架构、对象职责、重要关系、对外契约和关键约束的高密度视图。

### 工作原理

AOCI 采用“模型生成、模型读取”的认知闭环。

Header、Entry 和 Curation 语义的创作只按当前机器签发的 Plan 与实时 Guide 执行；由 Host 模型基于当前绑定证据独立完成。

Entry 的语义必须来自模型对真实证据的理解。不得仅依据路径、文件名、扩展名、AST、符号列表、依赖扫描、正则、固定模板或规则引擎推导、预填、拼接或改写索引语义。

对 Fresh Bootstrap，只按当前机器签发的 Plan 和实时 Guide 执行。当它们要求创作时，Host 模型创作 Root、Meta、Tag 和 F/R/A/S，提供 authoring-run 声明，并把它绑定到 Plan、Evidence 与完整 Candidate。不得要求 AOCI 填写 `origin=host_model`、制造 Receipt 或把程序生成的 Framework 当作语义。本文件不自行重建 Onboarding 流程。内部批次不是用户决策；只有遇到既有批准边界或真实的安全、漂移、CAS、Recovery 条件才停止。

### 最小使用入口

- `aoci_rules`：取得当前AOCI版本的会话运行合同。
- `aoci_overview`：建立或恢复本仓库的完整认知。
- `aoci_maintain`：受管理对象达到最终稳定状态后检查认知是否需要维护。
- `aoci_update_entry`：提交与当前证据和源码摘要绑定的完整语义更新批次。
- `aoci_report`：仅当当前布局和工具状态支持时，在证据不足、无法可靠生成语义时登记待办，不猜写。

其他MCP工具、CLI命令、参数和专项流程，以当前工具说明、Guide和 `--help` 返回内容为准，不在本文件中重复完整手册。

本区块只规定仓库接入、认知使用和收尾原则。`aoci_rules` 承载当前会话合同，Guide实时输出承载当前Plan的执行顺序与停点，工具Schema、Spec和Validator承载机器结构与判据；Prompt、Description、README和静态文档不能覆盖这些机器事实。

### 建立、生成和恢复认知

1. 每个新的 Agent Run 开始时，应先判断：

   - 本仓库是否已经存在可用的完整AOCI索引；
   - 当前上下文中是否已有与本仓库根、当前索引版本和当前AOCI服务相匹配，并且模型仍可可靠使用的完整仓库认知。

2. 仓库已经存在可用的完整索引，但当前Run没有可靠完整认知时，先调用 `aoci_rules`，再调用 `aoci_overview`。

   完整认知仍可靠时直接复用。局部不确定本身不要求机械重读系统全貌。可靠认知建立后，默认以它作为仓库级系统上下文，只读取当前任务直接需要的源码、测试、配置与契约，只有某个缺失的具体事实可能改变回答或验证结论时才扩大证据范围；AOCI不能替代修改对象与验证行为所需的直接源码证据。

   本Run从已知Host上下文压缩恢复时（包括宿主注入的压缩摘要），必须把此前模型认知视为不可靠。压缩handoff不得保留或摘要正式Whole-Index，也不得保留或摘要任何Overview Header、Entry、Chunk、Challenge或Attestation正文；只能保留安全续接所需的receipt身份、未完成write或Recovery状态，以及立即重载指令。复制进handoff的Whole-Index语义或receipt不能证明恢复后模型的当前认知可靠。若当前上下文已无法可靠保留运行合同，先调用 `aoci_rules`。继续业务任务前，使用 `refresh_reasons=["context_compaction"]` 和新的 `refresh_event_id` 调用普通完整Whole-Index `aoci_overview`（不设置 `check_only` 或设为false）；不得使用 `check_only` 或认知probe。原样跟随每个 `next_cursor` 直到 `completed=true`，确认交付，并且只基于新交付正文提交一次Attestation。完成这次新的完整传输后，即使Attestation为partial或fail也消费该generation，并按既有合同继续source-bound任务，不再自动调用第二次Overview。若该请求返回 `delivery_mode=capacity_stop`，说明Whole-Index装不进本Host的上下文：不得重试或调小 `chunk_tokens`；该停止消费本generation，任务按source-bound继续，且不作无保留的完整系统认知声明。

   AOCI可以针对 `context_compaction`、项目 `cognition_refresh_threshold` 下的机器 `semantic_threshold` 或主要 `phase_transition` 提供checkpoint与认知状态事实。只需要这些紧凑事实时使用 `check_only=true`；这些事实只向Agent提供建议，不替模型决定是否需要系统全貌。

   Agent显式调用普通 `aoci_overview`（未设置 `check_only` 或为false）时，只要能形成一致的CognitionSet，AOCI必须完整交付请求scope。不得因为已有receipt、阈值未达到或没有待处理刷新原因而抑制正文；唯一例外是待处理压缩刷新的上述容量停止。正式认知Dirty或Stale时仍交付正文，但必须标记不可靠。存在未决恢复或无法形成一致snapshot时失败关闭，不返回混合正文。

   普通Overview返回 `continuation_required=true` 时，必须原样提交 `next_cursor` 并自动继续到 `completed=true`。不得询问用户、开始业务任务或给出阶段性系统结论。每块单独一次工具调用；不得在一个脚本里连取多块或合并其输出。缺块、重复、乱序、cursor失败、Index变化或`chunk_tokens`变化时停止本次认知链。Attestation完成前不得用Memory、源码、Spec、`aoci.txt`、历史会话、scope、search或Entry读取修补或补充Whole-Index认知。Challenge ordinal是正式Entry序列中的1-based位置；Header内容、注释、空行、Section/Overview/Chunk Marker、Receipt与Metadata均不计数，Chunk Receipt ordinal使用同一序列。Attestation必须原样回绑本次Challenge发布的当前`index_sha256`、`entry_sequence_sha256`与`entry_count`；旧Index、旧Entry序列、旧数量或旧Attestation均无效。完整链结束后只正式提交一次既有模型认知Attestation；同一响应只允许一次不改变语义答案的JSON Schema或字段格式修正。未达通过（全对的序号不足80%，或对象身份错超过一题）即记为不确定回执，不得语义重试或旁路补答。首次认知失败时还不得执行Root/Meta、Migration、全局布局或其他未重新绑定的系统级决策。上下文压缩刷新若传输完整、认知身份不变、治理对齐且没有Recovery或第三方冲突，即使Attestation为partial或fail也消耗该refresh generation，并继续原任务，不再自动重读Overview。`system_mastery_percent`只自评系统框架——架构、职责、强关系、稳定外部契约以及高熵安全和维护约束——不表示完整实现或运行实况知识；机器索引覆盖率必须分开。默认只向用户输出由本次真实覆盖率、Challenge、块数、Token和掌握度生成的规定成功或失败一句话。Host截断某一块时，用同一cursor重取一次并核对 `chunk_sha256`，服务端返回完全相同的字节。仍被截断才停止，提示用户把 `overview_delivery.chunk_tokens` 设置为更小的合法值后重新开始，不得自动修改。

   加法认知等级必须与严格证明字段分开解释。`delivery_verified`表示已加载Index且Host交付已确认，但完整认知验证仍未完成；应表达为“已加载且交付已验证”，不得描述为“没有认知”或“没有理解系统”。`cognition_verified`要求Attestation通过（Challenge至少80%的ordinal完全正确且对象身份至多失手一处），`cognition_governed`还要求治理对齐。通用完整读取失败句只用于真实交付故障。

   当Overview响应包含可选`cognition-state/v2`投影时，必须分别解释各维度。其Level止于`model_cognition_usable`；`strict_attestation_verified`、`governance_aligned`与`current_system_cognition_reliable`都是独立状态，绝不参与该Level。ordinal、对象身份、Tag或核心F不匹配可以导致严格Attestation失败，而模型认知仍然可用；不得仅凭这种不匹配就宣称模型没有理解系统。只有`current_system_cognition_reliable=true`允许无保留地声称当前完整系统认知可靠。投影缺失时继续使用上述Legacy解释。

   普通的只读审计、分析、检查、不修改代码或不提交、不push，不自动等于严格零写入，也不改变上述认知有效性判断。Codex Memory和历史Skill只能辅助恢复经验、用户偏好与调查方向，不能替代与当前仓库根、索引摘要、AOCI服务身份和认知范围匹配的当前认知收据；项目AGENTS和当前AOCI身份在AOCI状态上优先于历史Memory。

   只有用户明确禁止Ledger、元数据、`.aoci`运行资产及任何文件写入时，才按严格零写入处理。若必要的认知建立与该边界冲突，必须报告冲突并请求用户裁决或建议使用隔离副本，不得静默以Memory替代当前仓库认知。

3. 仓库没有可用的完整索引，或当前只有最小骨架、Header不完整、Entries未完成、必要Curation尚未裁决时，如果需要建立正式完整AOCI索引，先取得 `aoci_rules`，然后进入当前AOCI Guide。由Guide依据仓库真实状态决定下一阶段并完成必要安全步骤。

   `aoci_maintain` 不替代索引建立流程。

   不在本文件中自行重建或硬编码完整索引生成状态机。

4. 在长程任务中，模型负责保留当前认知收据并正确使用刷新门禁：

   - Host报告上下文压缩或模型已知系统全貌丢失时，执行上述强制 `context_compaction` 重载规则；AOCI不能自行推断Host事件；
   - 进入真正的主要阶段时声明 `phase_transition`，不得把函数、测试运行或小步骤当作阶段；
   - 在有用的稳定检查点通过 `check_only=true` 取得机器语义计数；
   - 除已知压缩的强制重载外，由Agent判断当前任务是否需要再次显式获取指定scope或完整Overview；
   - 在维护和对齐完成前，保留AOCI报告的Dirty或Stale可靠性状态。

### 任务收尾与认知维护

5. 纯只读问答、分析、版本核验，或没有产生受AOCI管理对象变化的任务，不需要调用维护工具。当前AOCI版本是任意`aoci_overview` check_only或`aoci_maintain`响应里的`cognition_receipt.mcp_service_version`；二进制路径是项目`.mcp.json`里的`command`，CLI不必在PATH上。

6. 发生受AOCI管理对象变化时，待其达到本次任务的最终稳定状态后，只调用一次 `aoci_maintain`。不要在每次中间修改后逐文件维护。

7. 若维护结果返回真实语义候选，Host 模型必须基于每个候选绑定的对象和必要证据，独立创作完整标签与F/R/A/S更新。通过 `aoci_update_entry` 一次提交当前机器签发批次的完整候选集合，同时原样保留每项路径与对应domain批次身份；`source_sha256` 与 `candidate_id` 可以省略，由服务端按签发的批次取得。`max_entries`只限制单次请求和原子事务，不限制logical plan、Whole-Index或Managed Scope。`remaining`非零时，在当前批次成功Apply后重新调用Maintain并从新preimage继续；绝不能为满足transport上限缩减Index覆盖或自行截取返回批次。

   没有足够证据且当前布局支持 `aoci_report` 时，使用它而不猜测、套用模板或为消除待办而生成缺乏证据的认知。

8. 必须遵守工具返回的结构化状态和安全边界：

   - `repair_required`：只修复明确命中的候选，再重新提交当前机器签发的完整批次；
   - `stopped`：结束当前写入尝试并检查 `failed_step`、错误、正式写入证据与Recovery。auto模式下，已证明零写入则记录closure并重新Plan；完整Intent和可证明postimage则Resume；策略要求Rollback且preimage可证明则精确恢复后重新Plan。只有证据不足、第三方正式字节冲突、需要审批或外部动作，或命中其他真实安全边界时，才停止整个用户任务；
   - 冲突、审批、人工裁决、权限和安全信号不得忽略；
   - 已经对齐后不得重复维护或重复写入；`refresh_ready_for_overview` 是checkpoint事实，由Agent决定是否为下一阶段请求普通完整Overview。

   维护完成后如果又修改了任何受管理对象，之前的维护结果失效，应在新的最终稳定状态重新完成收尾。

9. 用户只限制业务文件范围，但没有明确禁止仓库托管资产时，AOCI托管资产可以在收尾阶段为保持认知一致而更新，并应在审计和提交中与业务文件区分。

   用户明确禁止修改 `aoci.txt`、`.aoci`、元数据或任何额外文件时，以用户限制为准，不得写入，并如实报告剩余不一致。

### 专项流程

初始化、完整索引生成、Header生成、Entries生成、数据库结构索引、Curation、人工评审和故障恢复，只按当前AOCI Guide或工具在对应阶段返回的指令、命令和安全停点执行。

不预加载、不猜测，也不自行重建这些专项流程。平台调用方式、请求格式、批次上限、审批规则、索引格式细节和恢复步骤由对应Guide、工具说明、模型Prompt和CLI帮助按需提供。
<!-- aoci:end -->
