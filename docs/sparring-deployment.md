# 陪练部署与复现

当前 1v1 陪练基准为 **VERA20K 0.5.0 内置 medium AI、brutal AI、Vera AI** 和主办方提供的 **Ares、Vanguard** 陪练。构建产物、日志和回放只保留本地：构建输出放 `runtime/`，对局输出放 `runs/`。

| 陪练 | 经济规则 |
| --- | --- |
| medium AI / brutal AI / Vera AI | 1.25 倍采矿收入（1 个虚拟矿石精炼器，+25%） |
| Ares | 与选手相同，无经济加成 |
| Vanguard | 与选手相同，无经济加成 |

## VERA20K 0.5.0 内置 AI

| 陪练 | 配置方式 | 说明 |
| --- | --- | --- |
| medium AI | `lineup` 中的 `native-medium`，或 `nativeAiSide` + `nativeAiDifficulty: "medium"` | 引擎内置 normal/medium 难度 |
| brutal AI | `lineup` 中的 `native-brutal`，或 `nativeAiSide` | 引擎内置 brutal/hard 难度 |
| Vera AI | `lineup` 中的 `native-vera`，或 `nativeAiDifficulty: "vera"` | 自适应 AI；仅用于不排名的开发陪练，不能与经典内置 AI 同局 |

内置 AI 席位要求 `rules: "full"`。可直接参考以下配置，按需复制并调整地图、国家、种子、初始资金、初始部队数与超武开关：

- [遭遇战（brutal AI）](../examples/cpp-vs-brutal.json)
- [Vera AI 单挑（含本席 trace）](../examples/cpp-vs-vera.json)
- [Vera AI 一对多](../examples/cpp-vs-vera-team.json)

在四张官方地图（`ice`、`hail-mary`、`egypt`、`dune`）上分别自测时，将配置中的 `map` 改为对应别名；正式帧上限对齐时使用 `maxGameMinutes: 40`。本地自测以准备好的 `runtime/cpp-bots/contestant` 或自有 C++ 机器人配置为准。

## Ares

Ares 是独立 Cargo 工作区中的可信 Rust 陪练，源码位于 [sparring/rust/ares](../sparring/rust/ares/README.md)。按 Ares 说明使用仓库指定的 Rust 1.98.0 构建：

```bash
cd sparring/rust/ares
cargo fetch --locked
cargo build --profile fast --locked --offline -p ares-bot
```

构建产物默认写入 `runtime/ares/target/fast/ares-bot`（Windows 为 `ares-bot.exe`）。[第一个对局示例](../sparring/rust/ares/scenarios/first-match-win.json) 与 [等待示例](../sparring/rust/ares/scenarios/wait-win.json) 按 Windows 产物名指向 `ares-bot.exe`；在 Linux 运行时请把配置中的 `bots.ares.path` 改为 `../../../../runtime/ares/target/fast/ares-bot`。`kind: "exe"` 的可信陪练必须显式加 `--allow-exe-bots`，且仅用于不排名的本地自测（Linux 下 VERA 主机名无 `.exe`）：

```bash
dotnet run --project dotnet/Arena -c Release -- run \
  --config sparring/rust/ares/scenarios/first-match-win.json \
  --game runtime/yr --vera-host target/release/ra-arena-vera \
  --out runs/ares-first-match --allow-exe-bots
```

Ares 不进入 C++ 排名复测配置，也不使用 C++ staging。陪练与选手对练时，保留选手的 `kind: "cpp"` staging 与普通复测门控，只把 Ares 作为显式的可信 `exe` 对手加入本地非排名配置。

## Vanguard

Vanguard 由 **jarvis-jhk** 在 VERA20K 上游 [PR #5055](https://github.com/YuriPlanet/vera20k/pull/5055) 中设计并实现（提交 `f83cf1efb24527589009bdb6a29aba0a3ddbcf4d`），已提取并适配为 RA Arena 外部进程陪练。源码、构建参数、运行配置与原作者致谢见 [Vanguard 说明](../sparring/rust/vanguard/README.md)。Vanguard 与选手同规则，没有经济优势；它是可信 `exe` 陪练，仅用于不排名的本地自测，不进入 C++ 排名复测配置。
