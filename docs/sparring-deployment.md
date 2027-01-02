# 陪练部署与复现

当前 1v1 陪练基准为 **VERA20K 0.5.4 内置 medium AI、brutal AI、Vera AI** 和主办方提供的 **Buro、NexGen、Vanguard** 陪练。构建产物、日志和回放只保留本地：构建输出放 `runtime/`，对局输出放 `runs/`。

| 陪练 | 经济规则 |
| --- | --- |
| medium AI / brutal AI | 按地图和难度应用引擎的经典 AI 加成 |
| Vera AI | 与玩家相同。矿石和宝石只计算实际拥有的矿石精炼器 |
| Buro | 与选手相同，无经济加成 |
| NexGen | 与选手相同，无经济加成 |
| Vanguard | 与选手相同，无经济加成 |

所有外部席位共用[正式比赛与天梯的默认计时规则](bot-protocol.md#计时限制和弃权)。VERA20K 内置 AI 在引擎内运行，不占用外部席位的 CPU 额度。可信 `exe` 陪练仅用于非排名自测，执行隔离方式与正式 C++ 选手不同。

## VERA20K 0.5.4 内置 AI

| 陪练 | 配置方式 | 说明 |
| --- | --- | --- |
| medium AI | `lineup` 中的 `native-medium`，或 `nativeAiSide` + `nativeAiDifficulty: "medium"` | 引擎内置 normal/medium 难度 |
| brutal AI | `lineup` 中的 `native-brutal`，或 `nativeAiSide` | 引擎内置 brutal/hard 难度 |
| Vera AI | `lineup` 中的 `native-vera`，或 `nativeAiDifficulty: "vera"` | 非排名自适应陪练，可和经典 AI 同局 |

内置 AI 席位要求 `rules: "full"`。可直接参考以下配置，按需复制并调整地图、国家、种子、初始资金、初始部队数与超武开关：

- [遭遇战（brutal AI）](../examples/cpp-vs-brutal.json)
- [Vera AI 单挑（含本席 trace）](../examples/cpp-vs-vera.json)
- [原版 RA2 对战 Vera AI](../examples/cpp-vs-vera-ra2.json)
- [Vera AI 一对多](../examples/cpp-vs-vera-team.json)

长期天梯用 `python tools/scrimmage.py ice native-brutal` 自测，四张公开图和对角出生点见[天梯配置](evaluation.md#2-长期天梯地图与出生点)。前述遭遇战 JSON 仅用于通用调试。

## Buro

[Buro](../sparring/rust/buro/README.md) 是独立的 Rust 工作区。先在仓库根目录用 Rust 1.98.0 构建陪练和 VERA 主机，再用 .NET 8 构建裁判。

```bash
(cd sparring/rust/buro && cargo build --release --locked -p buro-bot)
cargo build --release --locked -p ra-arena-vera
dotnet build dotnet/Arena -c Release
```

对战前将已授权的游戏数据放在 `runtime/yr`，或设置 `RA_ARENA_GAME_DIR`。本地自测还需准备 `ini/rulesmd.ini` 和 `ini/artmd.ini`。用已有的 C++ 选手，或从[最小模板](../examples/ladder/minimal-cpp-bot/)开始。

```bash
python3 tools/build-cpp-bot.py --bot examples/ladder/minimal-cpp-bot --out runtime/cpp-bots/contestant
python3 tools/scrimmage.py egypt buro --enemy 2
```

脚本用 `runtime/buro/target/release/buro-bot`（Windows 上为 `buro-bot.exe`）启动 Buro，并传入规则、图像定义和对局信息。用 `--bot` 指定已有的 C++ 暂存目录。结果写入 `runs/`。Linux 下若没有配置 C++ 沙箱，仅对已审查的可信本地程序才可追加 `--allow-unsandboxed-cpp`。

也可直接运行[对战示例](../sparring/rust/buro/scenarios/first-match-win.json)或[等待示例](../sparring/rust/buro/scenarios/wait-win.json)。这两个配置使用 Windows 路径，Linux 下将 `bots.buro.path` 末尾的 `.exe` 去掉。Buro 只作为非排名本地对局中的可信 `exe` 陪练，直接运行裁判时需加 `--allow-exe-bots`。

```bash
dotnet run --project dotnet/Arena -c Release -- run \
  --config sparring/rust/buro/scenarios/first-match-win.json \
  --game runtime/yr --vera-host target/release/ra-arena-vera \
  --out runs/buro-first-match --allow-exe-bots
```

## NexGen

[NexGen 移植版](../sparring/rust/nexgen/README.md) 仅支持 Linux x86-64。按移植说明构建到 `runtime/nexgen`，用 `prepare_map.py` 将对应地图的静态数据写入 `runtime/nexgen-maps`。例如准备好 `XMP32S8.MAP`，并按 [Linux 部署说明](cpp-linux-deployment.md) 构建选手后，可从仓库根目录发起一局冰天雪地对练。

```bash
python3 tools/scrimmage.py ice nexgen --game runtime/yr --side 0 --enemy 8 --out runs/nexgen-ice
```

脚本使用普通策略表并请求 `identity-v1`。启动前核对地图、规则和美术索引的摘要。Buro 也能读取同一份静态数据，未缓存该图时可从观测开始。两者对敌方对象的识别和下单都受本席视野限制。`--prepare` 只为 Vanguard 提取地图。

## Vanguard

Vanguard 由 **jarvis-jhk** 在 VERA20K 上游 [PR #5055](https://github.com/YuriPlanet/vera20k/pull/5055) 中设计并实现（提交 `f83cf1efb24527589009bdb6a29aba0a3ddbcf4d`），已提取并适配为 RA Arena 外部进程陪练。源码、构建参数、运行配置与原作者致谢见 [Vanguard 说明](../sparring/rust/vanguard/README.md)。Vanguard 与选手同规则，没有经济优势；它是可信 `exe` 陪练，仅用于不排名的本地自测，不进入 C++ 排名复测配置。
