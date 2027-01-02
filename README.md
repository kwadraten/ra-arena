# RA Arena：红色警戒系列 AI 评测

**简体中文** · [English](README.en.md) · [日本語](README.ja.md)

RA Arena 用《红色警戒2：尤里的复仇》的实时战略对抗评测 Agent 的算法与工程能力。默认裁判为 VERA20K 无头主机，另有仅 Windows 的原版 YR 1.001 + CnCNet Spawner 本机兼容后端。本项目为非官方社区项目，与 EA 或 VERA20K 项目无隶属关系；不分发零售游戏素材。

## 参赛与自测

- **只提交 C++20 源码**、必要头文件和 `bot.json`。从[公开定义](examples/cpp-sdk/arena.toml)和[C++ SDK](examples/cpp-sdk/README.md)开始。参见[最小 C++ 模板](examples/ladder/minimal-cpp-bot/)、[提交规范](docs/cpp-submission.md)、[C++ Bot 手册](docs/bot-api.md)、[进程协议 v2](docs/bot-protocol.md)。
- **1v1 循环评测（长期天梯赛）**限定为 **标准对战（`yr:battle`）** 与 **海战模式（`yr:navalwar`）** 两种模式，固定 **8 张 1v1 地图**，双方必须对角出生。公开自测使用标准对战的冰天雪地、埃及之旅和海战的海啸、深水炸弹。另有 2 张标准图和 2 张海战图仅供隐藏评测。禁用 `9` 尤里，选手只能提交单个国家（`0..8`）。单局上限 **60,000 帧**，固定无初始部队（`unitCount: 0`）、初始资金 **10,000**、超级武器全部开启（`superweapons: true`）、无箱子（`crates: false`）、允许移动基地车（`mcvRedeploy: true`）。正式对局采用统一 Elo 计分（将 1v1 视为 $N=2$ 的多人归一化 Elo），除总榜外另分开统计标准对战榜、海战模式榜、击杀分数榜与终局存活榜（累计击杀分与终局存活分各占 50%），VERA20K 内置 AI 作为独立参赛者同榜排名；其他赛季的计分方式按各自赛季的规定确定。1v1 陪练基准使用 VERA20K 0.5.4 内置 medium AI、brutal AI、Vera AI 和Buro、NexGen、Vanguard 陪练，本地开发自测允许自行与其他内置 AI 对练并查看回放学习（注意Vera AI 的开局资金、采矿收入和出售退款与玩家相同，medium 和 brutal 保留难度加成）。[评测与自测指南](docs/evaluation.md) · [参赛提示词](examples/ladder/AGENT_PROMPT.md) · [天梯自测地图和点位](examples/ladder/maps.json)
- **正式复测**只在通过[隔离验收](docs/cpp-linux-deployment.md)的 **Linux x64** 上进行，使用 VERA 无头锁步与 cgroups 轻量隔离。开发自测及本地 Windows 兼容跑局均不排名。目录与提交边界见 [AGENTS.md](AGENTS.md)。

## 本地开发自测

以下命令供开发环境使用。正式 Linux 裁判机不编译选手代码，只导入外部构建的 `linux-x64` 暂存产物。交接与 cgroups 轻量隔离见 [Linux 部署规范](docs/cpp-linux-deployment.md)（第一赛季历史 Windows 方案归档见 [Windows 部署规范](docs/cpp-windows-deployment.md)）。

准备 .NET 8 SDK、Rust 1.98.0、Python 3、C++20 工具链（Linux 默认 `g++` / `clang++`，Windows 本地开发使用已初始化 MSVC x64 的 PowerShell）和自备的正版素材。游戏目录查找顺序：`--game DIR` > `RA_ARENA_GAME_DIR` > `RA2_DIR` > 项目根 `arena.local.json` 的 `gameDir`（[示例](arena.local.example.json)）。从项目根目录运行：

```bash
export CARGO_TARGET_DIR="$PWD/target"
cargo build --release --locked -p ra-arena-vera
dotnet run --project dotnet/Arena -c Release -- self-test
python3 tools/build-cpp-bot.py --bot examples/ladder/minimal-cpp-bot --out runtime/cpp-bots/contestant
python3 tools/scrimmage.py ice native-brutal --side 8 --out runs/ladder-ice
```

这是公开规则 bot 对内置冷酷 AI 的开发遭遇战，不要求模板获胜；无胜利时可以返回 2。Linux 下默认启用每席 cgroups 轻量隔离；若本地受限容器无 cgroups v2 写权限，可显式附带 `--allow-unsandboxed-cpp` 做可信功能自测（不排名）。测试地图、战术自测、组队、计时与 `results.jsonl` / `botWorkers` 含义见[对局指南](docs/matches.md)。

- 默认 `--engine vera --mode headless --timing lockstep`，不需要窗口或 GPU。正常封口的 `replays/round-N.json` 用 `ra-arena-vera verify --replay FILE` 校验。
- 可构建[桌面观战器](docs/vera-viewer.md)，然后在练习对局用 `--mode spectate`；关掉 viewer 不影响评分。也可按[视频指南](docs/video.md)将封口回放导出 MP4。
- 用 `--trace own --trace-bot contestant` 调试自己的公开 C++ 席，查看候选、回复、回执及日志，支持离线开环复跑。[Trace 指南](docs/trace.md)；正式对局必须关闭 trace。

## 主办方与兼容后端

- **陪练基准**为 VERA20K 0.5.4 内置 medium AI、brutal AI、Vera AI 和主办方提供的 Buro、NexGen、Vanguard。Vera AI 的开局资金、采矿收入和出售退款与玩家相同，medium 和 brutal 保留难度加成；Buro、NexGen、Vanguard 没有经济加成。Buro、NexGen、Vanguard 的源码与构建说明分别见 [Buro 陪练](sparring/rust/buro/README.md)、[NexGen 陪练（Linux x86-64）](sparring/rust/nexgen/README.md) 与 [Vanguard 陪练](sparring/rust/vanguard/README.md)，配置示例见 [遭遇战](examples/cpp-vs-brutal.json) 与 [Vera AI 单挑](examples/cpp-vs-vera.json)，复现步骤见 [陪练部署指南](docs/sparring-deployment.md)。
- [CnCNet 本机兼容后端](docs/cncnet.md)使用可信外部协议程序，需显式开启执行许可，不参与正式排名，不提供在线客户端控制。
