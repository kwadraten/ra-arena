# Ares · RA Arena 独立 Rust 陪练

Ares 是独立 Cargo 工作区中的可信陪练。默认局部搜索使用非对称动作抽象，预算为 192 个候选节点和最多 4 个自由对象。离线对照显式传入 `--planner asymmetric --nodes 96 --free 4`。开局经济、战略、战役任务和专项控制分别维护状态。每次只从本席当前合法动作、历史观测和获准的静态资料作决定。现阶段不能据一张图的胜负推断十国对全部对手的胜率。

## 第一次运行

在仓库根目录进入本目录。使用仓库指定的 Rust 1.98.0、Cargo、rustfmt、Clippy 和 Python 3.11+。首次在空缓存环境运行 fetch 需要联网。

```powershell
Set-Location sparring/rust/ares
cargo fetch --locked
cargo test --workspace --locked --offline
python check_boundaries.py
cargo build --profile fast --locked --offline -p ares-bot
'BOOT','{"tick":0}' | & ../../../runtime/ares/target/fast/ares-bot.exe --wait
```

应收到 ready 和对应 tick 的空 actionIds。Linux 下从同一目录执行 `printf 'BOOT\n{"tick":0}\n' | ../../../runtime/ares/target/fast/ares-bot --wait`。该输入只测试传输，默认策略需要完整观测。

请在本目录运行 Cargo，才能读取项目的 .cargo/config.toml。默认产物写入仓库 runtime/ares/target。只从根目录传 --manifest-path 时 Cargo 不会自动读取子目录的配置，需显式指定 --target-dir runtime/ares/target。不要将产物放进源码目录。

## 建筑目标和提前出击

使用 `--rules` 和 `--art` 提供规则及建筑占地，显式模式加 `--match-info`。当基础文件名为 `rulesmd.ini` 时，启动时还会读取同目录可用的 `MPMeatMD.ini`、`MPNavalMD.ini` 和 `MPMWMD.ini` 的科技等级和前置。仅在对应的原版模式中采用它们，显式规则层、地图覆盖和本局公开字段依次优先。缺少文件或未发布模式时，只能使用已有规则。敌方生产资格由公开信息估计，己方动作仍须通过本步合法性检查。

见[建筑估值与提前出击](research/rules/BREACH.md)。`--ablate technology` 关闭动态科技链加分，`--ablate opportunity` 关闭集结前的短程出击。两者都是局部开关，不能复原旧版的全部权重。使用 `--record-economy` 和 `--diagnostics` 可查看 technology 数组中的建筑代码、坐标、额外加分和加分后价值，以及 skills 中的出击、目标掉血、打断事件。

## 开发入口

- [工程约束](AGENTS.md) 给出依赖边界、测试门槛和提交流程。
- [架构设计](ARCHITECTURE.md) 说明模块契约、两种知识来源、技能生命周期、搜索与执行。
- [开发计划](PLAN.md) 按阶段列出交付物、验收方法和延期条件。
- [能力验收](CAPABILITIES.md) 区分合成测试、引擎触发、效果与独立收益。
- [对手比较](research/verification/COMMANDERS.md) 区分经典脚本、新版冷酷、官方 VERA AI 和 Vanguard 各种执行环境。
- [离线调参](research/verification/OFFLINE.md) 说明多地图、十国、双方出生点、黑幕与独立留出的实验入口。
- [地图解析和十国四图对照](research/rules/ATLAS.md) 提供普通与主办方静态模式的独立验收。可选 `--metrics NEW_FILE` 写本席观测摘要至新文件，仅在非排名实验中使用。
- [策略覆盖表](research/human/COVERAGE.md) 按证据区分已观察、部分接入、待实现和受限。
- [游戏规则研究](research/rules/) 和 [玩家知识调查](research/human/) 分开维护。两者都不会在构建或每步决策时自动运行。
- [验证入口与反例](research/verification/README.md) 记录独立数值对照、模拟层复核与真实裁判现金曲线实验，包含可复现命令及未通过项。
- [公开进程协议](../../../docs/bot-protocol.md) 与 [机器可读消息定义](../../../protocol/messages.toml) 是传输层依据。现有可信 exe 入口仅供非排名自测。不要把此程序登记为正式 C++ 参赛者。

项目的最小反馈循环是 `cargo test --locked -p ares-tasks --lib regroup`。它只需要标准库、合成状态和测试工具链。

## 可选的 Windows 裁判烟测

先构建 fast 版。以下命令从仓库根目录运行，需要已有 RA Arena、VERA 主机和本机正版资源。按本机布局调整主机路径，仅对已审核的本机程序启用可信执行。构建目标目录不同于默认位置时，请相应调整配置副本中的可执行文件路径。

```powershell
$output = "runs/ares-m0-$(Get-Date -Format yyyyMMdd-HHmmss)"
& dotnet/Arena/bin/Release/net8.0/RaArena.exe run --config sparring/rust/ares/scenarios/wait-win.json --game runtime/yr --vera-host target/release/ra-arena-vera.exe --out $output --allow-exe-bots
Get-Content "$output/results.jsonl" | ConvertFrom-Json | Select-Object status,reason,frames,decisions,faults,ordersSent
```

同一程序以 --wait 分两席独立启动，目标为 160 帧、10 次决策、双方零令、无故障。仅当 reason 为 `maxFrames reached` 时，timeout 属于预期结束。该配置不计排名。将配置替换为 `sparring/rust/ares/scenarios/first-match-win.json` 并使用新输出目录，可跑普通模式伊拉克对美国冷酷 AI。文件名中的 win 指 Windows 平台。检查 nativeBrutalVerified、faults 与 winner。
