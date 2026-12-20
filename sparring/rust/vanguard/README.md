# Vanguard · RA Arena 陪练

Vanguard 是一个 Rust 编写的红警戒对手 bot，由 **jarvis-jhk** 在 VERA20K 上游
[PR #5055](https://github.com/YuriPlanet/vera20k/pull/5055)（实现取自提交
`f83cf1efb24527589009bdb6a29aba0a3ddbcf4d`）中设计并实现。感谢原作者和 VERA20K
贡献者提供公开的 bot 接口与 Vanguard 策略实现。

本目录把上游实现提取并适配为 RA Arena 的**外部进程陪练**（bot 协议 v2）：

- `src/upstream/`：上游 Vanguard 及其共享模块（`vanguard.rs`、`chores.rs`、`view.rs`、`mod.rs`）。
- `src/main.rs`、`src/data.rs`、`src/sim.rs`、`src/actor.rs`：把 RA Arena 的公开观测转换为上游 `BotView`，并把 `Command` 转换回本步合法 `actionIds` 的适配层。

上游代码采用 GPL-3.0-only；本目录沿用同一许可，并保留原作者署名。

## 经济公平性

Vanguard 按与选手相同的规则运行，**没有经济优势**：不获得 AI 额外起始资金、采矿倍率、建造速度或单位属性加成；因此输给 Vanguard 时不必怀疑自身 bot 的经济模型。

对照：VERA20K 0.5.0 内置的 medium AI、brutal AI、Vera AI 三个 native AI 拥有 **1.25 倍采矿收入**（1 个虚拟矿石精炼器，`PurifierBonus=+25%`），主办方 Ares 同样没有该经济优势。

## 构建

需要仓库指定的 Rust 1.98.0：

```bash
cd sparring/rust/vanguard
cargo build --release --locked --offline
```

产物写入 `runtime/vanguard/target/release/vanguard-bot`（Windows 为 `vanguard-bot.exe`）。

## 运行

Vanguard 默认协商 `match-info-v1`，按裁判在首步观测中提供的 `matchInfo.mode` 选择策略。对局配置中显式指定 `gameMode` 为 `yr:navalwar` 时启用海战策略，指定 `yr:megawealth` 时启用巨富经济并根据地形安排海运和侦察。标准、生死斗、未知模式和未提供模式信息的对局均沿用原有策略。地图文件只提供场景数据，不用于推断模式。

适配层读取命令行参数：

```text
vanguard-bot RULESMD_INI ARTMD_INI MAP_FILE CRATES(0|1) SEED [LOG_FILE]
```

其中 `RULESMD_INI` 为 `ini/rulesmd.ini`，`ARTMD_INI` 为 `ini/artmd.ini`，`MAP_FILE` 为已解包的单张零售地图文件。先在仓库根目录解包地图（以 `PCOFDUNE.MAP` 为例）：

```bash
./target/release/ra-arena-vera.exe retail-map --name PCOFDUNE.MAP --ra2-dir runtime/yr \
  --out runtime/vanguard/maps/PCOFDUNE.MAP
```

`scenarios/duel-dune.json` 是 Vanguard 对美国 brutal AI 的本地自测配置；运行前确认配置中的 `path` 和 `args` 与实际路径一致（Linux 下把 `vanguard-bot.exe` 改为 `vanguard-bot`）：

```bash
dotnet run --project dotnet/Arena -c Release -- run \
  --config sparring/rust/vanguard/scenarios/duel-dune.json \
  --game runtime/yr --vera-host target/release/ra-arena-vera \
  --out runs/vanguard-duel-dune --allow-exe-bots
```

Vanguard 是可信 `exe` 陪练，仅用于不排名的本地自测，不进入 C++ 排名复测配置。
